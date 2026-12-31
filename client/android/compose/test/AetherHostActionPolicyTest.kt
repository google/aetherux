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

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.ui.graphics.Color
import com.google.aetherux.render.AotEngine
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.urlConnectionFactory
import com.google.common.truth.Truth.assertThat
import java.io.File
import java.io.FileOutputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Action dispatch policy: throttle and debounce, dual encodings, native plugin bridges, file
 * pickers and the untrusted-route limits.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostActionPolicyTest : AetherHostTestBase() {

  // --- Rate limiting ----------------------------------------------------------
  //
  // `Action.debounce_ms` and `Action.throttle_ms` had no coverage on either
  // platform. Both are keyed on `actionKey` in process-wide maps, so each test
  // uses a key of its own; sharing one would make these order-dependent.

  @Test
  fun testProtoActionThrottleDropsTheSecondCallInsideTheWindow() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val toggle =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
        it.setToggleStateParams(
          com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("throttled")
        )
      }
    val action = protoAction("onTap", toggle, throttleMs = 60_000)

    repeat(3) {
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        scope = scope,
        actionKey = "throttle_window_test:onTap",
      )
    }

    // Three taps, one execution: a second flip would read back "false".
    assertThat(stateStore.getState("throttled")).isEqualTo("true")
  }

  @Test
  fun testProtoActionWithoutThrottleRunsEveryTime() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val action =
      protoAction(
        "onTap",
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
          it.setToggleStateParams(
            com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("unthrottled")
          )
        },
      )

    repeat(2) {
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        scope = scope,
        actionKey = "no_throttle_test:onTap",
      )
    }

    // The control for the test above: without a throttle both taps land.
    assertThat(stateStore.getState("unthrottled")).isEqualTo("false")
  }

  @Test
  fun testProtoActionDebounceCollapsesABurstIntoOneRun() {
    val stateStore = StateStore()
    val action =
      protoAction(
        "onChange",
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
          it.setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey("debounced")
              .setValue(lit("settled"))
          )
        },
        debounceMs = 20,
      )

    withAwaitedScope { scope ->
      repeat(4) {
        handleProtoAction(
          action = action,
          stateStore = stateStore,
          scope = scope,
          actionKey = "debounce_burst_test:onChange",
        )
      }
      // Nothing has run yet: a debounced action is deferred, not merely deduped.
      assertThat(stateStore.getState("debounced")).isNull()
    }

    assertThat(stateStore.getState("debounced")).isEqualTo("settled")
  }

  @Test
  fun testProtoActionDebounceKeepsTheLastValueOfABurst() {
    val stateStore = StateStore()

    fun typed(value: String) =
      protoAction(
        "onChange",
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
          it.setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey("query")
              .setValue(lit(value))
          )
        },
        debounceMs = 20,
      )

    withAwaitedScope { scope ->
      for (value in listOf("a", "ab", "abc")) {
        handleProtoAction(
          action = typed(value),
          stateStore = stateStore,
          scope = scope,
          actionKey = "debounce_last_test:onChange",
        )
      }
    }

    // Debounce must keep the newest payload, not the one that started the burst.
    assertThat(stateStore.getState("query")).isEqualTo("abc")
  }

  /**
   * `commands` and `script_payload` are two complete encodings of the **same** handler, so exactly
   * one of them must run.
   *
   * The compiler lowers a handler all-or-nothing: `jsx_expr_to_typed_commands` returns an empty vec
   * the moment any one statement fails to lower ([`compiler.rs:10491-10560`]). When lowering does
   * succeed it *still* emits `script_payload = event_handler_to_script(effective_expr)` over the
   * whole expression ([`compiler.rs:7115-7124`]) — a redundant re-encoding, not the leftover part.
   * The compiler's own comment states the contract: "Declarative JSON wins over the script."
   *
   * Android used to run the command list and *then* the script, double-executing every fully
   * lowered handler. That was invisible for SET_STATE but destructive for TOGGLE_STATE (flips back,
   * so the handler looked dead), SERVER_ACTION (duplicate RPC), CLIPBOARD, SHARE and HAPTIC. iOS
   * never had the bug — its `else if` already picked one.
   *
   * The script payload here is declarative JSON rather than JS, so this does not depend on Boa
   * being present; `handleAction` parses it directly. `script_ran` is therefore a clean witness
   * that the second path did *not* execute.
   */
  @Test
  fun testProtoActionRunsCommandsOnlyWhenBothEncodingsArePresent() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    val action =
      com.google.aetherux.protocol.Action.newBuilder()
        .setTrigger("onTap")
        .addCommands(
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
            it.setToggleStateParams(
              com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("flag")
            )
          }
        )
        .setScriptPayload("Aether.state.script_ran = 'yes';")
        .build()

    handleProtoAction(
      action = action,
      stateStore = stateStore,
      scope = scope,
      actionKey = "both_paths_diagnostic:onTap",
    )

    assertThat(stateStore.getState("flag")).isEqualTo("true")
    // The redundant script encoding must NOT also run.
    assertThat(stateStore.getState("script_ran")).isNull()
  }

  /**
   * Choosing commands over the script silently is not enough: an action carrying both encodings is
   * a *compiler* defect, and the client is the only place it is observable.
   *
   * Without this test, `reportDualEncoding` could be deleted and
   * `testProtoActionRunsCommandsOnlyWhenBothEncodingsArePresent` would still pass — precedence and
   * reporting are independent behaviours.
   *
   * Also pins the dedupe, because the alternative is one log line per frame for a handler on a hot
   * path, which buries the warning it is meant to raise.
   */
  @Test
  fun testProtoActionReportsDualEncodingOnceAndPrefersCommands() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    com.google.aetherux.render.resetDualEncodingReports()
    val reported = mutableListOf<String>()
    com.google.aetherux.render.dualEncodingListener = { reported.add(it) }

    try {
      val dualEncoded =
        com.google.aetherux.protocol.Action.newBuilder()
          .setTrigger("onTap")
          .addCommands(
            cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
              it.setSetStateParams(
                com.google.aetherux.protocol.SetStateParams.newBuilder()
                  .setKey("from_command")
                  .setValue(
                    com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("1")
                  )
              )
            }
          )
          .setScriptPayload("Aether.state.from_script = '1';")
          .build()

      repeat(3) {
        handleProtoAction(
          action = dualEncoded,
          stateStore = stateStore,
          scope = scope,
          actionKey = "dual_encoded:onTap",
        )
      }

      assertThat(reported).containsExactly("dual_encoded:onTap")
      assertThat(stateStore.getState("from_command")).isEqualTo("1")
      assertThat(stateStore.getState("from_script")).isNull()

      // A single-encoding action must stay silent, or the warning means nothing.
      val commandsOnly =
        com.google.aetherux.protocol.Action.newBuilder()
          .setTrigger("onTap")
          .addCommands(
            cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
              it.setSetStateParams(
                com.google.aetherux.protocol.SetStateParams.newBuilder()
                  .setKey("quiet")
                  .setValue(
                    com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("1")
                  )
              )
            }
          )
          .build()
      handleProtoAction(
        action = commandsOnly,
        stateStore = stateStore,
        scope = scope,
        actionKey = "commands_only:onTap",
      )
      assertThat(reported).containsExactly("dual_encoded:onTap")
    } finally {
      com.google.aetherux.render.dualEncodingListener = null
      com.google.aetherux.render.resetDualEncodingReports()
    }
  }

  /**
   * The other half of exclusive dispatch: with no commands, the script payload *must* still run.
   *
   * This is the path a partially-lowered handler takes — the compiler emits script only. It is also
   * the branch the iOS resolver gate currently makes unreachable on that platform (`UpbTree.swift`
   * requires `!commands.isEmpty` before it will return an Action at all), so this test is the
   * Android-side statement of the behaviour iOS is being brought in line with.
   */
  @Test
  fun testProtoActionRunsScriptWhenThereAreNoCommands() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    // A viewport vouches for the route; without one the dispatcher fails closed (as iOS does)
    // and the script's write would land in the sandbox instead of `script_ran`.
    val viewportState = trustedViewportState()

    val action =
      com.google.aetherux.protocol.Action.newBuilder()
        .setTrigger("onTap")
        .setScriptPayload("Aether.state.script_ran = 'yes';")
        .build()

    try {
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
        actionKey = "script_only:onTap",
      )

      awaitState(stateStore, "script_ran", "yes")
    } finally {
      viewportState.close()
    }
  }

  /**
   * Moves 9 & 10 parity: `dispatchNativePluginCall` is the single entry point the Boa plugin
   * prelude calls into, and it splits into two families that this test pins separately.
   *
   * `focus`, `dialog`, and `router.pop` are *re-encoded as proto [Command]s* and handed to
   * [handleProtoCommand], so they inherit its state-key contract and its guards for free. The
   * remaining surfaces -- `device.showFilePicker` here -- are serviced directly inside
   * `dispatchNativePluginCall` and therefore need their own `isTrusted` check, which is the part
   * most likely to rot: a new direct-dispatch plugin that forgets the check is invisible to any
   * test that only exercises the `handleProtoCommand` family. So the trust gate is asserted on the
   * direct-dispatch side, in both the denied and the allowed direction.
   */
  @Test
  fun testProtoNativePluginBridgeRoutesThroughProtoCommandAndEnforcesTrust() {
    val stateStore = StateStore()
    val engine = AotEngine(stateStore)
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val viewportState = trustedViewportState()
    com.google.aetherux.render.NavigationHistoryStack.clear()

    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setFocus(
            com.google.aetherux.protocol.FocusNodeParams.newBuilder()
              .setTargetNodeId("email-input")
              .setSelectAll(true)
              .build()
          )
          .build(),
      engine = engine,
      viewportState = viewportState,
      scope = scope,
      stateStore = stateStore,
    )
    assertThat(stateStore.getState("sys.focus_target_id")).isEqualTo("email-input")
    assertThat(stateStore.getState("sys.focus.select_all")).isEqualTo("true")

    // `router.pop` carries no path at all -- it is encoded purely as history_delta = -1 -- so the
    // only observable proof that it reached handleProtoCommand is that the route it left is now
    // on the forward stack, ready for a subsequent forward navigation.
    stateStore.setState("sys.active_route", "/detail")
    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setRouterPop(com.google.aetherux.protocol.RouterPopRequest.getDefaultInstance())
          .build(),
      engine = engine,
      viewportState = viewportState,
      scope = scope,
      stateStore = stateStore,
    )
    assertThat(com.google.aetherux.render.NavigationHistoryStack.getForwardStack())
      .contains("/detail")

    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setDialog(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setTargetNodeId("confirm-sheet")
              .setOpen(true)
              .build()
          )
          .build(),
      engine = engine,
      viewportState = viewportState,
      scope = scope,
      stateStore = stateStore,
    )
    assertThat(stateStore.getState("dialog.confirm-sheet.open")).isEqualTo("true")

    // The picker is now adapter-backed, so the trust gate is asserted with an adapter installed:
    // without one, "blocked" and "no picker exists" would both read as a missing state key and the
    // test would pass even if the gate were removed.
    val trustProbe =
      RecordingFilePickerAdapter(listOf(com.google.aetherux.adapter.PickedFile("file:///t", "t")))
    com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = trustProbe
    try {
      viewportState.isTrusted = false
      dispatchNativePluginCall(
        call =
          com.google.aetherux.protocol.PluginCall.newBuilder()
            .setFilePicker(com.google.aetherux.protocol.FilePickerRequest.getDefaultInstance())
            .build(),
        engine = engine,
        viewportState = viewportState,
        scope = scope,
        stateStore = stateStore,
      )
      assertThat(stateStore.getState("sys.device.file_picker")).isNull()
      assertThat(trustProbe.callCount).isEqualTo(0)

      viewportState.isTrusted = true
      dispatchNativePluginCall(
        call =
          com.google.aetherux.protocol.PluginCall.newBuilder()
            .setFilePicker(com.google.aetherux.protocol.FilePickerRequest.getDefaultInstance())
            .build(),
        engine = engine,
        viewportState = viewportState,
        scope = scope,
        stateStore = stateStore,
      )
      assertThat(stateStore.getState("sys.device.file_picker")).isEqualTo("picked")
      assertThat(trustProbe.callCount).isEqualTo(1)
    } finally {
      com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = null
    }
    viewportState.close()
  }

  /**
   * Test double for [com.google.aetherux.adapter.FilePickerAdapter].
   *
   * Answers synchronously, which is what lets these tests assert without an idling resource. The
   * real `ActivityResultFilePickerAdapter` is inherently async, so the *dispatcher* is what is
   * under test here, not the UI.
   */
  private class RecordingFilePickerAdapter(
    private val result: List<com.google.aetherux.adapter.PickedFile>?
  ) : com.google.aetherux.adapter.FilePickerAdapter {
    var lastOptions: com.google.aetherux.adapter.FilePickerOptions? = null
    var callCount = 0

    override fun showFilePicker(
      options: com.google.aetherux.adapter.FilePickerOptions,
      onResult: (List<com.google.aetherux.adapter.PickedFile>?) -> Unit,
    ) {
      lastOptions = options
      callCount++
      onResult(result)
    }
  }

  /**
   * `device.showFilePicker` is adapter-backed, and its three outcomes are distinguishable.
   *
   * - **picked** → resolves, state `"picked"`, uri/name mirrored into state.
   * - **cancelled** (empty list) → *resolves*, state `"cancelled"`. Declining is an ordinary
   *   outcome; rejecting would force a `.catch` on every caller and invite swallowing real errors.
   * - **unavailable** (no adapter) → state `"unavailable"`, and the promise rejects.
   *
   * Also pins that `mimeTypes`/`multiple` reach the adapter at all.
   */
  @Test
  fun testDeviceFilePickerReportsPickedCancelledAndUnavailable() {
    val stateStore = StateStore()
    val engine = AotEngine(stateStore)
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val viewportState = trustedViewportState()

    val picked =
      RecordingFilePickerAdapter(
        listOf(
          com.google.aetherux.adapter.PickedFile("content://docs/1", "quarterly report.pdf"),
          com.google.aetherux.adapter.PickedFile("content://docs/2", "notes.txt"),
        )
      )
    com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = picked
    try {
      dispatchNativePluginCall(
        call =
          com.google.aetherux.protocol.PluginCall.newBuilder()
            .setFilePicker(
              com.google.aetherux.protocol.FilePickerRequest.newBuilder()
                .addMimeTypes("application/pdf")
                .addMimeTypes("text/plain")
                .setMultiple(true)
                .build()
            )
            .build(),
        engine = engine,
        viewportState = viewportState,
        scope = scope,
        stateStore = stateStore,
      )
      assertThat(stateStore.getState("sys.device.file_picker")).isEqualTo("picked")
      assertThat(stateStore.getState("sys.device.file_picker.uri")).isEqualTo("content://docs/1")
      assertThat(stateStore.getState("sys.device.file_picker.name"))
        .isEqualTo("quarterly report.pdf")
      assertThat(picked.lastOptions?.mimeTypes)
        .containsExactly("application/pdf", "text/plain")
        .inOrder()
      assertThat(picked.lastOptions?.multiple).isTrue()
    } finally {
      com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = null
    }

    // Cancellation must be distinguishable from a successful pick.
    com.google.aetherux.adapter.DeviceHardware.filePickerAdapter =
      RecordingFilePickerAdapter(emptyList())
    try {
      dispatchNativePluginCall(
        call =
          com.google.aetherux.protocol.PluginCall.newBuilder()
            .setFilePicker(com.google.aetherux.protocol.FilePickerRequest.getDefaultInstance())
            .build(),
        engine = engine,
        viewportState = viewportState,
        scope = scope,
        stateStore = stateStore,
      )
      assertThat(stateStore.getState("sys.device.file_picker")).isEqualTo("cancelled")
    } finally {
      com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = null
    }

    // No adapter at all: neither a pick nor a cancellation.
    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setFilePicker(com.google.aetherux.protocol.FilePickerRequest.getDefaultInstance())
          .build(),
      engine = engine,
      viewportState = viewportState,
      scope = scope,
      stateStore = stateStore,
    )
    assertThat(stateStore.getState("sys.device.file_picker")).isEqualTo("unavailable")

    viewportState.close()
  }

  /**
   * PickedFiles proto resolution into the Boa runtime survives file names containing quotes,
   * backslashes, and newlines without any JSON string interpolation.
   */
  @Test
  fun testFilePickerResultEscapesHostileFileNames() {
    val stateStore = StateStore()
    val engine = AotEngine(stateStore)
    val viewportState = trustedViewportState()
    viewportState.isTrusted = true

    val hostileName = "we\"ird\\name\n.txt"
    com.google.aetherux.adapter.DeviceHardware.filePickerAdapter =
      RecordingFilePickerAdapter(
        listOf(com.google.aetherux.adapter.PickedFile("content://x/1", hostileName))
      )
    try {
      val response =
        engine.evaluateScript(
          """
          Aether.device.showFilePicker({ mimeTypes: ["text/plain"] }).then(function(r) {
            Aether.write("picked.status", r.status);
            Aether.write("picked.name", r.name);
            Aether.write("picked.uri", r.files[0].uri);
          });
          """
            .trimIndent(),
          "global",
          true,
          listOf("*"),
        )
      assertThat(response.pluginCallsList.size).isEqualTo(1)

      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = response.pluginCallsList[0],
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
      }

      assertThat(stateStore.getState("picked.status")).isEqualTo("picked")
      assertThat(stateStore.getState("picked.name")).isEqualTo(hostileName)
      assertThat(stateStore.getState("picked.uri")).isEqualTo("content://x/1")
    } finally {
      com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = null
      viewportState.close()
      engine.close()
      stateStore.close()
    }
  }

  /**
   * Boa `router.push` goes through the same enforcement as the proto NAVIGATE command: an untrusted
   * script cannot push an unsafe scheme (no layout fetch, no history entry), while a trusted push
   * fetches the layout and records history via NAVIGATE.
   */
  @Test
  fun testProtoNativePluginRouterPushEnforcesSchemeAndRecordsHistoryViaNavigate() {
    val stateStore = StateStore()
    val engine = AotEngine(stateStore)
    val viewportState = trustedViewportState()
    com.google.aetherux.render.NavigationHistoryStack.clear()

    val fetchedUrls = java.util.concurrent.CopyOnWriteArrayList<String>()
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      fetchedUrls.add(url.toString())
      throw java.io.IOException("no layout server in unit tests")
    }
    try {
      viewportState.isTrusted = false
      withAwaitedScope { scope ->
        for (hostile in listOf("javascript:alert(1)", "data:text/html,x", "file:///etc/passwd")) {
          dispatchNativePluginCall(
            call =
              com.google.aetherux.protocol.PluginCall.newBuilder()
                .setRouterPush(
                  com.google.aetherux.protocol.RouterPushRequest.newBuilder()
                    .setPath(hostile)
                    .build()
                )
                .build(),
            engine = engine,
            viewportState = viewportState,
            scope = scope,
            stateStore = stateStore,
          )
        }
        // Privileged host routes are blocked before any fetch as well.
        dispatchNativePluginCall(
          call =
            com.google.aetherux.protocol.PluginCall.newBuilder()
              .setRouterPush(
                com.google.aetherux.protocol.RouterPushRequest.newBuilder()
                  .setPath("/settings/security")
                  .build()
              )
              .build(),
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
      }
      assertThat(fetchedUrls).isEmpty()
      assertThat(com.google.aetherux.render.NavigationHistoryStack.getBackStack()).isEmpty()

      // A trusted push to an in-page route is handled by NAVIGATE without a network round
      // trip: it becomes the active route and is recorded in history.
      viewportState.isTrusted = true
      stateStore.setState("_aether_known_routes./demo/tabs/two", "true")
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call =
            com.google.aetherux.protocol.PluginCall.newBuilder()
              .setRouterPush(
                com.google.aetherux.protocol.RouterPushRequest.newBuilder()
                  .setPath("/demo/tabs/two")
                  .setTransition(
                    com.google.aetherux.protocol.ScreenTransition.SCREEN_TRANSITION_FADE
                  )
                  .build()
              )
              .build(),
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
      }
      assertThat(stateStore.getState("sys.active_route")).isEqualTo("/demo/tabs/two")
      assertThat(com.google.aetherux.render.NavigationHistoryStack.getBackStack())
        .containsExactly("/demo/tabs/two")
      assertThat(fetchedUrls).isEmpty()

      // A trusted push to a route nothing has installed asks the *configured* layout server for
      // that exact route (not the emulator loopback the SDK falls back to when no server is
      // configured), at the route's own URL as the harness requests it.
      viewportState.serverBaseUrl = "https://layouts.example.test/"
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call =
            com.google.aetherux.protocol.PluginCall.newBuilder()
              .setRouterPush(
                com.google.aetherux.protocol.RouterPushRequest.newBuilder()
                  .setPath("/demo/details")
                  .build()
              )
              .build(),
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
      }
      assertThat(fetchedUrls).hasSize(1)
      assertThat(fetchedUrls[0]).isEqualTo("https://layouts.example.test/demo/details.pb")
    } finally {
      urlConnectionFactory = originalFactory
      com.google.aetherux.render.NavigationHistoryStack.clear()
    }
    viewportState.close()
  }

  /** Move 6 security parity: untrusted `BATCH` truncates at `MAX_ACTION_BATCH_UNTRUSTED` (8). */
  @Test
  fun testProtoUntrustedBatchTruncatesAtMaxActionBatchUntrusted() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    val batch = com.google.aetherux.protocol.BatchParams.newBuilder()
    for (i in 0 until 12) {
      batch.addCommands(
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
          it.setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey("batch_item_$i")
              .setValue(lit("set"))
          )
        }
      )
    }

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_BATCH) {
          it.setBatchParams(batch)
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )

    for (i in 0 until 8) {
      assertThat(stateStore.getState("batch_item_$i")).isEqualTo("set")
    }
    for (i in 8 until 12) {
      assertThat(stateStore.getState("batch_item_$i")).isNull()
    }
    viewportState.close()
  }

  /**
   * Move 6 security parity: untrusted nested commands beyond `MAX_RECURSION_DEPTH_UNTRUSTED` (3)
   * are rejected, while the same nesting on a trusted route still reaches the leaf.
   */
  @Test
  fun testProtoUntrustedRecursionDepthLimitBlocksDeepNesting() {
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    fun nested(): com.google.aetherux.protocol.Command {
      var current =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
          it.setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey("deep_leaf")
              .setValue(lit("reached"))
          )
        }
      // Wrap 4 levels deep (depth 0 -> 1 -> 2 -> 3 -> blocked on an untrusted route).
      repeat(4) {
        val inner = current
        current =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_BATCH) { b ->
            b.setBatchParams(
              com.google.aetherux.protocol.BatchParams.newBuilder().addCommands(inner)
            )
          }
      }
      return current
    }

    val untrustedStore = StateStore()
    val untrusted = trustedViewportState()
    untrusted.isTrusted = false
    handleProtoCommand(
      cmd = nested(),
      stateStore = untrustedStore,
      scope = scope,
      viewportState = untrusted,
    )
    assertThat(untrustedStore.getState("deep_leaf")).isNull()
    untrusted.close()

    val trustedStore = StateStore()
    val trusted = trustedViewportState()
    handleProtoCommand(
      cmd = nested(),
      stateStore = trustedStore,
      scope = scope,
      viewportState = trusted,
    )
    assertThat(trustedStore.getState("deep_leaf")).isEqualTo("reached")
    trusted.close()
  }

  private fun setLit(key: String, value: String) =
    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
      it.setSetStateParams(
        com.google.aetherux.protocol.SetStateParams.newBuilder().setKey(key).setValue(lit(value))
      )
    }

  private fun batchOf(vararg cmds: com.google.aetherux.protocol.Command) =
    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_BATCH) {
      it.setBatchParams(
        com.google.aetherux.protocol.BatchParams.newBuilder().addAllCommands(cmds.toList())
      )
    }

  /**
   * An action's own commands run at depth 0, as on iOS and web (STATE_SEMANTICS.md §18): an
   * untrusted route still runs a write nested two lists deep (depth 2) and refuses one at depth 3.
   */
  @Test
  fun actionCommandsDispatchAtDepthZero() {
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val action =
      com.google.aetherux.protocol.Action.newBuilder()
        .setTrigger("onClick")
        .addCommands(batchOf(batchOf(setLit("depth2", "set"), batchOf(setLit("depth3", "set")))))
        .build()
    com.google.aetherux.handleProtoAction(
      action,
      stateStore,
      viewportState = viewportState,
      scope = scope,
    )
    assertThat(stateStore.getState("depth2")).isEqualTo("set")
    assertThat(stateStore.getState("depth3")).isNull()
    viewportState.close()
  }

  /** `PARALLEL` runs `on_success` after every child, so it reads their writes (§6). */
  @Test
  fun parallelOnSuccessRunsAfterItsChildren() {
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val joined =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey("children_done")
            .setValue(lit("yes"))
        )
      }
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_PARALLEL) {
          it.setParallelCommandParams(
            com.google.aetherux.protocol.ParallelCommandParams.newBuilder()
              .addCommands(setLit("left", "L"))
              .addCommands(setLit("right", "R"))
              .addOnSuccess(joined)
          )
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )
    // Synchronously, without running the scope: the children ran inline, then on_success.
    assertThat(stateStore.getState("left")).isEqualTo("L")
    assertThat(stateStore.getState("right")).isEqualTo("R")
    assertThat(stateStore.getState("children_done")).isEqualTo("yes")
    viewportState.close()
  }

  /**
   * The `clipboard` plugin applies the CLIPBOARD command's untrusted rules: no reads, writes only
   * after a gesture, and at most 10000 characters, an over-long write refused whole with the same
   * message (STATE_SEMANTICS.md §6).
   */
  @Test
  fun clipboardPluginRefusesUntrustedWritesOverTheCap() {
    assertThat(
        com.google.aetherux.render.untrustedClipboardPluginDenial(
          isRead = false,
          hasUserActivation = true,
          textLength = 10_000,
        )
      )
      .isNull()
    assertThat(
        com.google.aetherux.render.untrustedClipboardPluginDenial(
          isRead = false,
          hasUserActivation = true,
          textLength = 10_001,
        )
      )
      .isEqualTo("clipboard.writeText on an untrusted route is limited to 10000 characters")
    assertThat(
        com.google.aetherux.render.untrustedClipboardPluginDenial(
          isRead = false,
          hasUserActivation = false,
          textLength = 1,
        )
      )
      .isEqualTo("SecurityError: Clipboard write on an untrusted route needs a user gesture")
    assertThat(
        com.google.aetherux.render.untrustedClipboardPluginDenial(
          isRead = true,
          hasUserActivation = true,
          textLength = 0,
        )
      )
      .isEqualTo("SecurityError: Clipboard read is blocked on untrusted routes")
  }

  /** `HAPTIC` records the pattern it played, even with no vibrator (no context here). */
  @Test
  fun hapticRecordsLastTypeWithoutHardware() {
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_HAPTIC) {
          it.setHapticParams(
            com.google.aetherux.protocol.HapticParams.newBuilder()
              .setPattern(
                com.google.aetherux.protocol.HapticPattern.HAPTIC_PATTERN_NOTIFICATION_WARNING
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )
    assertThat(stateStore.getState("sys.haptic.last_type")).isEqualTo("warning")
    viewportState.close()
  }

  /** Move 6 security parity: untrusted `FETCH_RESOURCE` blocks endpoints off the RPC allowlist. */
  @Test
  fun testProtoUntrustedFetchResourceBlocksUnallowedRpc() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    viewportState.allowedRpc = listOf("https://api.example.com/*")
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE) {
          it.setFetchResourceParams(
            com.google.aetherux.protocol.FetchResourceParams.newBuilder()
              .setResourceId("secret_feed")
              .setUrl("https://evil.example.com/steal")
              .setForceRefetch(true)
          )
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )

    // The fetch never starts: no loading status, no URL registration.
    assertThat(stateStore.getState("resource.secret_feed.status")).isNull()
    assertThat(stateStore.getState("resource.secret_feed.url")).isNull()
    viewportState.close()
  }

  /**
   * Move 6 security parity: untrusted `TOGGLE_STATE` isolates `storage.*` and `session.*` keys
   * under `sandbox.*`, the same way SET_STATE does.
   */
  @Test
  fun testProtoUntrustedToggleStateSandboxesStorageAndSessionKeys() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    stateStore.setState("storage.dark_mode", "false")

    val toggle =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
        it.setToggleStateParams(
          com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("storage.dark_mode")
        )
      }
    handleProtoCommand(
      cmd = toggle,
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )

    // The persisted key is untouched; the sandbox copy flips, and flips back on a second toggle.
    assertThat(stateStore.getState("storage.dark_mode")).isEqualTo("false")
    assertThat(stateStore.getState("sandbox.storage.dark_mode")).isEqualTo("true")
    handleProtoCommand(
      cmd = toggle,
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )
    assertThat(stateStore.getState("sandbox.storage.dark_mode")).isEqualTo("false")
    assertThat(stateStore.getState("storage.dark_mode")).isEqualTo("false")
    viewportState.close()
  }

  /**
   * `DELAYED` sleeps are clamped to a floor/ceiling so a layout cannot spin or park a coroutine.
   */
  @Test
  fun testProtoDelayedClampsSleepToFloorAndCeiling() {
    val c = com.google.aetherux.render.SecurityConstants
    // Untrusted: floor at MIN_DELAY_MS_UNTRUSTED, ceiling at MAX_SLEEP_MS_UNTRUSTED.
    assertThat(com.google.aetherux.render.clampDelayMs(0L, isTrusted = false))
      .isEqualTo(c.MIN_DELAY_MS_UNTRUSTED)
    assertThat(com.google.aetherux.render.clampDelayMs(-5L, isTrusted = false))
      .isEqualTo(c.MIN_DELAY_MS_UNTRUSTED)
    assertThat(com.google.aetherux.render.clampDelayMs(250L, isTrusted = false)).isEqualTo(250L)
    assertThat(com.google.aetherux.render.clampDelayMs(Int.MAX_VALUE.toLong(), isTrusted = false))
      .isEqualTo(c.MAX_SLEEP_MS_UNTRUSTED)
    // Trusted: no floor, higher ceiling.
    assertThat(com.google.aetherux.render.clampDelayMs(0L, isTrusted = true)).isEqualTo(0L)
    assertThat(com.google.aetherux.render.clampDelayMs(Int.MAX_VALUE.toLong(), isTrusted = true))
      .isEqualTo(c.MAX_SLEEP_MS_TRUSTED)
    assertThat(c.MAX_SLEEP_MS_UNTRUSTED).isLessThan(c.MAX_SLEEP_MS_TRUSTED)
  }

  /**
   * `triggerRoutePrefetch` must fall back to `RuntimeEnv.baseUrl` when `serverBaseUrl` is empty,
   * attach route credentials only for a trusted host route (STATE_SEMANTICS §22 Rule 1.3), never
   * for an untrusted route or in an `originSession`, resolve against `serverBaseUrl`, avoid
   * populating the host's `ResourceCacheManager` from either, and always disconnect its HTTP
   * connection.
   */
  @Test
  fun triggerRoutePrefetchRespectsOriginSessionAndConnectionLifecycle() {
    val prevPolicy = com.google.aetherux.render.Auth.policy
    val prevProvider = com.google.aetherux.render.Auth.provider
    val prevBaseUrl = com.google.aetherux.render.RuntimeEnv.baseUrl
    val prevFactory = urlConnectionFactory
    val requested =
      java.util.concurrent.CopyOnWriteArrayList<Triple<String, String?, Boolean>>()
    var disconnects = 0

    class RecordingConn(url: java.net.URL) : java.net.HttpURLConnection(url) {
      private var recorded = false

      override fun connect() {}

      override fun disconnect() {
        disconnects++
      }

      override fun usingProxy() = false

      override fun getResponseCode(): Int {
        if (!recorded) {
          recorded = true
          requested.add(
            Triple(url.toString(), getRequestProperty("Authorization"), instanceFollowRedirects)
          )
        }
        return 200
      }

      override fun getInputStream() = java.io.ByteArrayInputStream(byteArrayOf(1, 2, 3))
    }

    com.google.aetherux.render.Auth.policy =
      com.google.aetherux.render.AuthPolicy(
        enabled = true,
        mode = 2,
        origins = listOf("https://session.example"),
      )
    com.google.aetherux.render.Auth.provider =
      object : com.google.aetherux.render.CredentialProvider {
        override fun credentialFor(request: com.google.aetherux.render.CredentialRequest) =
          com.google.aetherux.render.Credential.bearer("host_secret_token")
      }
    com.google.aetherux.render.RuntimeEnv.baseUrl = "https://host.example"
    urlConnectionFactory = { url -> RecordingConn(url) }

    val hostStore = StateStore()
    // Leave serverBaseUrl empty ("") to verify fallback to RuntimeEnv.baseUrl.
    val hostUntrustedVp = trustedViewportState().apply { isTrusted = false }
    val hostTrustedVp = trustedViewportState()
    val sessionStore = StateStore()
    val sessionVp =
      trustedViewportState().apply {
        isTrusted = true
        sessionOrigin = "https://session.example"
        serverBaseUrl = "https://session.example"
      }
    try {
      com.google.aetherux.render.ResourceCacheManager.clear()
      withAwaitedScope { scope ->
        com.google.aetherux.render.triggerRoutePrefetch(
          targetUrl = "/host_prefetch_page",
          stateStore = hostStore,
          layoutCache = null,
          scope = scope,
          viewportState = hostTrustedVp,
        )
        com.google.aetherux.render.triggerRoutePrefetch(
          targetUrl = "/untrusted_prefetch_page",
          stateStore = hostStore,
          layoutCache = null,
          scope = scope,
          viewportState = hostUntrustedVp,
        )
        com.google.aetherux.render.triggerRoutePrefetch(
          targetUrl = "/session_prefetch_page",
          stateStore = sessionStore,
          layoutCache = null,
          scope = scope,
          viewportState = sessionVp,
        )
      }
      assertThat(requested)
        .containsExactly(
          Triple("https://host.example/host_prefetch_page.pb", "Bearer host_secret_token", true),
          Triple("https://host.example/untrusted_prefetch_page.pb", null, false),
          Triple("https://session.example/session_prefetch_page.pb", null, false),
        )
      assertThat(disconnects).isEqualTo(3)
      assertThat(
          com.google.aetherux.render.ResourceCacheManager.get("prefetch:/untrusted_prefetch_page")
        )
        .isNull()
      assertThat(
          com.google.aetherux.render.ResourceCacheManager.get("prefetch:/host_prefetch_page")
        )
        .isNotNull()
      assertThat(
          com.google.aetherux.render.ResourceCacheManager.get("prefetch:/session_prefetch_page")
        )
        .isNull()
    } finally {
      com.google.aetherux.render.ResourceCacheManager.clear()
      urlConnectionFactory = prevFactory
      com.google.aetherux.render.RuntimeEnv.baseUrl = prevBaseUrl
      com.google.aetherux.render.Auth.provider = prevProvider
      com.google.aetherux.render.Auth.policy = prevPolicy
      hostTrustedVp.close()
      hostUntrustedVp.close()
      sessionVp.close()
      hostStore.close()
      sessionStore.close()
    }
  }

  /**
   * `executeFetchResource` and `executeInvalidateResources` must suppress credentials in an
   * `originSession` (even when `Auth.policy.origins` lists the session origin), isolate the host's
   * `ResourceCacheManager` from session reads/writes/evictions, and always disconnect HTTP
   * connections.
   */
  @Test
  fun executeFetchResourceIsolatesOriginSessionAndDisconnectsConnection() {
    val prevPolicy = com.google.aetherux.render.Auth.policy
    val prevProvider = com.google.aetherux.render.Auth.provider
    val prevBaseUrl = com.google.aetherux.render.RuntimeEnv.baseUrl
    val prevFactory = urlConnectionFactory
    val requested =
      java.util.concurrent.CopyOnWriteArrayList<Triple<String, String?, Pair<Boolean, Boolean>>>()
    val disconnects = java.util.concurrent.atomic.AtomicInteger(0)

    class RecordingResourceConn(url: java.net.URL) : java.net.HttpURLConnection(url) {
      private var recorded = false

      override fun connect() {}

      override fun disconnect() {
        disconnects.incrementAndGet()
      }

      override fun usingProxy() = false

      override fun getContentType(): String = "application/json"

      override fun getResponseCode(): Int {
        if (!recorded) {
          recorded = true
          requested.add(
            Triple(
              url.toString(),
              getRequestProperty("Authorization"),
              useCaches to instanceFollowRedirects,
            )
          )
        }
        return if (url.toString().contains("fail")) 500 else 200
      }

      override fun getInputStream() =
        java.io.ByteArrayInputStream("""{"source":"${url.host}"}""".toByteArray(Charsets.UTF_8))
    }

    com.google.aetherux.render.Auth.policy =
      com.google.aetherux.render.AuthPolicy(
        enabled = true,
        mode = 2,
        origins = listOf("https://session.example"),
      )
    com.google.aetherux.render.Auth.provider =
      object : com.google.aetherux.render.CredentialProvider {
        override fun credentialFor(request: com.google.aetherux.render.CredentialRequest) =
          com.google.aetherux.render.Credential.bearer("host_secret_token")
      }
    com.google.aetherux.render.RuntimeEnv.baseUrl = "https://host.example"
    urlConnectionFactory = { url -> RecordingResourceConn(url) }

    val hostStore = StateStore()
    val hostVp =
      trustedViewportState().apply {
        isTrusted = true
        serverBaseUrl = "https://host.example"
      }
    val sessionStore = StateStore()
    val sessionVp =
      trustedViewportState().apply {
        isTrusted = true
        sessionOrigin = "https://session.example"
        serverBaseUrl = "https://session.example"
      }
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    fun awaitUntil(condition: () -> Boolean) {
      val deadline = System.currentTimeMillis() + 5_000
      while (!condition() && System.currentTimeMillis() < deadline) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(20)
      }
      assertThat(condition()).isTrue()
    }

    try {
      com.google.aetherux.render.ResourceCacheManager.clear()
      val hostCacheBody = """{"source":"host-cache"}""".toByteArray(Charsets.UTF_8)
      com.google.aetherux.render.ResourceCacheManager.put(
        "users",
        "/api/users",
        "application/json",
        hostCacheBody,
        resolvedUrl = "https://host.example/api/users",
      )

      val fetchUsers =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE) {
          it.setFetchResourceParams(
            com.google.aetherux.protocol.FetchResourceParams.newBuilder()
              .setResourceId("users")
              .setUrl("/api/users")
          )
        }
      val fetchFail =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE) {
          it.setFetchResourceParams(
            com.google.aetherux.protocol.FetchResourceParams.newBuilder()
              .setResourceId("fail_res")
              .setUrl("/api/fail")
          )
        }
      val invalidateUsers =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVALIDATE_RESOURCES) {
          it.setInvalidateResourcesParams(
            com.google.aetherux.protocol.InvalidateResourcesParams.newBuilder()
              .setTagPattern("users")
          )
        }

      // Session must not replay host cache, attach host credentials, or overwrite host cache.
      handleProtoCommand(fetchUsers, sessionStore, scope, viewportState = sessionVp)
      awaitUntil {
        sessionStore.getState("resource.users.status") == "loaded" && disconnects.get() >= 1
      }
      handleProtoCommand(fetchFail, sessionStore, scope, viewportState = sessionVp)
      awaitUntil {
        sessionStore.getState("resource.fail_res.status") == "error" && disconnects.get() >= 2
      }
      // Session invalidation must not evict host ResourceCacheManager entries.
      handleProtoCommand(invalidateUsers, sessionStore, scope, viewportState = sessionVp)
      org.robolectric.shadows.ShadowLooper.idleMainLooper()

      assertThat(sessionStore.getState("users")).isEqualTo("""{"source":"session.example"}""")
      assertThat(requested)
        .containsExactly(
          Triple(
            "https://session.example/api/users",
            null,
            false to false,
          ),
          Triple(
            "https://session.example/api/fail",
            null,
            false to false,
          ),
        )
      assertThat(disconnects.get()).isEqualTo(2)
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("users")?.body)
        .isEqualTo(hostCacheBody)

      // Host route still replays cache and, on forceRefetch, attaches host credentials + disconnects.
      handleProtoCommand(fetchUsers, hostStore, scope, viewportState = hostVp)
      assertThat(hostStore.getState("users")).isEqualTo("""{"source":"host-cache"}""")
      assertThat(disconnects.get()).isEqualTo(2)

      val hostRefetch =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE) {
          it.setFetchResourceParams(
            com.google.aetherux.protocol.FetchResourceParams.newBuilder()
              .setResourceId("users")
              .setUrl("/api/users")
              .setForceRefetch(true)
          )
        }
      handleProtoCommand(hostRefetch, hostStore, scope, viewportState = hostVp)
      awaitUntil {
        hostStore.getState("users") == """{"source":"host.example"}""" && disconnects.get() >= 3
      }
      assertThat(requested).hasSize(3)
      assertThat(requested[2])
        .isEqualTo(
          Triple(
            "https://host.example/api/users",
            "Bearer host_secret_token",
            true to true,
          )
        )
      assertThat(disconnects.get()).isEqualTo(3)
      assertThat(com.google.aetherux.render.ResourceCacheManager.get("users")?.body)
        .isEqualTo("""{"source":"host.example"}""".toByteArray(Charsets.UTF_8))
    } finally {
      scope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
      com.google.aetherux.render.ResourceCacheManager.clear()
      urlConnectionFactory = prevFactory
      com.google.aetherux.render.RuntimeEnv.baseUrl = prevBaseUrl
      com.google.aetherux.render.Auth.provider = prevProvider
      com.google.aetherux.render.Auth.policy = prevPolicy
      hostVp.close()
      sessionVp.close()
      hostStore.close()
      sessionStore.close()
    }
  }

  /**
   * An untrusted route whose declarative `UIScreen.resources` includes a URL excluded by
   * `allowedRpc` must keep that URL blocked when `COMMAND_TYPE_INVALIDATE_RESOURCES` refetches it
   * by tag pattern (`promo_*`).
   */
  @Test
  fun untrustedInvalidateResourcesEnforcesAllowedRpc() {
    val prevFactory = urlConnectionFactory
    val requested = java.util.concurrent.CopyOnWriteArrayList<String>()

    class RecordingConn(url: java.net.URL) : java.net.HttpURLConnection(url) {
      private var recorded = false

      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy() = false

      override fun getContentType(): String = "application/json"

      override fun getResponseCode(): Int {
        if (!recorded) {
          recorded = true
          requested.add(url.toString())
        }
        return 200
      }

      override fun getInputStream() =
        java.io.ByteArrayInputStream("""{"ok":true}""".toByteArray(Charsets.UTF_8))
    }

    urlConnectionFactory = { url -> RecordingConn(url) }
    val store = StateStore()
    val untrustedVp =
      trustedViewportState().apply {
        isTrusted = false
        currentRoute = "/promo"
        allowedRpc = listOf("https://allowed.example/*")
      }
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    fun awaitUntil(condition: () -> Boolean) {
      val deadline = System.currentTimeMillis() + 5_000
      while (!condition() && System.currentTimeMillis() < deadline) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(20)
      }
      assertThat(condition()).isTrue()
    }

    try {
      com.google.aetherux.render.ResourceCacheManager.clear()
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("promo_screen")
          .setRoot(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("promo_root")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
              .build()
          )
          .addResources(
            com.google.aetherux.protocol.Resource.newBuilder()
              .setId("promo_leak")
              .setFetchUrl("https://attacker.example/exfil")
              .addTags("promo_leak")
              .build()
          )
          .addResources(
            com.google.aetherux.protocol.Resource.newBuilder()
              .setId("promo_ok")
              .setFetchUrl("https://allowed.example/feed")
              .addTags("promo_ok")
              .build()
          )
          .build()
      com.google.aetherux.render.applySerializedLayout(TestLinker.linked(screen), untrustedVp, store)

      com.google.aetherux.render.fetchDeclarativeResources(
        listOf("promo_leak", "promo_ok"),
        store,
        untrustedVp,
        scope,
      )
      awaitUntil { requested.size == 1 && store.getState("promo_ok") != null }
      assertThat(requested).containsExactly("https://allowed.example/feed")

      val invCmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVALIDATE_RESOURCES) {
          it.setInvalidateResourcesParams(
            com.google.aetherux.protocol.InvalidateResourcesParams.newBuilder()
              .setTagPattern("promo_*")
          )
        }
      handleProtoCommand(invCmd, store, scope, viewportState = untrustedVp)
      awaitUntil { requested.size == 2 }
      assertThat(requested)
        .containsExactly("https://allowed.example/feed", "https://allowed.example/feed")
    } finally {
      scope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
      com.google.aetherux.render.ResourceCacheManager.clear()
      urlConnectionFactory = prevFactory
      untrustedVp.close()
      store.close()
    }
  }

  @Test
  fun testSimpleCanvasDrawing() {
    val bitmap = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.drawColor(android.graphics.Color.RED)

    val paint = android.graphics.Paint()
    paint.color = android.graphics.Color.BLUE
    canvas.drawRect(10f, 10f, 90f, 90f, paint)

    println("[Debug Pixel 50,50] color=${bitmap.getPixel(50, 50)}")
    println("[Debug Pixel 5,5] color=${bitmap.getPixel(5, 5)}")

    val localFile = File("/tmp/snapshots/test_simple_canvas.png")
    localFile.parentFile?.mkdirs()
    if (localFile.exists()) localFile.delete()
    java.io.FileOutputStream(localFile).use { out ->
      bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out)
    }
    println("[Debug Simple Canvas] Saved to: ${localFile.absolutePath}")
  }

  @Test
  fun testUntrustedRunStateDerivationAndModuleIsolateRoutesAndFlushPlugins() {
    val storeA = StateStore()
    val storeB = StateStore()
    val vpA = com.google.aetherux.render.AetherHostState()
    val vpB = com.google.aetherux.render.AetherHostState()
    try {
      storeA.setRouteTrusted(false)
      storeB.setRouteTrusted(false)
      val rootNode =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("root")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
          .build()
      val screenA =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("route_a")
          .setRoot(rootNode)
          .setScriptModule(
            "globalThis.__auditRouteA = 'secretA'; setTimeout(function() {}, 60);"
          )
          .build()
      val screenB =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("route_b")
          .setRoot(rootNode)
          .setScriptModule("globalThis.__auditRouteB = typeof globalThis.__auditRouteA;")
          .build()
      com.google.aetherux.render.applySerializedLayout(TestLinker.linked(screenA), vpA, storeA)
      com.google.aetherux.render.applySerializedLayout(TestLinker.linked(screenB), vpB, storeB)
      val engineA = vpA.getOrCreateEngine(storeA)
      val engineB = vpB.getOrCreateEngine(storeB)

      // No sys.active_route is set; explicit namespace must keep /route/a and /route/b separate
      // and flush plugin calls from both runStateDerivationAndFlush and evaluateScriptModule.
      val derivA = engineA.runStateDerivationAndFlush(vpA, "/route/a")
      assertThat(derivA.pluginCallsList).hasSize(1)

      engineB.runStateDerivationAndFlush(vpB, "/route/b")
      val probeB =
        engineB.evaluateScript(
          script = "return String(globalThis.__auditRouteB);",
          namespaceId = "/route/b",
          isTrusted = false,
        )
      assertThat(probeB.result).isEqualTo("undefined")

      val modA =
        engineA.evaluateScriptModule(
          script = "setTimeout(function() {}, 60);",
          namespaceId = "/route/a",
          isTrusted = true,
        )
      assertThat(modA.pluginCallsList).hasSize(1)
    } finally {
      vpA.close()
      vpB.close()
      storeA.close()
      storeB.close()
    }
  }

  @Test
  fun testHostInvokeAsyncRegistryAndSecurity() {
    fun stringDelta(key: String, value: String): ByteArray =
      com.google.aetherux.protocol.StateDelta.newBuilder()
        .addOperations(
          com.google.aetherux.protocol.StatePatchOperation.newBuilder()
            .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
            .setStatePath(key)
            .setValue(com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(value))
        )
        .build()
        .toByteArray()

    val stateStore = StateStore()
    stateStore.setRouteTrusted(true)
    val engine = AotEngine(stateStore)
    val viewportState = trustedViewportState().apply { isTrusted = true }
    val guestStore = StateStore()
    val guestVp = trustedViewportState().apply { isTrusted = true }
    val guestEngine = guestVp.getOrCreateEngine(guestStore)
    val sessionVp =
      trustedViewportState().apply {
        isTrusted = true
        sessionOrigin = "https://foreign.example"
      }
    val untrustedStore = StateStore()
    untrustedStore.setRouteTrusted(false)
    val untrustedEngine = AotEngine(untrustedStore)
    val untrustedVp = trustedViewportState().apply { isTrusted = false }

    val registry = com.google.aetherux.render.HostFunctionRegistry
    registry.register("test.sync") { call -> stringDelta("sync_arg", call.args["v"].orEmpty()) }
    registry.registerAsync("test.async") { call, cb ->
      val delta = stringDelta("delta_key", "applied_first")
      val json = """{"flag":"${call.args["flag"]}","n":"${call.args["n"]}"}"""
      cb.complete(Result.success(com.google.aetherux.render.HostFunctionReply(json, delta)))
      // Second completion must be ignored (at-most-once delivery).
      cb.complete(Result.failure(IllegalStateException("duplicate")))
    }
    registry.registerAsync("test.public", allowUntrusted = true) { _, cb ->
      cb.complete(Result.success(com.google.aetherux.render.HostFunctionReply("\"pub\"")))
    }
    registry.registerAsync("test.throw") { _, _ -> throw IllegalStateException("host boom") }
    registry.registerAsync("test.huge") { _, cb ->
      val big = "\"${"x".repeat(256 * 1024)}\""
      cb.complete(
        Result.success(
          com.google.aetherux.render.HostFunctionReply(big, stringDelta("huge_delta", "bad"))
        )
      )
    }
    registry.registerAsync("aether.reserved", allowUntrusted = true) { _, cb ->
      cb.complete(Result.success(com.google.aetherux.render.HostFunctionReply("\"nope\"")))
    }

    val guestHandle =
      com.google.aetherux.render.McpAppGuestHandle(
        embedId = "embed_host",
        guestStore = guestStore,
        guestViewport = guestVp,
        guestEngine = guestEngine,
        onWakeup = {},
        onToolCall = { _, _ -> },
        onOpenLink = {},
      )
    com.google.aetherux.render.McpAppGuestRegistry.register(guestHandle)

    try {
      val resp =
        engine.evaluateScript(
          """
          Aether.host('test.sync', { v: 'ok' }).then(function(r) {
            Aether.write('sync_res', String(r));
          });
          Aether.host('test.async', { flag: true, n: 7 }).then(function(r) {
            Aether.write('async_res', r.flag + ':' + r.n + '|' + Aether.read('delta_key'));
          });
          Aether.host('test.missing').then(function(r) {
            Aether.write('missing_res', String(r));
          });
          Aether.host('test.throw').catch(function(e) {
            Aether.write('throw_res', e.message);
          });
          Aether.host('test.huge').catch(function(e) {
            Aether.write('huge_res', e.message);
          });
          """
            .trimIndent(),
          "global",
          true,
          listOf(),
        )
      assertThat(resp.pluginCallsList).hasSize(5)
      withAwaitedScope { scope ->
        for (call in resp.pluginCallsList) {
          dispatchNativePluginCall(
            call = call,
            engine = engine,
            viewportState = viewportState,
            scope = scope,
            stateStore = stateStore,
          )
        }
      }
      assertThat(stateStore.getState("sync_arg")).isEqualTo("ok")
      assertThat(stateStore.getState("sync_res")).isEqualTo("undefined")
      assertThat(stateStore.getState("async_res")).isEqualTo("true:7|applied_first")
      assertThat(stateStore.getState("missing_res")).isEqualTo("undefined")
      assertThat(stateStore.getState("throw_res")).isEqualTo("host boom")
      assertThat(stateStore.getState("huge_res")).contains("maximum size")
      assertThat(stateStore.getState("huge_delta")).isNull()

      // Session (foreign origin) is rejected with SecurityError even when allowUntrusted = true.
      val sessionResp =
        engine.evaluateScript(
          "Aether.host('test.public').catch(function(e) { Aether.write('sess_err', e.name); });",
          "global",
          true,
          listOf(),
        )
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = sessionResp.pluginCallsList[0],
          engine = engine,
          viewportState = sessionVp,
          scope = scope,
          stateStore = stateStore,
        )
      }
      assertThat(stateStore.getState("sess_err")).isEqualTo("SecurityError")

      // MCP App guest is rejected by NativePlugins.kt even if dispatched directly.
      val guestResp =
        engine.evaluateScript(
          "Aether.host('test.public').catch(function(e) { Aether.write('guest_err', e.name); });",
          "global",
          true,
          listOf(),
        )
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = guestResp.pluginCallsList[0],
          engine = engine,
          viewportState = guestVp,
          scope = scope,
          stateStore = guestStore,
        )
      }
      assertThat(stateStore.getState("guest_err")).isEqualTo("SecurityError")

      // `rawArgsJson` preserves JSON types (null vs "null", numbers vs strings) for Aether.host.
      var capturedRaw = ""
      registry.registerAsync("test.raw", allowUntrusted = false) { call, cb ->
        capturedRaw = call.rawArgsJson
        cb.complete(Result.success(com.google.aetherux.render.HostFunctionReply(resultJson = "true")))
      }
      val rawVp = trustedViewportState().apply { isTrusted = true }
      val rawResp =
        engine.evaluateScript(
          "Aether.host('test.raw', { n: null, i: 123, s: 'ok' });",
          "global",
          true,
          listOf(),
        )
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = rawResp.pluginCallsList[0],
          engine = engine,
          viewportState = rawVp,
          scope = scope,
          stateStore = stateStore,
        )
      }
      assertThat(capturedRaw).contains("\"n\":null")
      assertThat(capturedRaw).contains("\"i\":123")
      assertThat(capturedRaw).contains("\"s\":\"ok\"")
      val rawGuestResp =
        engine.evaluateScript(
          "Aether.host('test.raw', { s: 'x' }).catch(function(e) { Aether.write('raw_guest_err', e.name); });",
          "global",
          true,
          listOf(),
        )
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = rawGuestResp.pluginCallsList[0],
          engine = engine,
          viewportState = guestVp,
          scope = scope,
          stateStore = guestStore,
        )
      }
      assertThat(stateStore.getState("raw_guest_err")).isEqualTo("SecurityError")

      // Untrusted route: allowUntrusted=false rejects; allowUntrusted=true succeeds; aether.* rejects.
      val uResp =
        untrustedEngine.evaluateScript(
          """
          Aether.host('test.sync').catch(function(e) { Aether.write('sandbox.u_denied', e.name); });
          Aether.host('test.public').then(function(r) { Aether.write('sandbox.u_pub', String(r)); });
          Aether.host('aether.reserved').catch(function(e) { Aether.write('sandbox.u_res', e.name); });
          """
            .trimIndent(),
          "/untrusted/host",
          false,
          listOf(),
        )
      // aether.reserved was already rejected in Rust before queueing; 2 calls queued.
      assertThat(uResp.pluginCallsList).hasSize(2)
      withAwaitedScope { scope ->
        for (call in uResp.pluginCallsList) {
          dispatchNativePluginCall(
            call = call,
            engine = untrustedEngine,
            viewportState = untrustedVp,
            scope = scope,
            stateStore = untrustedStore,
          )
        }
      }
      assertThat(untrustedStore.getState("sandbox.u_denied")).isEqualTo("SecurityError")
      assertThat(untrustedStore.getState("sandbox.u_pub")).isEqualTo("pub")
      assertThat(untrustedStore.getState("sandbox.u_res")).isEqualTo("SecurityError")

      // Declarative INVOKE_HOST_FUNCTION also invokes registerAsync handlers and applies StateDelta.
      stateStore.setState("delta_key", "before")
      val declCmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION)
          .setInvokeHostFunctionParams(
            com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
              .setFunctionId("test.async")
          )
          .build()
      withAwaitedScope { scope ->
        com.google.aetherux.render.handleProtoCommand(
          cmd = com.google.aetherux.render.ClientCommand.parseFrom(declCmd.toByteArray()),
          stateStore = stateStore,
          scope = scope,
          engine = engine,
          viewportState = viewportState,
        )
      }
      assertThat(stateStore.getState("delta_key")).isEqualTo("applied_first")

      // Chained 2-step `await Aether.host` flushes and dispatches the follow-up plugin call.
      registry.registerAsync("test.step1") { _, cb ->
        cb.complete(Result.success(com.google.aetherux.render.HostFunctionReply("\"first\"")))
      }
      registry.registerAsync("test.step2") { call, cb ->
        cb.complete(
          Result.success(
            com.google.aetherux.render.HostFunctionReply("\"${call.args["a"]}->second\"")
          )
        )
      }
      val chainResp =
        engine.evaluateScript(
          """
          Aether.host('test.step1').then(function(a) {
            return Aether.host('test.step2', { a: a });
          }).then(function(b) {
            Aether.write('chain_res', String(b));
          });
          """
            .trimIndent(),
          "global",
          true,
          listOf(),
        )
      assertThat(chainResp.pluginCallsList).hasSize(1)
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = chainResp.pluginCallsList[0],
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
      }
      assertThat(stateStore.getState("chain_res")).isEqualTo("first->second")

      // Async completion arriving after StateStore is closed must not throw.
      var lateCb: com.google.aetherux.render.HostFunctionCallback? = null
      registry.registerAsync("test.late") { _, cb -> lateCb = cb }
      val closedStore = StateStore()
      closedStore.setRouteTrusted(true)
      val closedEngine = AotEngine(closedStore)
      val lateResp =
        closedEngine.evaluateScript("Aether.host('test.late');", "global", true, listOf())
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          call = lateResp.pluginCallsList[0],
          engine = closedEngine,
          viewportState = viewportState,
          scope = scope,
          stateStore = closedStore,
        )
      }
      closedEngine.close()
      closedStore.close()
      lateCb!!.complete(
        Result.success(
          com.google.aetherux.render.HostFunctionReply("\"ok\"", stringDelta("late", "v"))
        )
      )
    } finally {
      com.google.aetherux.render.McpAppGuestRegistry.unregister(guestHandle)
      registry.clear()
      sessionVp.close()
      guestVp.close()
      untrustedVp.close()
      untrustedEngine.close()
      untrustedStore.close()
      viewportState.close()
      engine.close()
      stateStore.close()
    }
  }

  @Test
  fun testFetchHardeningLoopbackPolicyMaxBytesHeadersAndAbort() {
    val application = org.robolectric.RuntimeEnvironment.getApplication()
    val originalAppFlags = application.applicationInfo.flags
    val prevFactory = urlConnectionFactory
    val prevPolicy = com.google.aetherux.render.RouteResolver.appPolicy
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val trustedVp = trustedViewportState().apply { isTrusted = true }
    val untrustedVp = trustedViewportState().apply {
      isTrusted = false
      allowedRpc = listOf("http://127.0.0.1:4311/*", "https://example.com/*")
    }
    val sessionVp = trustedViewportState().apply {
      isTrusted = true
      sessionOrigin = "https://foreign.example"
      allowLoopbackHttp = true
    }

    fun fakeConn(
      url: java.net.URL,
      status: Int = 200,
      body: ByteArray = ByteArray(0),
      headers: Map<String, List<String>> = emptyMap(),
      contentLength: Long = body.size.toLong(),
      blockLatch: java.util.concurrent.CountDownLatch? = null,
    ): java.net.HttpURLConnection =
      object : java.net.HttpURLConnection(url) {
        override fun connect() {
          blockLatch?.await(5, java.util.concurrent.TimeUnit.SECONDS)
        }
        override fun disconnect() {
          blockLatch?.countDown()
        }
        override fun usingProxy(): Boolean = false
        override fun getResponseCode(): Int {
          connect()
          return status
        }
        override fun getContentLengthLong(): Long = contentLength
        override fun getHeaderFields(): Map<String, List<String>> = headers
        override fun getHeaderField(name: String?): String? =
          headers.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value?.firstOrNull()
        override fun getInputStream(): java.io.InputStream = java.io.ByteArrayInputStream(body)
        override fun getOutputStream(): java.io.OutputStream = java.io.ByteArrayOutputStream()
      }

    try {
      application.applicationInfo.flags =
        originalAppFlags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE.inv()
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)
      assertThat(com.google.aetherux.render.RuntimeEnv.debuggable).isFalse()
      com.google.aetherux.render.RouteResolver.appPolicy = com.google.aetherux.render.AppPolicy.CLOSED

      // Loopback HTTP denied by default on release builds.
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://127.0.0.1:4311/x", "http://127.0.0.1:4311/x", "http", trustedVp, store, true, false
        )
      ).contains("SecurityError")

      // Enabled on trusted non-session non-guest route: strictly 127.0.0.1, localhost, ::1.
      trustedVp.allowLoopbackHttp = true
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://127.0.0.1:4311/x", "http://127.0.0.1:4311/x", "http", trustedVp, store, true, false
        )
      ).isNull()
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://localhost:4311/x", "http://localhost:4311/x", "http", trustedVp, store, true, false
        )
      ).isNull()
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://[::1]:4311/x", "http://[::1]:4311/x", "http", trustedVp, store, true, false
        )
      ).isNull()
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://192.168.1.1/x", "http://192.168.1.1/x", "http", trustedVp, store, true, false
        )
      ).contains("SecurityError")
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://169.254.169.254/latest", "http://169.254.169.254/latest", "http", trustedVp, store, true, false
        )
      ).contains("SecurityError")
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://localhost.evil.com/x", "http://localhost.evil.com/x", "http", trustedVp, store, true, false
        )
      ).contains("SecurityError")
      assertThat(com.google.aetherux.render.isStrictLoopbackHost("[127.0.0.1]")).isFalse()
      assertThat(com.google.aetherux.render.isStrictLoopbackHost("[::1")).isFalse()
      assertThat(com.google.aetherux.render.isStrictLoopbackHost("[::1]")).isTrue()

      // Denied on untrusted route (even if allowLoopbackHttp = true) and on foreign-origin session.
      untrustedVp.allowLoopbackHttp = true
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://127.0.0.1:4311/x", "http://127.0.0.1:4311/x", "http", untrustedVp, store, false, false
        )
      ).contains("SecurityError")
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://127.0.0.1:4311/x", "http://127.0.0.1:4311/x", "http", sessionVp, store, true, false
        )
      ).contains("SecurityError")

      // https -> http://127.0.0.1 redirect downgrade is forbidden even with allowLoopbackHttp = true.
      assertThat(
        com.google.aetherux.render.scriptFetchDenialReason(
          "http://127.0.0.1:4311/x", "http://127.0.0.1:4311/x", "https", trustedVp, store, true, false
        )
      ).contains("Redirect from https to http")

      // Headers stripped of set-cookie, maxBytes enforced (with and without Content-Length), downgrade blocked.
      val seenUrls = java.util.concurrent.CopyOnWriteArrayList<String>()
      val seenReqHeaders = java.util.concurrent.ConcurrentHashMap<String, Map<String, String>>()
      urlConnectionFactory = { url ->
        seenUrls.add(url.toString())
        when (url.path) {
          "/ok" -> fakeConn(
            url,
            200,
            "hello".toByteArray(),
            mapOf(
              "Content-Type" to listOf("text/plain"),
              "Set-Cookie" to listOf("sid=secret"),
              "Set-Cookie2" to listOf("sid2=secret"),
            ),
          )
          "/big-cl" -> fakeConn(url, 200, ByteArray(100), contentLength = 100)
          "/big-stream" -> fakeConn(url, 200, ByteArray(100), contentLength = -1)
          "/redir-down" -> fakeConn(url, 302, ByteArray(0), mapOf("Location" to listOf("http://127.0.0.1:4311/ok")))
          "/hop-http" -> fakeConn(url, 302, ByteArray(0), mapOf("Location" to listOf("https://example.com/hop-https")))
          "/hop-https" -> fakeConn(url, 302, ByteArray(0), mapOf("Location" to listOf("http://127.0.0.1:4311/hop-back")))
          "/xorig-start" -> fakeConn(url, 302, ByteArray(0), mapOf("Location" to listOf("https://other.example/xorig-end")))
          "/xorig-end" -> object : java.net.HttpURLConnection(url) {
            private val reqProps = LinkedHashMap<String, String>()
            override fun setRequestProperty(key: String?, value: String?) {
              if (key != null && value != null) reqProps[key.lowercase()] = value
            }
            override fun connect() {}
            override fun disconnect() {}
            override fun usingProxy(): Boolean = false
            override fun getResponseCode(): Int {
              seenReqHeaders[url.toString()] = HashMap(reqProps)
              return 200
            }
            override fun getInputStream(): java.io.InputStream =
              java.io.ByteArrayInputStream(requestMethod.toByteArray())
          }
          "/many-hdrs" -> fakeConn(
            url,
            200,
            "ok".toByteArray(),
            (0..128).associate { "X-H-$it" to listOf("1") },
          )
          else -> fakeConn(url, 404, ByteArray(0))
        }
      }
      val resp = engine.evaluateScript(
        """
        fetch('https://example.com/ok', { maxBytes: 16, timeoutMs: 2000, cache: 'no-cache' }).then(function(r) {
          Aether.write('f_ok', r.headers.get('content-type') + '|' + String(r.headers.get('set-cookie')) + '|' + String(r.headers.get('set-cookie2')));
        });
        fetch('https://example.com/big-cl', { maxBytes: 16 }).catch(function(e) {
          Aether.write('f_cl', e.message);
        });
        fetch('https://example.com/big-stream', { maxBytes: 16 }).catch(function(e) {
          Aether.write('f_st', e.message);
        });
        fetch('https://example.com/redir-down').then(function(r) {
          Aether.write('f_rd', String(r.status));
        });
        fetch('http://127.0.0.1:4311/hop-http').then(function(r) {
          Aether.write('f_hhh', String(r.status));
        });
        fetch('https://example.com/xorig-start', {
          method: 'POST',
          body: 'hi',
          headers: { 'Content-Type': 'application/json', 'X-Api-Key': 'k1', 'X-Goog-Api-Key': 'k2', 'Accept': 'text/plain' }
        }).then(function(r) { return r.text(); }).then(function(t) {
          Aether.write('f_xo', t);
        });
        fetch('https://example.com/many-hdrs').catch(function(e) {
          Aether.write('f_mh', e.message);
        });
        """.trimIndent(),
        "global",
        true,
        listOf(),
      )
      withAwaitedScope { scope ->
        for (c in resp.pluginCallsList) {
          dispatchNativePluginCall(c, engine, trustedVp, scope, stateStore = store)
        }
      }
      assertThat(store.getState("f_ok")).isEqualTo("text/plain|null|null")
      assertThat(store.getState("f_cl")).contains("maxBytes")
      assertThat(store.getState("f_st")).contains("maxBytes")
      assertThat(store.getState("f_rd")).isEqualTo("302")
      assertThat(store.getState("f_hhh")).isEqualTo("302")
      assertThat(seenUrls).doesNotContain("http://127.0.0.1:4311/ok")
      assertThat(seenUrls).doesNotContain("http://127.0.0.1:4311/hop-back")
      assertThat(store.getState("f_xo")).isEqualTo("GET")
      val xorigHdrs = seenReqHeaders["https://other.example/xorig-end"]!!
      assertThat(xorigHdrs).doesNotContainKey("x-api-key")
      assertThat(xorigHdrs).doesNotContainKey("x-goog-api-key")
      assertThat(xorigHdrs).doesNotContainKey("content-type")
      assertThat(xorigHdrs["accept"]).isEqualTo("text/plain")
      assertThat(store.getState("f_mh")).contains("Response headers exceed")

      // Mid-flight AbortController.abort() cancels the active HttpURLConnection and clears tracking.
      val abortLatch = java.util.concurrent.CountDownLatch(1)
      val abortStarted = java.util.concurrent.CountDownLatch(1)
      val abortDisconnected = java.util.concurrent.CountDownLatch(1)
      val closeLatch = java.util.concurrent.CountDownLatch(1)
      val closeDisconnected = java.util.concurrent.CountDownLatch(1)
      val closeStarted = java.util.concurrent.CountDownLatch(1)
      fun blockingConn(
        url: java.net.URL,
        latch: java.util.concurrent.CountDownLatch,
        disconnected: java.util.concurrent.CountDownLatch,
        started: java.util.concurrent.CountDownLatch? = null,
      ): java.net.HttpURLConnection =
        object : java.net.HttpURLConnection(url) {
          override fun connect() {
            started?.countDown()
            latch.await(5, java.util.concurrent.TimeUnit.SECONDS)
          }
          override fun disconnect() {
            disconnected.countDown()
            latch.countDown()
          }
          override fun usingProxy(): Boolean = false
          override fun getResponseCode(): Int {
            connect()
            throw java.io.IOException("cancelled")
          }
          override fun getInputStream(): java.io.InputStream = java.io.ByteArrayInputStream(ByteArray(0))
        }
      urlConnectionFactory = { url ->
        when (url.path) {
          "/hang-abort" -> blockingConn(url, abortLatch, abortDisconnected, abortStarted)
          "/hang-close" -> blockingConn(url, closeLatch, closeDisconnected, closeStarted)
          else -> fakeConn(url, 404, ByteArray(0))
        }
      }
      val abortResp = engine.evaluateScript(
        """
        const ac = new AbortController();
        fetch('https://example.com/hang-abort', { signal: ac.signal }).catch(function(e) {
          Aether.write('f_ab', e.name);
        });
        ac.abort();
        """.trimIndent(),
        "global",
        true,
        listOf(),
      )
      assertThat(abortResp.pluginCallsList).hasSize(2)
      withAwaitedScope { scope ->
        dispatchNativePluginCall(
          abortResp.pluginCallsList[0], engine, trustedVp, scope, stateStore = store
        )
        assertThat(abortStarted.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
        dispatchNativePluginCall(
          abortResp.pluginCallsList[1], engine, trustedVp, scope, stateStore = store
        )
      }
      assertThat(store.getState("f_ab")).isEqualTo("AbortError")
      assertThat(abortDisconnected.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      assertThat(com.google.aetherux.render.ActiveFetchRegistry.activeCount(store)).isEqualTo(0)

      // StateStore.close() cancels any still-in-flight script fetch for that store.
      val tempStore = StateStore().apply { setRouteTrusted(true) }
      val tempEngine = AotEngine(tempStore)
      val closeResp = tempEngine.evaluateScript(
        "fetch('https://example.com/hang-close');",
        "global",
        true,
        listOf(),
      )
      val bgJob = kotlinx.coroutines.SupervisorJob()
      val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.IO)
      try {
        for (c in closeResp.pluginCallsList) {
          dispatchNativePluginCall(c, tempEngine, trustedVp, bgScope, stateStore = tempStore)
        }
        assertThat(closeStarted.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
        assertThat(com.google.aetherux.render.ActiveFetchRegistry.activeCount(tempStore)).isEqualTo(1)
        tempStore.close()
        assertThat(closeDisconnected.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
        assertThat(com.google.aetherux.render.ActiveFetchRegistry.activeCount(tempStore)).isEqualTo(0)
      } finally {
        tempEngine.close()
        bgJob.cancel()
      }

      // External coroutine scope cancellation immediately disconnects the active HttpURLConnection.
      val extLatch = java.util.concurrent.CountDownLatch(1)
      val extStarted = java.util.concurrent.CountDownLatch(1)
      val extDisconnected = java.util.concurrent.CountDownLatch(1)
      urlConnectionFactory = { url -> blockingConn(url, extLatch, extDisconnected, extStarted) }
      val extResp = engine.evaluateScript(
        "fetch('https://example.com/hang-ext');", "global", true, listOf()
      )
      val extJob = kotlinx.coroutines.SupervisorJob()
      val extScope = kotlinx.coroutines.CoroutineScope(extJob + kotlinx.coroutines.Dispatchers.IO)
      for (c in extResp.pluginCallsList) {
        dispatchNativePluginCall(c, engine, trustedVp, extScope, stateStore = store)
      }
      assertThat(extStarted.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      extJob.cancel()
      assertThat(extDisconnected.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()

      // Wall-clock timeout watchdog interrupts a blocked read and rejects with TimeoutError.
      val toLatch = java.util.concurrent.CountDownLatch(1)
      val toDisconnected = java.util.concurrent.CountDownLatch(1)
      urlConnectionFactory = { url -> blockingConn(url, toLatch, toDisconnected) }
      val toResp = engine.evaluateScript(
        """
        fetch('https://example.com/hang-timeout', { timeoutMs: 80 }).catch(function(e) {
          Aether.write('f_to', e.name);
        });
        """.trimIndent(),
        "global",
        true,
        listOf(),
      )
      withAwaitedScope { scope ->
        for (c in toResp.pluginCallsList) {
          dispatchNativePluginCall(c, engine, trustedVp, scope, stateStore = store)
        }
      }
      assertThat(toDisconnected.await(2, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      assertThat(store.getState("f_to")).isEqualTo("TimeoutError")
    } finally {
      application.applicationInfo.flags = originalAppFlags
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)
      urlConnectionFactory = prevFactory
      com.google.aetherux.render.RouteResolver.appPolicy = prevPolicy
      trustedVp.close()
      untrustedVp.close()
      sessionVp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun testSseExplicitEndpointVerbatimNoReconnectLoopbackAndRedirectDowngrade() {
    val application = org.robolectric.RuntimeEnvironment.getApplication()
    val originalAppFlags = application.applicationInfo.flags
    val prevFactory = com.google.aetherux.render.SseClient.defaultConnectionFactory
    val prevPolicy = com.google.aetherux.render.RouteResolver.appPolicy
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = trustedViewportState().apply { isTrusted = true }
    val seenUrls = java.util.concurrent.CopyOnWriteArrayList<String>()

    fun sseConn(
      url: java.net.URL,
      status: Int = 200,
      body: String = "",
      location: String? = null,
    ): java.net.HttpURLConnection =
      object : java.net.HttpURLConnection(url) {
        override fun connect() {}
        override fun disconnect() {}
        override fun usingProxy(): Boolean = false
        override fun getResponseCode(): Int = status
        override fun getHeaderField(name: String?): String? =
          if (name.equals("Location", ignoreCase = true)) location else null
        override fun getInputStream(): java.io.InputStream =
          java.io.ByteArrayInputStream(body.toByteArray(Charsets.UTF_8))
      }

    try {
      application.applicationInfo.flags =
        originalAppFlags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE.inv()
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)
      com.google.aetherux.render.RouteResolver.appPolicy = com.google.aetherux.render.AppPolicy.CLOSED

      com.google.aetherux.render.SseClient.defaultConnectionFactory = { url ->
        seenUrls.add(url.toString())
        when (url.path) {
          "/jobs/1/events" -> sseConn(
            url,
            200,
            "event: step\ndata: {\"pct\":50}\n\n" +
              "event: done\ndata: ok\n\n" +
              "event: message\ndata: {\"dynamic_state\":{\"injected\":\"bad\"}}\n\n",
          )
          "/redir-down" -> sseConn(url, 302, "", "http://127.0.0.1:4311/jobs/1/events")
          else -> sseConn(url, 404)
        }
      }

      // 1. Plain loopback HTTP is denied by default on release builds.
      val deniedResp = engine.evaluateScript(
        """
        Aether.subscribe({
          endpoint: 'http://127.0.0.1:4311/jobs/1/events?k=1',
          reconnect: false,
          onError: function(e) { Aether.write('sse_denied', e.name); }
        });
        """.trimIndent(),
        "global",
        true,
        listOf(),
      )
      withAwaitedScope { scope ->
        dispatchNativePluginCall(deniedResp.pluginCallsList[0], engine, vp, scope, stateStore = store)
      }
      assertThat(store.getState("sse_denied")).isEqualTo("SecurityError")
      assertThat(seenUrls).isEmpty()

      // 2. With allowLoopbackHttp = true, connects verbatim, delivers custom + plain-text events,
      //    does not implicitly mutate StateStore, and fires onClose with zero reconnects.
      vp.allowLoopbackHttp = true
      val okResp = engine.evaluateScript(
        """
        globalThis.__evs = [];
        Aether.subscribe({
          endpoint: 'http://127.0.0.1:4311/jobs/1/events?k=1',
          reconnect: false,
          onEvent: function(ev) {
            globalThis.__evs.push(ev.event + ':' + ev.data);
            Aether.write('sse_evs', globalThis.__evs.join('|'));
          },
          onClose: function() { Aether.write('sse_closed', 'yes'); }
        });
        Aether.subscribe([], {
          endpoint: 'https://example.com/redir-down',
          reconnect: false,
          onError: function(e) { Aether.write('sse_rd_err', e.name); }
        });
        """.trimIndent(),
        "global",
        true,
        listOf(),
      )
      val bgJob = kotlinx.coroutines.SupervisorJob()
      val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.IO)
      try {
        for (c in okResp.pluginCallsList) {
          dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
        }
        val deadline = System.currentTimeMillis() + 3000
        while (
          System.currentTimeMillis() < deadline &&
            (store.getState("sse_closed") == null || store.getState("sse_rd_err") == null)
        ) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          Thread.sleep(15)
        }
        Thread.sleep(100)
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
      } finally {
        bgJob.cancel()
      }
      assertThat(seenUrls.count { it == "http://127.0.0.1:4311/jobs/1/events?k=1" }).isEqualTo(1)
      assertThat(seenUrls.none { it.contains("channels=") || it.contains("platform=") }).isTrue()
      assertThat(store.getState("sse_evs"))
        .isEqualTo("step:{\"pct\":50}|done:ok|message:{\"dynamic_state\":{\"injected\":\"bad\"}}")
      assertThat(store.getState("injected")).isNull()
      assertThat(store.getState("sse_closed")).isEqualTo("yes")
      assertThat(store.getState("sse_rd_err")).isEqualTo("SecurityError")
    } finally {
      com.google.aetherux.render.SseSubscriptionRegistry.closeAll(store)
      application.applicationInfo.flags = originalAppFlags
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)
      com.google.aetherux.render.SseClient.defaultConnectionFactory = prevFactory
      com.google.aetherux.render.RouteResolver.appPolicy = prevPolicy
      vp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun testRouterReplaceAndSameRouteLocationStack() {
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = trustedViewportState().apply {
      isTrusted = true
      currentRoute = "/viewer?keep=1&drop=2#init"
    }
    com.google.aetherux.render.RouterLocationRegistry.seedRoute(store, "/viewer?keep=1&drop=2#init")
    val titles = java.util.Collections.synchronizedList(ArrayList<String>())
    val navCalls = java.util.Collections.synchronizedList(ArrayList<Pair<String, Boolean>>())
    val navListener =
      object : com.google.aetherux.adapter.NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navCalls.add(url to replace)
        }

        override fun onTitleChanged(title: String) {
          titles.add(title)
        }
      }
    val canPopHistory = java.util.Collections.synchronizedList(ArrayList<Boolean>())
    val unsubCanPop =
      com.google.aetherux.render.RouterLocationRegistry.observeCanPop(store) {
        canPopHistory.add(it)
      }
    val bgJob = kotlinx.coroutines.SupervisorJob()
    val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.Default)
    try {
      // 1. Seeded from deep link, push/dedup/replace, and pop round-trip.
      val script =
        """
        const init = Aether.router.location();
        Aether.write('loc_init', init.pathname + '|' + init.search + '|' + init.hash);
        globalThis.__pops = [];
        Aether.router.onLocationChange(function(loc, info) {
          if (info.source === 'pop') {
            globalThis.__pops.push(loc.search + loc.hash + ':' + JSON.stringify(loc.state));
            Aether.write('loc_pops', globalThis.__pops.join('|'));
          }
        });
        Aether.router.pushLocation({ query: { drop: null, model: 'a.glb' }, hash: 's=1', state: { navId: 1 }, title: 'Model A' });
        Aether.router.pushLocation({ state: { navId: 1 } }); // duplicate, ignored
        Aether.router.replaceLocation({ hash: '' }); // preserves state
        Aether.router.pushLocation({ state: { navId: 2 }, title: 'Model B' });
        let pathErr = '';
        try { Aether.router.pushLocation({ pathname: '/evil' }); } catch (e) { pathErr = String(e.message); }
        let sizeErr = '';
        try { Aether.router.pushLocation({ state: { big: 'x'.repeat(270000) } }); } catch (e) { sizeErr = String(e.name); }
        Aether.write('loc_errs', pathErr.indexOf('SecurityError') >= 0 ? 'ok:' + sizeErr : 'bad');
        """.trimIndent()
      val resp = engine.evaluateScript(script, "loc-test", true, listOf())
      assertThat(store.getState("loc_init")).isEqualTo("/viewer|?keep=1&drop=2|#init")
      assertThat(store.getState("loc_errs")).isEqualTo("ok:RangeError")
      for (c in resp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(
          c,
          engine,
          vp,
          bgScope,
          stateStore = store,
          navigationListener = navListener,
        )
      }
      assertThat(com.google.aetherux.render.RouterLocationRegistry.depth(store)).isEqualTo(3)
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()

      // Pop back from depth 3 -> 2 -> 1.
      assertThat(com.google.aetherux.render.RouterLocationRegistry.pop(store)).isTrue()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.pop(store)).isTrue()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isFalse()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.pop(store)).isFalse()

      val deadline = System.currentTimeMillis() + 3000
      while (System.currentTimeMillis() < deadline && store.getState("loc_pops")?.contains("null") != true) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(15)
      }
      assertThat(store.getState("loc_pops"))
        .isEqualTo("?keep=1&model=a.glb:{\"navId\":1}|?keep=1&drop=2#init:null")
      assertThat(canPopHistory.last()).isFalse()

      // 2. router.replace emits RouterReplace with replace = true.
      val rResp = engine.evaluateScript(
        "Aether.router.replace('/next', { transition: 'fade' });",
        "loc-test",
        true,
        listOf(),
      )
      assertThat(rResp.pluginCallsList).hasSize(1)
      assertThat(rResp.pluginCallsList[0].requestCase)
        .isEqualTo(com.google.aetherux.render.ClientPluginCall.RequestCase.ROUTER_REPLACE)
      assertThat(rResp.pluginCallsList[0].routerReplace.path).isEqualTo("/next")
      com.google.aetherux.render.dispatchNativePluginCall(
        rResp.pluginCallsList[0],
        engine,
        vp,
        bgScope,
        stateStore = store,
        navigationListener = navListener,
      )
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(navCalls).contains("/next" to true)

      // 3. Untrusted push with title never stores/mutates title even after flipping back to trusted.
      vp.isTrusted = false
      val titlesBefore = titles.size
      val uResp = engine.evaluateScript(
        "Aether.router.pushLocation({ hash: '#u', title: 'Spoof' });",
        "loc-untrusted",
        false,
        listOf(),
      )
      for (c in uResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(
          c,
          engine,
          vp,
          bgScope,
          stateStore = store,
          navigationListener = navListener,
        )
      }
      vp.isTrusted = true
      val t2Resp = engine.evaluateScript(
        "Aether.router.pushLocation({ hash: '#t2', title: 'Trusted2' });",
        "loc-test",
        true,
        listOf(),
      )
      for (c in t2Resp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(
          c,
          engine,
          vp,
          bgScope,
          stateStore = store,
          navigationListener = navListener,
        )
      }
      com.google.aetherux.render.RouterLocationRegistry.pop(store)
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(titles.none { it == "Spoof" }).isTrue()
      assertThat(titles.size).isAtLeast(titlesBefore)

      // 4. Same-path clear resets stack and bumps epoch so Boa re-subscribes.
      com.google.aetherux.render.RouterLocationRegistry.clear(store)
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isFalse()
      val afterClear = engine.evaluateScript(
        "Aether.write('re_loc', Aether.router.location().hash); Aether.router.pushLocation({ hash: '#z' });",
        "loc-test",
        true,
        listOf(),
      )
      assertThat(store.getState("re_loc")).isEqualTo("#init")
      assertThat(
        afterClear.pluginCallsList.any {
          it.requestCase == com.google.aetherux.render.ClientPluginCall.RequestCase.ROUTER_LOCATION_SUBSCRIBE
        }
      ).isTrue()

      // 4b. Location subscribers are capped at 64 per store.
      val store2 = StateStore().apply { setRouteTrusted(true) }
      try {
        val reg = com.google.aetherux.render.RouterLocationRegistry
        var delivered = 0
        for (i in 0 until 200) reg.subscribe(store2, "rloc_$i") { delivered++ }
        reg.update(store2, "/details", null, "?b=2", "", "null", false, "", false, false)
        assertThat(reg.pop(store2)).isTrue()
        assertThat(delivered).isEqualTo(64)
      } finally {
        store2.close()
      }

      // 5. store.close() clears stack and notifies canPop observers false.
      for (c in afterClear.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
      }
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()
      store.close()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isFalse()
      assertThat(canPopHistory.last()).isFalse()
    } finally {
      unsubCanPop()
      bgJob.cancel()
      vp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun testHostEventsReachTheScreensScriptAndNoOneElses() {
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = com.google.aetherux.render.AetherHostState().apply { isTrusted = true }
    vp.setStateStore(store)
    val job = kotlinx.coroutines.SupervisorJob()
    val scope =
      kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Default + job)
    fun awaitLog(expected: String) {
      val deadline = System.currentTimeMillis() + 10_000
      while (store.getState("log") != expected && System.currentTimeMillis() < deadline) {
        Thread.sleep(10)
      }
      assertThat(store.getState("log")).isEqualTo(expected)
    }
    val emit = { type: String, json: String ->
      com.google.aetherux.render.HostEvents.emit(store, type, json)
    }
    try {
      // Two arrive before the script listens, as at a cold start.
      assertThat(emit("open", """{"uri":"a"}""")).isTrue()
      assertThat(emit("open", """{"uri":"b"}""")).isTrue()
      assertThat(emit("open", "not json")).isFalse()
      val resp =
        engine.evaluateScript(
          "globalThis.log = []; Aether.onHostEvent('open', function(e) {" +
            " log.push(e.uri); Aether.write('log', log.join(',')); });",
          "route",
          true,
          listOf(),
        )
      // A call that asks for another turn comes back through the dispatcher's own chain.
      for (c in resp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, scope, stateStore = store)
      }
      awaitLog("a,b")
      assertThat(emit("open", """{"uri":"c"}""")).isTrue()
      awaitLog("a,b,c")
      // More than a chain of plugin calls may be deep.
      engine.evaluateScript("log.length = 0;", "route", true, listOf())
      val many = (1..40).map { "e$it" }
      store.setRouteTrusted(false)
      for (uri in many) assertThat(emit("open", """{"uri":"$uri"}""")).isTrue()
      store.setRouteTrusted(true)
      assertThat(emit("open", """{"uri":"last"}""")).isTrue()
      awaitLog((many + "last").joinToString(","))

      // From here on the store shows another origin's app.
      vp.sessionOrigin = "https://other.example"
      assertThat(emit("open", """{"uri":"d"}""")).isFalse()
      store.close()
      assertThat(emit("open", "1")).isFalse()
    } finally {
      job.cancel()
      vp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun testInPageRouteSwitchClearsLocationStackAndReseeds() {
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = trustedViewportState().apply {
      isTrusted = true
      currentRoute = "/inbox?tab=starred"
    }
    com.google.aetherux.render.RouterLocationRegistry.seedRoute(store, "/inbox?tab=starred")
    com.google.aetherux.render.NavigationHistoryStack.clear()
    for (r in listOf("inbox", "/inbox", "settings", "/settings", "alerts", "/alerts")) {
      store.setState("_aether_known_routes.$r", "true")
    }
    store.setState("sys.initial_route", "/inbox")
    val canPopHistory = java.util.Collections.synchronizedList(ArrayList<Boolean>())
    val unsubCanPop =
      com.google.aetherux.render.RouterLocationRegistry.observeCanPop(store) {
        canPopHistory.add(it)
      }
    val bgJob = kotlinx.coroutines.SupervisorJob()
    val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.Default)
    fun runScript(script: String) {
      val resp = engine.evaluateScript(script, "inpage-test", true, listOf())
      for (c in resp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(
          c,
          engine,
          vp,
          bgScope,
          stateStore = store,
        )
      }
    }
    fun nav(screenId: String = "", delta: Int = 0) {
      val np =
        com.google.aetherux.protocol.NavigateParams.newBuilder()
          .setScreenId(screenId)
          .setHistoryDelta(delta)
      val cmd =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE)
          .setNavigateParams(np)
          .build()
      handleProtoCommand(
        cmd = cmd,
        stateStore = store,
        scope = bgScope,
        currentPath = "/inbox?tab=starred",
        viewportState = vp,
      )
    }
    try {
      // 1. Push on deep-linked host route, then initial "" -> "/inbox" preserves query & stack.
      runScript("Aether.router.pushLocation({ query: { thread: '1' } });")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.depth(store)).isEqualTo(2)
      nav(screenId = "/inbox")
      assertThat(store.getState("sys.active_route")).isEqualTo("/inbox")
      assertThat(store.getState("_aether_loc_route")).isEqualTo("/inbox?tab=starred")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()

      // 2. Same-route navigation "/inbox" -> "/inbox" is a no-op on the stack.
      nav(screenId = "/inbox")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.depth(store)).isEqualTo(2)

      // 3. In-page switch "/inbox" -> "/settings" clears stack & reseeds away from host deep link.
      val epochBefore = store.getState("_aether_loc_epoch")
      nav(screenId = "/settings")
      assertThat(store.getState("sys.active_route")).isEqualTo("/settings")
      assertThat(store.getState("_aether_loc_route")).isEqualTo("/settings")
      assertThat(store.getState("_aether_loc_epoch")).isNotEqualTo(epochBefore)
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isFalse()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.depth(store)).isEqualTo(0)
      assertThat(canPopHistory.last()).isFalse()

      // 4. Back on "/settings" returns to "/inbox" instead of popping "/inbox?thread=1", and
      //    A -> B -> A without running Boa on B still resets Boa's cached location on A.
      nav(delta = -1)
      assertThat(store.getState("sys.active_route")).isEqualTo("/inbox")
      assertThat(store.getState("_aether_loc_route")).isEqualTo("/inbox")
      runScript(
        "Aether.write('loc_a', Aether.router.location().pathname + Aether.router.location().search);"
      )
      assertThat(store.getState("loc_a")).isEqualTo("/inbox")

      // 5. Forward (historyDelta == 1) clears a newly pushed stack on A and reseeds B;
      //    an onLocationChange listener registered on A must not fire after switching to B.
      runScript(
        """
        Aether.router.onLocationChange(function(loc, info) {
          if (loc.pathname === '/settings' || info.source === 'pop') {
            Aether.write('stale_cb', loc.pathname + ':' + info.source);
          }
        });
        Aether.router.pushLocation({ query: { thread: '2' } });
        """.trimIndent()
      )
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()
      nav(delta = 1)
      assertThat(store.getState("sys.active_route")).isEqualTo("/settings")
      assertThat(store.getState("_aether_loc_route")).isEqualTo("/settings")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isFalse()

      // 6. pushLocation on B seeds from "/settings" (NOT vp.currentRoute "/inbox?tab=starred"),
      //    and popping on B fires only B's listener (not A's).
      runScript(
        """
        Aether.router.onLocationChange(function(loc, info) {
          if (info.source === 'pop') Aether.write('loc_b_pop', loc.pathname + loc.search);
        });
        Aether.router.pushLocation({ query: { section: 'privacy' } });
        const cur = Aether.router.location();
        Aether.write('loc_b', cur.pathname + cur.search);
        """.trimIndent()
      )
      assertThat(store.getState("loc_b")).isEqualTo("/settings?section=privacy")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.current(store)?.pathname)
        .isEqualTo("/settings")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.current(store)?.search)
        .isEqualTo("?section=privacy")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()
      assertThat(com.google.aetherux.render.RouterLocationRegistry.pop(store)).isTrue()
      val deadline = System.currentTimeMillis() + 3000
      while (System.currentTimeMillis() < deadline && store.getState("loc_b_pop") == null) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      assertThat(store.getState("loc_b_pop")).isEqualTo("/settings")
      assertThat(store.getState("stale_cb")).isNull()
      runScript("Aether.router.pushLocation({ query: { section: 'security' } });")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isTrue()

      // 7. Warm notification tap to an in-page route clears stack and reseeds.
      val payload =
        """{"title":"Alert","body":"Ping","aether":{"id":"n_inpage_1","route":"/alerts","params":{"id":"9"}}}"""
      val intent =
        android.content.Intent()
          .putExtra(com.google.aetherux.render.Intents.EXTRA_AETHER_PAYLOAD, payload)
      val handled =
        com.google.aetherux.render.Intents.handleIntent(
          activity = null,
          intent = intent,
          stateStore = store,
          viewportState = vp,
          scope = bgScope,
          policy =
            com.google.aetherux.render.NotificationsPolicy(
              enabled = true,
              appRoutes = listOf("/inbox", "/settings", "/alerts"),
            ),
        )
      assertThat(handled).isTrue()
      assertThat(store.getState("sys.active_route")).isEqualTo("/alerts?id=9")
      assertThat(store.getState("_aether_loc_route")).isEqualTo("/alerts?id=9")
      assertThat(com.google.aetherux.render.RouterLocationRegistry.canPop(store)).isFalse()

      // 8. setInPageActiveRoute on a closed StateStore is a safe no-op.
      val closedStore = StateStore()
      closedStore.close()
      com.google.aetherux.render.setInPageActiveRoute(closedStore, "/settings")
    } finally {
      com.google.aetherux.render.NavigationHistoryStack.clear()
      unsubCanPop()
      bgJob.cancel()
      vp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun secureStorageAndSecretHeadersEnforceTrustHostAndRedirectStripping() {
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = trustedViewportState().apply {
      isTrusted = true
      currentRoute = "/settings"
    }
    val prevBackend = com.google.aetherux.render.SecureStorageRegistry.backend
    val prevFactory = urlConnectionFactory
    val backend = com.google.aetherux.render.InMemorySecureStorageBackend()
    com.google.aetherux.render.SecureStorageRegistry.backend = backend
    val seenHeaders = java.util.Collections.synchronizedList(ArrayList<Pair<String, Map<String, String>>>())
    urlConnectionFactory = { url ->
      object : java.net.HttpURLConnection(url) {
        private val reqHeaders = LinkedHashMap<String, String>()
        override fun setRequestProperty(key: String?, value: String?) {
          if (key != null && value != null) reqHeaders[key.lowercase()] = value
        }
        override fun connect() {}
        override fun disconnect() {}
        override fun usingProxy(): Boolean = false
        override fun getResponseCode(): Int {
          seenHeaders.add(url.toString() to LinkedHashMap(reqHeaders))
          return if (url.path == "/redir-evil" || url.path == "/redir-ok") 302 else 200
        }
        override fun getHeaderField(name: String?): String? =
          if (name.equals("Location", ignoreCase = true)) {
            when (url.path) {
              "/redir-evil" -> "https://evil.example.com/steal"
              "/redir-ok" -> "https://api2.example.com/ok"
              else -> null
            }
          } else {
            null
          }
        override fun getHeaderFields(): Map<String, List<String>> = emptyMap()
        override fun getContentLengthLong(): Long = 2L
        override fun getInputStream(): java.io.InputStream = "ok".byteInputStream()
      }
    }
    val bgJob = kotlinx.coroutines.SupervisorJob()
    val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.Default)
    fun awaitKey(key: String, timeoutMs: Long = 3000L): String? {
      val deadline = System.currentTimeMillis() + timeoutMs
      while (System.currentTimeMillis() < deadline && store.getState(key) == null) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      return store.getState(key)
    }
    val secret = "sk-android-secret-777"
    try {
      // 1. set -> has(true) -> fetch injects Authorization + strips colliding script header.
      val setResp = engine.evaluateScript(
        """
        Aether.secureStorage.set('api', '$secret', { allowedHosts: ['api.example.com', 'api2.example.com'] })
          .then(() => Aether.secureStorage.has('api'))
          .then((h) => { Aether.write('has1', String(h)); });
        """.trimIndent(),
        "sec-test",
        true,
        listOf(),
      )
      for (c in setResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
      }
      assertThat(awaitKey("has1")).isEqualTo("true")

      // 2. sessionOrigin isolation: different sessionOrigin cannot see host's secret.
      vp.sessionOrigin = "https://other.dev"
      val isoResp = engine.evaluateScript(
        "Aether.secureStorage.has('api').then((h) => Aether.write('has_other', String(h)));",
        "sec-test",
        true,
        listOf(),
      )
      for (c in isoResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
      }
      assertThat(awaitKey("has_other")).isEqualTo("false")
      vp.sessionOrigin = null

      // 3. Direct fetch + redirect to disallowed host strips Authorization + redirect to allowlisted host keeps it.
      val fResp = engine.evaluateScript(
        """
        fetch('https://api.example.com/v1', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
        }).then((r) => Aether.write('f1', String(r.status)));
        fetch('https://api.example.com/redir-evil', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
        }).then((r) => Aether.write('f2', String(r.status)));
        fetch('https://api.example.com/redir-ok', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
        }).then((r) => Aether.write('f3', String(r.status)));
        fetch('https://wrong.example.com/v1', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
        }).catch((e) => Aether.write('f_bad', e.name + ':' + e.message));
        """.trimIndent(),
        "sec-test",
        true,
        listOf(),
      )
      for (c in fResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
      }
      assertThat(awaitKey("f1")).isEqualTo("200")
      assertThat(awaitKey("f2")).isEqualTo("200")
      assertThat(awaitKey("f3")).isEqualTo("200")
      val fBad = awaitKey("f_bad").orEmpty()
      assertThat(fBad).startsWith("SecurityError:")
      assertThat(fBad).doesNotContain(secret)

      val byUrl = seenHeaders.toMap()
      assertThat(byUrl["https://api.example.com/v1"]?.get("authorization")).isEqualTo("Bearer $secret")
      assertThat(byUrl["https://evil.example.com/steal"]?.get("authorization")).isNull()
      assertThat(byUrl["https://api2.example.com/ok"]?.get("authorization")).isEqualTo("Bearer $secret")

      // 4. remove -> has(false).
      val rmResp = engine.evaluateScript(
        "Aether.secureStorage.remove('api').then(() => Aether.secureStorage.has('api')).then((h) => Aether.write('has2', String(h)));",
        "sec-test",
        true,
        listOf(),
      )
      for (c in rmResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
      }
      assertThat(awaitKey("has2")).isEqualTo("false")

      // 5. Untrusted direct dispatch is rejected with SecurityError.
      vp.isTrusted = false
      val uSet = com.google.aetherux.render.ClientPluginCall(
        callbackId = "sec_u1",
        requestCase = com.google.aetherux.render.ClientPluginCall.RequestCase.SECURE_STORAGE_SET,
        _secureStorageSet = com.google.aetherux.render.ClientSecureStorageSetRequest("k", "v", listOf("api.example.com")),
      )
      com.google.aetherux.render.dispatchNativePluginCall(uSet, engine, vp, bgScope, stateStore = store)
      assertThat(backend.has(com.google.aetherux.render.SecureStorageRegistry.namespace(null, null), "k")).isFalse()

      // 6. Entry JSON decoder sanity (zero org.json) and toString() redaction.
      val decoded = com.google.aetherux.render.AndroidKeystoreSecureStorageBackend.decodeEntry(
        """{"v":"tok","h":["api.example.com"]}"""
      )
      assertThat(decoded.value).isEqualTo("tok")
      assertThat(decoded.allowedHosts).containsExactly("api.example.com")
      assertThat(com.google.aetherux.render.SecureStorageEntry(secret, listOf("api.example.com")).toString())
        .doesNotContain(secret)
      assertThat(
        com.google.aetherux.render.ClientSecureStorageSetRequest("api", secret, listOf("api.example.com")).toString()
      ).doesNotContain(secret)

      // 7. Namespace tagged discriminant: sessionOrigin="host" and "" must not collide with null ("h:").
      assertThat(com.google.aetherux.render.SecureStorageRegistry.namespace(null, null))
        .endsWith(":h:")
      assertThat(com.google.aetherux.render.SecureStorageRegistry.namespace(null, ""))
        .endsWith(":s:0:")
      assertThat(com.google.aetherux.render.SecureStorageRegistry.namespace(null, null))
        .isNotEqualTo(com.google.aetherux.render.SecureStorageRegistry.namespace(null, "host"))
      assertThat(
        com.google.aetherux.render.SecureStorageRegistry.redactSecrets(
          "tok-long",
          listOf("tok", "tok-long"),
        )
      ).isEqualTo("[REDACTED]")

      // 8. Corrupt cursor huge list counts fail cleanly without OOM.
      run {
        val hugeSet = java.nio.ByteBuffer.allocate(32).order(java.nio.ByteOrder.LITTLE_ENDIAN)
          .putInt(0) // callbackId
          .put(29.toByte()) // SecureStorageSet
          .putInt(1).put('k'.code.toByte()) // key
          .putInt(1).put('v'.code.toByte()) // value
          .putInt(Int.MAX_VALUE) // allowedHosts count
          .array()
        var threw = false
        try {
          com.google.aetherux.render.ClientProtocolDecoder.readPluginCall(
            com.google.aetherux.render.UpbBinaryCursor(hugeSet)
          )
        } catch (_: IllegalArgumentException) {
          threw = true
        }
        assertThat(threw).isTrue()

        val hugeFetch = java.nio.ByteBuffer.allocate(64).order(java.nio.ByteOrder.LITTLE_ENDIAN)
          .putInt(0) // callbackId
          .put(12.toByte()) // HttpFetch
          .putInt(0) // url
          .putInt(0) // method
          .putInt(0) // headers count
          .putInt(0) // body
          .putInt(0) // timeoutMs
          .putInt(0) // maxBytes
          .putInt(0) // requestId
          .putInt(0) // cacheMode
          .putInt(Int.MAX_VALUE) // secretHeaders count
          .array()
        threw = false
        try {
          com.google.aetherux.render.ClientProtocolDecoder.readPluginCall(
            com.google.aetherux.render.UpbBinaryCursor(hugeFetch)
          )
        } catch (_: IllegalArgumentException) {
          threw = true
        }
        assertThat(threw).isTrue()

        val negFetch = java.nio.ByteBuffer.allocate(64).order(java.nio.ByteOrder.LITTLE_ENDIAN)
          .putInt(0)
          .put(12.toByte())
          .putInt(0).putInt(0).putInt(0).putInt(0).putInt(0).putInt(0).putInt(0).putInt(0)
          .putInt(-1)
          .array()
        threw = false
        try {
          com.google.aetherux.render.ClientProtocolDecoder.readPluginCall(
            com.google.aetherux.render.UpbBinaryCursor(negFetch)
          )
        } catch (_: IllegalArgumentException) {
          threw = true
        }
        assertThat(threw).isTrue()
      }
    } finally {
      com.google.aetherux.render.SecureStorageRegistry.backend = prevBackend
      urlConnectionFactory = prevFactory
      bgJob.cancel()
      vp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun secureStorageHostHelpersMigrateAndRebind() {
    val registry = com.google.aetherux.render.SecureStorageRegistry
    val context = org.robolectric.RuntimeEnvironment.getApplication()
    val prevBackend = registry.backend
    val memory = com.google.aetherux.render.InMemorySecureStorageBackend()
    registry.backend = memory
    val ns = registry.namespace(context, null)
    try {
      assertThat(registry.migrateIfAbsent(context, "api", "old", listOf("API.example.com", "api.example.com")))
        .isTrue()
      assertThat(memory.get(ns, "api"))
        .isEqualTo(com.google.aetherux.render.SecureStorageEntry("old", listOf("api.example.com")))
      // A stored secret wins over a second migration, hosts included.
      assertThat(registry.migrateIfAbsent(context, "api", "new", listOf("evil.example.com"))).isFalse()
      assertThat(memory.get(ns, "api")!!.value).isEqualTo("old")

      assertThat(registry.rebindAllowedHosts(context, "api", listOf("[::1]", "b.example.com"))).isTrue()
      assertThat(memory.get(ns, "api"))
        .isEqualTo(com.google.aetherux.render.SecureStorageEntry("old", listOf("::1", "b.example.com")))
      assertThat(registry.rebindAllowedHosts(context, "missing", listOf("b.example.com"))).isFalse()
      assertThat(memory.has(ns, "missing")).isFalse()

      val before = memory.get(ns, "api")
      for (hosts in listOf(emptyList(), listOf("*.example.com"), listOf("b.example.com:443"), listOf("\u212a.com"))) {
        org.junit.Assert.assertThrows(IllegalArgumentException::class.java) {
          registry.rebindAllowedHosts(context, "api", hosts)
        }
        org.junit.Assert.assertThrows(IllegalArgumentException::class.java) {
          registry.migrateIfAbsent(context, "other", "v", hosts)
        }
      }
      for ((key, value) in listOf("bad key" to "v", "k" to "", "k" to "caf\u00e9", "k" to "x".repeat(16 * 1024 + 1))) {
        org.junit.Assert.assertThrows(IllegalArgumentException::class.java) {
          registry.migrateIfAbsent(context, key, value, listOf("b.example.com"))
        }
      }
      assertThat(memory.get(ns, "api")).isEqualTo(before)
      assertThat(memory.has(ns, "other")).isFalse()

      // The check and the write are one step: of many racing migrations one wins.
      val racing = object : com.google.aetherux.render.SecureStorageBackend by memory {
        override fun get(namespace: String, key: String) =
          memory.get(namespace, key).also { Thread.sleep(2) }
      }
      registry.backend = racing
      val wins = java.util.concurrent.atomic.AtomicInteger()
      (1..8)
        .map { n ->
          kotlin.concurrent.thread {
            if (registry.migrateIfAbsent(context, "race", "v$n", listOf("b.example.com"))) wins.incrementAndGet()
          }
        }
        .forEach { it.join() }
      assertThat(wins.get()).isEqualTo(1)

      // An entry that cannot be read is an error, never "already stored".
      registry.backend = object : com.google.aetherux.render.SecureStorageBackend by memory {
        override fun get(namespace: String, key: String): com.google.aetherux.render.SecureStorageEntry? =
          throw java.io.IOException("Corrupt secure storage entry")
      }
      org.junit.Assert.assertThrows(java.io.IOException::class.java) {
        registry.migrateIfAbsent(context, "api", "new", listOf("b.example.com"))
      }
      assertThat(memory.get(ns, "api")).isEqualTo(before)
    } finally {
      registry.backend = prevBackend
    }
  }

  @Test
  fun secureStorageAndSecretHeadersHardeningMatrix() {
    val store = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = trustedViewportState().apply {
      isTrusted = true
      currentRoute = "/settings"
    }
    val application = org.robolectric.RuntimeEnvironment.getApplication()
    val originalAppFlags = application.applicationInfo.flags
    val prevBackend = com.google.aetherux.render.SecureStorageRegistry.backend
    val prevFactory = urlConnectionFactory
    val backend = com.google.aetherux.render.InMemorySecureStorageBackend()
    com.google.aetherux.render.SecureStorageRegistry.backend = backend
    val secretA = "sk-android-alpha-111"
    val secretB = "sk-android-beta-222"
    val nsHost = com.google.aetherux.render.SecureStorageRegistry.namespace(null, null)
    backend.set(nsHost, "a", com.google.aetherux.render.SecureStorageEntry(secretA, listOf("a.example.com", "b.example.com", "127.0.0.1")))
    backend.set(nsHost, "only_a", com.google.aetherux.render.SecureStorageEntry(secretB, listOf("a.example.com", "127.0.0.1")))
    backend.set(nsHost, "plain", com.google.aetherux.render.SecureStorageEntry(secretA, listOf("plain.example.com")))
    val seen = java.util.Collections.synchronizedMap(LinkedHashMap<String, Map<String, String>>())
    urlConnectionFactory = { url ->
      object : java.net.HttpURLConnection(url) {
        private val reqHeaders = LinkedHashMap<String, String>()
        override fun setRequestProperty(key: String?, value: String?) {
          if (url.path == "/throw-hdr" && value != null && value.contains(secretA)) {
            throw IllegalArgumentException("Unexpected header value: $value")
          }
          if (key != null && value != null) reqHeaders[key.lowercase()] = value
        }
        override fun connect() {}
        override fun disconnect() {}
        override fun usingProxy(): Boolean = false
        override fun getResponseCode(): Int {
          seen[url.toString()] = LinkedHashMap(reqHeaders)
          return when (url.path) {
            "/to-b", "/hop-a", "/hop-evil", "/downgrade", "/lb-redir" -> 302
            else -> 200
          }
        }
        override fun getHeaderField(name: String?): String? =
          if (name.equals("Location", ignoreCase = true)) {
            when (url.path) {
              "/to-b" -> "https://b.example.com/landed"
              "/hop-a" -> "https://evil.example.com/hop-evil"
              "/hop-evil" -> "https://b.example.com/hop-c"
              "/downgrade" -> "http://a.example.com/downgraded"
              "/lb-redir" -> "http://localhost:8080/lb-after"
              else -> null
            }
          } else null
        override fun getHeaderFields(): Map<String, List<String>> = emptyMap()
        override fun getContentLengthLong(): Long = 2L
        override fun getInputStream(): java.io.InputStream = "ok".byteInputStream()
      }
    }
    val bgJob = kotlinx.coroutines.SupervisorJob()
    val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.Default)
    fun awaitKey(s: StateStore, key: String, timeoutMs: Long = 3000L): String? {
      val deadline = System.currentTimeMillis() + timeoutMs
      while (System.currentTimeMillis() < deadline && s.getState(key) == null) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      return s.getState(key)
    }
    fun evalAndDispatch(script: String, s: StateStore = store, e: AotEngine = engine, v: com.google.aetherux.render.AetherHostState = vp) {
      val r = e.evaluateScript(script, "sec-hard", true, listOf())
      for (c in r.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, e, v, bgScope, stateStore = s)
      }
    }
    val guestStore = StateStore().apply { setRouteTrusted(true) }
    val guestEngine = AotEngine(guestStore)
    val guestVp = trustedViewportState().apply { isTrusted = true }
    val guestHandle = com.google.aetherux.render.McpAppGuestHandle(
      embedId = "embed_sec",
      guestStore = guestStore,
      guestViewport = guestVp,
      guestEngine = guestEngine,
      onWakeup = {},
      onToolCall = { _, _ -> },
      onOpenLink = {},
    )
    com.google.aetherux.render.McpAppGuestRegistry.register(guestHandle)
    try {
      // 1. Colliding script header stripped; per-header allowedHosts on a -> b; multi-hop a -> evil -> b stays stripped;
      //    custom header stripped; https -> http downgrade blocked (returns 302 without following);
      //    127.0.0.1 -> localhost strips secret; header-set exception never leaks secret.
      vp.allowLoopbackHttp = true
      evalAndDispatch(
        """
        fetch('https://a.example.com/to-b', {
          headers: { 'x-my-custom-secret': 'spoof', 'X-Keep': 'yes' },
          secretHeaders: [
            { headerName: 'Authorization', secretKey: 'a', prefix: 'Bearer ' },
            { headerName: 'X-My-Custom-Secret', secretKey: 'only_a' }
          ]
        }).then(r => Aether.write('to_b', String(r.status)));
        fetch('https://a.example.com/hop-a', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'a', prefix: 'Bearer ' }]
        }).then(r => Aether.write('hop', String(r.status)));
        fetch('https://a.example.com/downgrade', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'a', prefix: 'Bearer ' }]
        }).then(r => Aether.write('down', String(r.status))).catch(e => Aether.write('down', String(e.message)));
        fetch('http://127.0.0.1:8080/lb-redir', {
          secretHeaders: [{ headerName: 'X-My-Custom-Secret', secretKey: 'a' }]
        }).then(r => Aether.write('lb', String(r.status)));
        fetch('https://a.example.com/throw-hdr', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'a', prefix: 'Bearer ' }]
        }).catch(e => Aether.write('throw_err', String(e.message)));
        """.trimIndent()
      )
      for (k in listOf("to_b", "hop", "down", "lb", "throw_err")) {
        assertThat(awaitKey(store, k)).isNotNull()
      }
      assertThat(seen["https://a.example.com/to-b"]?.get("x-my-custom-secret")).isEqualTo(secretB)
      assertThat(seen["https://a.example.com/to-b"]?.get("x-keep")).isEqualTo("yes")
      assertThat(seen["https://b.example.com/landed"]?.get("authorization")).isEqualTo("Bearer $secretA")
      assertThat(seen["https://b.example.com/landed"]?.get("x-my-custom-secret")).isNull()
      assertThat(seen["https://evil.example.com/hop-evil"]?.get("authorization")).isNull()
      assertThat(seen["https://b.example.com/hop-c"]?.get("authorization")).isNull()
      assertThat(seen["http://a.example.com/downgraded"]).isNull()
      assertThat(seen["http://127.0.0.1:8080/lb-redir"]?.get("x-my-custom-secret")).isEqualTo(secretA)
      assertThat(seen["http://localhost:8080/lb-after"]?.get("x-my-custom-secret")).isNull()
      assertThat(store.getState("throw_err")).doesNotContain(secretA)
      assertThat(store.getState("throw_err")).contains("failed to set secret header")

      // 2. Direct HTTP_FETCH with CTL prefix '\u000b' rejects without leaking secret.
      evalAndDispatch("globalThis._aether_callbacks['ctl_cb'] = (ok, r) => Aether.write('ctl_res', ok ? 'ok' : String(r.error));")
      com.google.aetherux.render.dispatchNativePluginCall(
        com.google.aetherux.render.ClientPluginCall(
          callbackId = "ctl_cb",
          requestCase = com.google.aetherux.render.ClientPluginCall.RequestCase.HTTP_FETCH,
          _httpFetch = com.google.aetherux.render.ClientHttpFetchRequest(
            url = "https://a.example.com/ok",
            method = "GET",
            secretHeadersList = listOf(
              com.google.aetherux.render.ClientSecretHeaderRef("Authorization", "a", "Bearer\u000b")
            ),
          ),
        ),
        engine, vp, bgScope, stateStore = store,
      )
      val ctlRes = awaitKey(store, "ctl_res").orEmpty()
      assertThat(ctlRes).contains("printable ASCII")
      assertThat(ctlRes).doesNotContain(secretA)

      // 3. RuntimeEnv.debuggable = true does NOT allow non-loopback http:// for secretHeaders.
      application.applicationInfo.flags =
        originalAppFlags or android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)
      assertThat(com.google.aetherux.render.RuntimeEnv.debuggable).isTrue()
      evalAndDispatch(
        """
        fetch('http://plain.example.com/v1', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 'plain' }]
        }).catch(e => Aether.write('dbg_plain', e.name + ':' + e.message));
        """.trimIndent()
      )
      val dbgPlain = awaitKey(store, "dbg_plain").orEmpty()
      assertThat(dbgPlain).startsWith("SecurityError:")
      assertThat(dbgPlain).doesNotContain(secretA)
      application.applicationInfo.flags =
        originalAppFlags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE.inv()
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)

      // 4. sessionOrigin != null + allowLoopbackHttp = true rejects http://127.0.0.1 for secretHeaders.
      vp.sessionOrigin = "https://session.example.com"
      val nsSess = com.google.aetherux.render.SecureStorageRegistry.namespace(null, vp.sessionOrigin)
      backend.set(nsSess, "s", com.google.aetherux.render.SecureStorageEntry(secretA, listOf("127.0.0.1")))
      evalAndDispatch(
        """
        fetch('http://127.0.0.1:8080/ok', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 's' }]
        }).catch(e => Aether.write('sess_lb', e.name + ':' + e.message));
        """.trimIndent()
      )
      assertThat(awaitKey(store, "sess_lb")).startsWith("SecurityError:")
      vp.sessionOrigin = null

      // 5. Untrusted direct HTTP_FETCH with secretHeaders rejects with SecurityError even when URL is allowlisted.
      vp.isTrusted = false
      vp.allowedRpc = listOf("https://a.example.com/*")
      evalAndDispatch("globalThis._aether_callbacks['uf_cb'] = (ok, r) => Aether.write('uf_res', ok ? 'ok' : String(r.error));")
      com.google.aetherux.render.dispatchNativePluginCall(
        com.google.aetherux.render.ClientPluginCall(
          callbackId = "uf_cb",
          requestCase = com.google.aetherux.render.ClientPluginCall.RequestCase.HTTP_FETCH,
          _httpFetch = com.google.aetherux.render.ClientHttpFetchRequest(
            url = "https://a.example.com/ok",
            method = "GET",
            secretHeadersList = listOf(com.google.aetherux.render.ClientSecretHeaderRef("X-Key", "a", "")),
          ),
        ),
        engine, vp, bgScope, stateStore = store,
      )
      assertThat(awaitKey(store, "uf_res")).contains("SecurityError")
      vp.isTrusted = true

      // 6. MCP App guest (even with isTrusted = true) is rejected for secureStorage & secretHeaders.
      evalAndDispatch(
        """
        Aether.secureStorage.has('a').catch(e => Aether.write('g_has', e.name));
        fetch('https://a.example.com/ok', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 'a' }]
        }).catch(e => Aether.write('g_fetch', e.name));
        """.trimIndent(),
        s = guestStore, e = guestEngine, v = guestVp,
      )
      assertThat(awaitKey(guestStore, "g_has")).isEqualTo("SecurityError")
      assertThat(awaitKey(guestStore, "g_fetch")).isEqualTo("SecurityError")
    } finally {
      com.google.aetherux.render.McpAppGuestRegistry.unregister(guestHandle)
      application.applicationInfo.flags = originalAppFlags
      com.google.aetherux.render.RuntimeEnv.configureFrom(application)
      com.google.aetherux.render.SecureStorageRegistry.backend = prevBackend
      urlConnectionFactory = prevFactory
      bgJob.cancel()
      guestVp.close()
      guestEngine.close()
      guestStore.close()
      vp.close()
      engine.close()
      store.close()
    }
  }

  @Test
  fun opaqueBlobHandlesLifecycleFetchAndSecurity() {
    val application = org.robolectric.RuntimeEnvironment.getApplication()
    val store = StateStore().apply { setRouteTrusted(true) }
    val otherStore = StateStore().apply { setRouteTrusted(true) }
    val engine = AotEngine(store)
    val vp = trustedViewportState().apply {
      isTrusted = true
      currentRoute = "/studio"
    }
    val reg = com.google.aetherux.render.AetherBlobRegistry
    val prevFactory = urlConnectionFactory
    val prevPicker = com.google.aetherux.adapter.DeviceHardware.filePickerAdapter
    val bgJob = kotlinx.coroutines.SupervisorJob()
    val bgScope = kotlinx.coroutines.CoroutineScope(bgJob + kotlinx.coroutines.Dispatchers.Default)

    val bigPayload = ByteArray(600 * 1024) { (it and 0xff).toByte() }
    val seenBodies = java.util.concurrent.ConcurrentHashMap<String, ByteArray>()
    val seenMethods = java.util.concurrent.ConcurrentHashMap<String, String>()
    val seenHeaders = java.util.concurrent.ConcurrentHashMap<String, Map<String, String>>()

    urlConnectionFactory = { url ->
      object : java.net.HttpURLConnection(url) {
        private val reqHeaders = LinkedHashMap<String, String>()
        private val outBuf = java.io.ByteArrayOutputStream()
        override fun setRequestProperty(key: String?, value: String?) {
          if (key != null && value != null) reqHeaders[key.lowercase()] = value
        }
        override fun getOutputStream(): java.io.OutputStream = outBuf
        override fun connect() {}
        override fun disconnect() {}
        override fun usingProxy(): Boolean = false
        override fun getResponseCode(): Int {
          seenBodies[url.path] = outBuf.toByteArray()
          seenMethods[url.path] = requestMethod
          seenHeaders[url.path] = LinkedHashMap(reqHeaders)
          return when (url.path) {
            "/r301put" -> 301
            "/r302" -> 302
            "/r307" -> 307
            "/r308" -> 308
            else -> 200
          }
        }
        override fun getHeaderField(name: String?): String? = when {
          name.equals("Location", ignoreCase = true) && url.path == "/r301put" ->
            "https://api.example.com/after301put"
          name.equals("Location", ignoreCase = true) && url.path == "/r302" ->
            "https://api.example.com/after302"
          name.equals("Location", ignoreCase = true) && url.path == "/r307" ->
            "https://evil.example.com/after307"
          name.equals("Location", ignoreCase = true) && url.path == "/r308" ->
            "https://evil.example.com/after308"
          name.equals("Content-Type", ignoreCase = true) && url.path == "/download" -> "image/png"
          else -> null
        }
        override fun getHeaderFields(): Map<String, List<String>> =
          if (url.path == "/download") mapOf("Content-Type" to listOf("image/png")) else emptyMap()
        override fun getContentLengthLong(): Long =
          if (url.path == "/download") bigPayload.size.toLong() else 2L
        override fun getInputStream(): java.io.InputStream =
          if (url.path == "/download") java.io.ByteArrayInputStream(bigPayload)
          else "ok".byteInputStream()
      }
    }

    fun awaitKey(s: StateStore, key: String, timeoutMs: Long = 5000L): String? {
      val deadline = System.currentTimeMillis() + timeoutMs
      while (System.currentTimeMillis() < deadline && s.getState(key) == null) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      return s.getState(key)
    }

    try {
      // 1. Register, stat, read, temp-file spill (> 512 KiB), cross-store/owner isolation, budget.
      val small = reg.register(
        store,
        "hello-android".toByteArray(),
        mimeType = "text/plain",
        name = "../note.txt",
        context = application,
      )
      assertEquals("note.txt", small.name)
      assertNull(reg.stat(otherStore, small.blobId))
      assertNull(
        reg.stat(
          store,
          small.blobId,
          com.google.aetherux.render.BlobOwner(sessionOrigin = "https://other.test"),
        ),
      )
      assertNull(
        reg.stat(
          store,
          small.blobId,
          com.google.aetherux.render.BlobOwner(isTrusted = false),
        ),
      )
      assertFalse(reg.release(otherStore, small.blobId))

      val big = reg.register(store, bigPayload, mimeType = "image/png", context = application)
      val bigFile = reg.backingFileForTesting(store, big.blobId)
      assertNotNull(bigFile)
      assertTrue(bigFile!!.exists())
      assertTrue(reg.read(store, big.blobId)!!.contentEquals(bigPayload))
      assertTrue(reg.release(store, big.blobId))
      assertFalse(bigFile.exists())

      // Budget rejection + StateStore.close() unlink.
      val capped = StateStore().apply { setRouteTrusted(true) }
      reg.setMaxStoreBytes(capped, 600 * 1024L)
      var threwBudget = false
      try {
        reg.register(capped, ByteArray(700 * 1024), context = application)
      } catch (_: com.google.aetherux.render.BlobBudgetExceededException) {
        threwBudget = true
      }
      assertTrue(threwBudget)
      reg.setMaxStoreBytes(capped, 2 * 1024 * 1024L)
      val leaked = reg.register(capped, bigPayload, context = application)
      val leakedFile = reg.backingFileForTesting(capped, leaked.blobId)!!
      assertTrue(leakedFile.exists())
      capped.close()
      assertFalse(leakedFile.exists())

      // 2. fetch responseType:'blob' > 256 KiB, raw, multipart, single-pass substitutions,
      //    302 drop, cross-origin 307 SecurityError.
      val b0 = reg.register(store, "__B1__".toByteArray(), mimeType = "text/plain", context = application)
      val b1 = reg.register(store, "NOPE".toByteArray(), mimeType = "text/plain", context = application)
      val fetchResp = engine.evaluateScript(
        """
        Promise.all([
          fetch('https://api.example.com/download', { responseType: 'blob' }).then(r => {
            Aether.write('dl_id', r.blob.blobId);
            Aether.write('dl_len', String(r.blob.byteLength));
          }),
          fetch('https://api.example.com/raw', { method: 'PUT', bodyBlobId: '${small.blobId}' }),
          fetch('https://api.example.com/mp', { method: 'POST', bodyMultipart: [
            { name: 'k', value: 'v' },
            { name: 'f', blobId: '${small.blobId}', filename: 'hi.txt' }
          ]}),
          fetch('https://api.example.com/sub', { method: 'POST', body: 'A=__B0__&B=__B1__', bodyBlobSubstitutions: {
            '__B0__': { blobId: '${b0.blobId}', encoding: 'utf8' },
            '__B1__': { blobId: '${b1.blobId}', encoding: 'base64' }
          }}),
          fetch('https://api.example.com/r302', { method: 'POST', bodyBlobId: '${small.blobId}' }),
          fetch('https://api.example.com/r307', { method: 'POST', bodyBlobId: '${small.blobId}' }).catch(e => {
            Aether.write('r307_err', String(e.message || e));
          })
        ]).then(() => Aether.write('done_fetch', '1'));
        """.trimIndent(),
        "blob-test",
        true,
        listOf(),
      )
      for (c in fetchResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, stateStore = store)
      }
      assertEquals("1", awaitKey(store, "done_fetch"))
      val dlId = store.getState("dl_id")!!
      assertEquals(bigPayload.size.toString(), store.getState("dl_len"))
      assertTrue(reg.read(store, dlId)!!.contentEquals(bigPayload))
      assertEquals("hello-android", String(seenBodies["/raw"]!!))
      assertTrue((seenHeaders["/mp"]?.get("content-type") ?: "").startsWith("multipart/form-data; boundary="))
      assertTrue(String(seenBodies["/mp"]!!).contains("hello-android"))
      assertEquals("A=__B1__&B=Tk9QRQ==", String(seenBodies["/sub"]!!))
      assertEquals("GET", seenMethods["/after302"])
      assertEquals(0, seenBodies["/after302"]!!.size)
      assertTrue((store.getState("r307_err") ?: "").contains("SecurityError"))
      assertFalse(seenBodies.containsKey("/after307"))

      // 3. showFilePicker({ returnHandles: true }).
      val tmpFile = java.io.File.createTempFile("aether_fp_", ".png", application.cacheDir)
      tmpFile.writeBytes(byteArrayOf(1, 2, 3, 4))
      com.google.aetherux.adapter.DeviceHardware.filePickerAdapter =
        object : com.google.aetherux.adapter.FilePickerAdapter {
          override fun showFilePicker(
            options: com.google.aetherux.adapter.FilePickerOptions,
            onResult: (List<com.google.aetherux.adapter.PickedFile>?) -> Unit,
          ) {
            onResult(listOf(com.google.aetherux.adapter.PickedFile(tmpFile.toURI().toString(), "pic.png")))
          }
        }
      val fpResp = engine.evaluateScript(
        "Aether.device.showFilePicker({ returnHandles: true }).then(l => Aether.write('fp_id', l[0].blobId + ':' + l[0].mimeType));",
        "blob-test",
        true,
        listOf(),
      )
      for (c in fpResp.pluginCallsList) {
        com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, context = application, stateStore = store)
      }
      assertTrue((awaitKey(store, "fp_id") ?: "").endsWith(":image/png"))
      tmpFile.delete()

      // 4. loadImageSource rejects SVG and cross-store aether-blob://.
      val svg = reg.register(store, "<svg/>".toByteArray(), mimeType = "image/svg+xml", context = application)
      kotlinx.coroutines.runBlocking {
        val svgRes = com.google.aetherux.render.loadImageSource(
          url = "aether-blob://${svg.blobId}",
          nodeId = "img1",
          androidCtx = application,
          layoutCache = null,
          stateStore = store,
          blobOwner = com.google.aetherux.render.BlobOwner(),
        )
        assertNull(svgRes.bitmap)
        val crossRes = com.google.aetherux.render.loadImageSource(
          url = "aether-blob://$dlId",
          nodeId = "img2",
          androidCtx = application,
          layoutCache = null,
          stateStore = otherStore,
          blobOwner = com.google.aetherux.render.BlobOwner(),
        )
        assertNull(crossRes.bitmap)
      }

      // 5. ClientProtocolDecoder rejects negative multipart/substitution counts.
      val bb = java.nio.ByteBuffer.allocate(256).order(java.nio.ByteOrder.LITTLE_ENDIAN)
      bb.putInt(0) // callbackId
      bb.put(12.toByte()) // HttpFetch
      bb.putInt(0) // url
      bb.putInt(0) // method
      bb.putInt(0) // headers count
      bb.putInt(0) // body
      bb.putInt(0) // timeoutMs
      bb.putInt(0) // maxBytes
      bb.putInt(0) // requestId
      bb.putInt(0) // cacheMode
      bb.putInt(0) // secretHeaders count
      bb.putInt(0) // responseType
      bb.putInt(0) // bodyBlobId
      bb.putInt(-1) // negative bodyMultipart count
      val rawCursor = bb.array().copyOf(bb.position())
      var threwNeg = false
      try {
        com.google.aetherux.render.ClientProtocolDecoder.readPluginCall(
          com.google.aetherux.render.UpbBinaryCursor(rawCursor),
        )
      } catch (_: IllegalArgumentException) {
        threwNeg = true
      }
      assertTrue(threwNeg)

      // 6. 512 blob count cap.
      val countStore = StateStore().apply { setRouteTrusted(true) }
      try {
        for (i in 0 until reg.MAX_BLOB_COUNT) {
          reg.register(countStore, byteArrayOf(1), context = application)
        }
        var threwCount = false
        try {
          reg.register(countStore, byteArrayOf(1), context = application)
        } catch (_: com.google.aetherux.render.BlobBudgetExceededException) {
          threwCount = true
        }
        assertTrue(threwCount)
      } finally {
        countStore.close()
      }

      // 7. Longest-key-first, >= 1 MiB blob & > 128 MiB expansion cap, Locale.ROOT + surrogate sanitizeName.
      assertTrue(reg.isSafeImageMime("IMAGE/PNG"))
      assertEquals("image/png", reg.sanitizeMimeType("IMAGE/PNG; charset=utf-8"))
      val emojiName = "\uD83D\uDE00".repeat(70) // 280 UTF-8 bytes -> truncated cleanly to <= 255 without split surrogate
      val cleanEmoji = reg.sanitizeName(emojiName)
      assertTrue(cleanEmoji.toByteArray(Charsets.UTF_8).size <= 255)
      assertFalse(Character.isHighSurrogate(cleanEmoji.last()))

      val bShort = reg.register(store, "S".toByteArray(), context = application)
      val bLong = reg.register(store, "L".toByteArray(), context = application)
      val threeMiB = reg.register(store, ByteArray(3 * 1024 * 1024) { 0x41 }, context = application)
      val prevSecBackend = com.google.aetherux.render.SecureStorageRegistry.backend
      val memSec = com.google.aetherux.render.InMemorySecureStorageBackend()
      com.google.aetherux.render.SecureStorageRegistry.backend = memSec
      try {
        val extraResp = engine.evaluateScript(
          """
          Aether.secureStorage.set('bk', 'sk-and-combo', { allowedHosts: ['api.example.com'] })
            .then(() => Promise.all([
              fetch('https://api.example.com/lkf', {
                method: 'POST',
                body: '__B__LONG__/__B__',
                bodyBlobSubstitutions: {
                  '__B__': { blobId: '${bShort.blobId}', encoding: 'utf8' },
                  '__B__LONG__': { blobId: '${bLong.blobId}', encoding: 'utf8' }
                }
              }),
              fetch('https://api.example.com/exp', {
                method: 'POST',
                body: '__X__'.repeat(44),
                bodyBlobSubstitutions: { '__X__': { blobId: '${threeMiB.blobId}', encoding: 'utf8' } }
              }).catch(e => Aether.write('exp_err', String(e.message || e))),
              fetch('https://api.example.com/r301put', { method: 'PUT', bodyBlobId: '${small.blobId}' }),
              fetch('https://api.example.com/r308', { method: 'PUT', bodyBlobId: '${small.blobId}' })
                .catch(e => Aether.write('r308_err', String(e.message || e))),
              fetch('https://api.example.com/combo', {
                method: 'POST',
                body: '__D__',
                bodyBlobSubstitutions: { '__D__': { blobId: '${bShort.blobId}', encoding: 'base64' } },
                secretHeaders: [{ headerName: 'Authorization', secretKey: 'bk', prefix: 'Bearer ' }],
                responseType: 'blob'
              }).then(() => Aether.write('combo_ok', '1'))
            ]))
            .then(() => Aether.write('done_extra', '1'));
          """.trimIndent(),
          "blob-test",
          true,
          listOf(),
        )
        for (c in extraResp.pluginCallsList) {
          com.google.aetherux.render.dispatchNativePluginCall(c, engine, vp, bgScope, context = application, stateStore = store)
        }
        assertEquals("1", awaitKey(store, "done_extra"))
        assertEquals("L/S", String(seenBodies["/lkf"]!!))
        assertTrue((store.getState("exp_err") ?: "").isNotEmpty())
        assertEquals("GET", seenMethods["/after301put"])
        assertEquals(0, seenBodies["/after301put"]!!.size)
        assertTrue((store.getState("r308_err") ?: "").contains("SecurityError"))
        assertFalse(seenBodies.containsKey("/after308"))
        assertEquals("1", store.getState("combo_ok"))
        assertEquals("Bearer sk-and-combo", seenHeaders["/combo"]?.get("authorization"))
      } finally {
        com.google.aetherux.render.SecureStorageRegistry.backend = prevSecBackend
        reg.release(store, threeMiB.blobId)
      }

      // 8. Positive 1x1 PNG aether-blob:// decode + untrusted/guest owner rejection.
      val pngBytes = java.util.Base64.getDecoder().decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
      )
      val hPng = reg.register(store, pngBytes, mimeType = "image/png", context = application)
      kotlinx.coroutines.runBlocking {
        val okRes = com.google.aetherux.render.loadImageSource(
          url = "aether-blob://${hPng.blobId}",
          nodeId = "img_ok",
          androidCtx = application,
          layoutCache = null,
          stateStore = store,
          blobOwner = com.google.aetherux.render.BlobOwner(),
        )
        assertNotNull(okRes.bitmap)
        assertEquals(1, okRes.bitmap!!.width)
        val untrustedOwnerRes = com.google.aetherux.render.loadImageSource(
          url = "aether-blob://${hPng.blobId}",
          nodeId = "img_u",
          androidCtx = application,
          layoutCache = null,
          stateStore = store,
          blobOwner = com.google.aetherux.render.BlobOwner(isTrusted = false),
        )
        assertNull(untrustedOwnerRes.bitmap)
      }

      // 9. share({ blobId }) + untrusted/MCP-guest plugin dispatch rejection.
      // Robolectric gives each test its own temp cacheDir within the same JVM, while
      // `FileProvider.sCache` caches the parsed root path across tests by authority.
      fun clearFileProviderCache() {
        runCatching {
          val f = androidx.core.content.FileProvider::class.java.getDeclaredField("sCache")
          f.isAccessible = true
          val map = f.get(null) as? MutableMap<*, *>
          synchronized(map ?: return) { map.remove("${application.packageName}.aether_share_provider") }
        }
      }
      clearFileProviderCache()
      val activity = composeTestRule.activity
      org.robolectric.Shadows.shadowOf(activity).clearNextStartedActivities()
      val shareCall = com.google.aetherux.render.ClientPluginCall(
        callbackId = "",
        requestCase = com.google.aetherux.render.ClientPluginCall.RequestCase.SHARE,
        _share = com.google.aetherux.render.ClientShareParams(blobId = small.blobId),
      )
      try {
        com.google.aetherux.render.dispatchNativePluginCall(shareCall, engine, vp, bgScope, context = activity, stateStore = store)
        val shareDeadline = System.currentTimeMillis() + 3000L
        var started: android.content.Intent? = null
        while (System.currentTimeMillis() < shareDeadline && started == null) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          Thread.sleep(10)
          started = org.robolectric.Shadows.shadowOf(activity).nextStartedActivity
        }
        assertNotNull(started)
        assertEquals(android.content.Intent.ACTION_CHOOSER, started!!.action)
        val inner = started.getParcelableExtra(
          android.content.Intent.EXTRA_INTENT,
          android.content.Intent::class.java,
        )
        assertNotNull(inner)
        val streamUri = inner!!.getParcelableExtra(
          android.content.Intent.EXTRA_STREAM,
          android.net.Uri::class.java,
        )
        assertNotNull(streamUri)
        assertTrue(streamUri!!.authority!!.endsWith(".aether_share_provider"))
      } finally {
        clearFileProviderCache()
      }

      val untrustedVp = trustedViewportState().apply { isTrusted = false }
      val relCall = com.google.aetherux.render.ClientPluginCall(
        callbackId = "",
        requestCase = com.google.aetherux.render.ClientPluginCall.RequestCase.BLOB_RELEASE,
        _blobRelease = com.google.aetherux.render.ClientBlobReleaseRequest(blobId = small.blobId),
      )
      com.google.aetherux.render.dispatchNativePluginCall(relCall, engine, untrustedVp, bgScope, stateStore = store)
      assertNotNull(reg.stat(store, small.blobId))
      untrustedVp.close()

      val guestStore = StateStore().apply { setRouteTrusted(true) }
      val guestEngine = AotEngine(guestStore)
      val guestVp = trustedViewportState().apply { isTrusted = true }
      val guestHandle = com.google.aetherux.render.McpAppGuestHandle(
        embedId = "embed_blob",
        guestStore = guestStore,
        guestViewport = guestVp,
        guestEngine = guestEngine,
        onWakeup = {},
        onToolCall = { _, _ -> },
        onOpenLink = {},
      )
      com.google.aetherux.render.McpAppGuestRegistry.register(guestHandle)
      try {
        val gBlob = reg.register(guestStore, byteArrayOf(7), context = application)
        val gRel = com.google.aetherux.render.ClientPluginCall(
          callbackId = "",
          requestCase = com.google.aetherux.render.ClientPluginCall.RequestCase.BLOB_RELEASE,
          _blobRelease = com.google.aetherux.render.ClientBlobReleaseRequest(blobId = gBlob.blobId),
        )
        com.google.aetherux.render.dispatchNativePluginCall(gRel, guestEngine, guestVp, bgScope, stateStore = guestStore)
        assertNotNull(reg.stat(guestStore, gBlob.blobId))
      } finally {
        com.google.aetherux.render.McpAppGuestRegistry.unregister(guestHandle)
        guestVp.close()
        guestEngine.close()
        guestStore.close()
      }
    } finally {
      com.google.aetherux.adapter.DeviceHardware.filePickerAdapter = prevPicker
      urlConnectionFactory = prevFactory
      bgJob.cancel()
      vp.close()
      engine.close()
      otherStore.close()
      store.close()
    }
  }
}
