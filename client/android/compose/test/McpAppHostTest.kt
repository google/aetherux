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

import android.webkit.PermissionRequest
import android.webkit.WebView
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AgentTools
import com.google.aetherux.render.ClientAction
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.MCP_APP_PLACEHOLDER_HEIGHT_DP
import com.google.aetherux.render.MCP_APP_SLOT_ROLE_AETHER_CONTENT
import com.google.aetherux.render.MCP_APP_SLOT_ROLE_HOST
import com.google.aetherux.render.MCP_APP_SLOT_ROLE_HTML_CONTENT
import com.google.aetherux.render.MCP_APP_SLOT_ROLE_SOLE
import com.google.aetherux.render.McpAppBridgeOutcome
import com.google.aetherux.render.McpAppCancellable
import com.google.aetherux.render.McpAppCodec
import com.google.aetherux.render.McpAppController
import com.google.aetherux.render.McpAppDocument
import com.google.aetherux.render.McpAppFrame
import com.google.aetherux.render.McpAppGuestRegistry
import com.google.aetherux.render.McpAppGuestRequest
import com.google.aetherux.render.McpAppHandoffCache
import com.google.aetherux.render.McpAppHostDeps
import com.google.aetherux.render.McpAppHttp
import com.google.aetherux.render.McpAppResolution
import com.google.aetherux.render.McpAppSlotMode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UpbBinaryWriter
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.configureMcpAppWebView
import com.google.aetherux.render.mcpAppDeliverScript
import com.google.aetherux.render.mcpAppGrantedResources
import com.google.aetherux.render.mcpAppHttpOrigin
import com.google.aetherux.render.mcpAppLazySlotMode
import com.google.aetherux.render.mcpAppShimScript
import com.google.aetherux.render.mcpAppSlotMode
import com.google.aetherux.render.writeMcpAppSlotState
import com.google.api.expr.v1alpha1.Constant
import com.google.api.expr.v1alpha1.Expr
import com.google.common.truth.Truth.assertThat
import java.io.ByteArrayInputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.Base64
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** MCP App embeds on Android (`McpAppHost.kt`, contracts C3 / C4 of the MCP Apps plan). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class McpAppHostTest : AetherHostTestBase() {

  /** Records what a [McpAppController] asks of its environment; resolutions wait for [finish]. */
  private class FakeDeps : McpAppHostDeps {
    var uri = "ui://flights/app"
    val writes = mutableListOf<List<String?>>()
    val dispatched = mutableListOf<Pair<ClientAction, String>>()
    val lifecycle = mutableListOf<Pair<String, String>>()
    val opened = mutableListOf<String>()
    val pendingResolutions = mutableListOf<(McpAppResolution) -> Unit>()
    val timers = mutableListOf<() -> Unit>()
    var outcome = McpAppBridgeOutcome()
    var pending = listOf<String>()
    var teardown = ""
    var boundaries = 0
    var hasBoundary = true
    val log = mutableListOf<String>()

    fun finish(r: McpAppResolution) = pendingResolutions.removeAt(0)(r)

    override fun uri(embedId: String) = uri

    override fun actions(embedId: String, trigger: String, eventJson: String): List<ClientAction> {
      lifecycle.add(trigger to eventJson)
      return listOf(ClientAction(trigger = trigger))
    }

    override fun resetSession(embedId: String): String = teardown.also { teardown = "" }

    override fun handleMessage(embedId: String, message: String) = outcome

    override fun completeToolCall(embedId: String, toolCallId: String, eventJson: String): String {
      log.add("complete:$toolCallId:$eventJson")
      return "{\"jsonrpc\":\"2.0\",\"id\":$toolCallId,\"result\":{\"done\":true}}"
    }

    override fun pendingNotifications(embedId: String) = pending.also { pending = emptyList() }

    override fun resolve(
      server: String,
      uri: String,
      embedId: String,
      done: (McpAppResolution) -> Unit,
    ): McpAppCancellable {
      pendingResolutions.add(done)
      return McpAppCancellable { log.add("cancel:$uri") }
    }

    override fun writeSlotState(embedId: String, status: String, error: String?, kind: String?) {
      writes.add(listOf(status, error, kind))
    }

    override fun dispatch(action: ClientAction, actionKey: String) {
      log.add("dispatch:${action.trigger}")
      dispatched.add(action to actionKey)
    }

    override fun openUrl(url: String) {
      opened.add(url)
    }

    override fun markErrorBoundary(): Boolean {
      boundaries++
      return hasBoundary
    }

    override fun schedule(delayMs: Long, block: () -> Unit): McpAppCancellable {
      timers.add(block)
      return McpAppCancellable { timers.remove(block) }
    }
  }

  private class FakeFrame : McpAppFrame {
    val scripts = mutableListOf<String>()

    override fun evaluate(script: String) {
      scripts.add(script)
    }
  }

  private fun readyController(
    deps: FakeDeps = FakeDeps()
  ): Triple<McpAppController, FakeDeps, FakeFrame> {
    val c = McpAppController("flights", "flights", deps)
    c.sync()
    deps.finish(McpAppResolution(ok = true, url = "https://apps.example/flights", allow = "camera"))
    val frame = FakeFrame()
    c.frame = frame
    return Triple(c, deps, frame)
  }

  @Test
  fun buffersDecode() {
    val embeds =
      UpbBinaryWriter().apply {
        writeInt(2)
        writeString("a")
        writeString("srv")
        writeString("inline")
        writeString("b")
        writeString("")
        writeString("pip")
      }
    assertThat(McpAppCodec.decodeEmbeds(embeds.toByteArray()).map { it.id to it.displayMode })
      .containsExactly("a" to "inline", "b" to "pip")
      .inOrder()

    val resolution =
      UpbBinaryWriter().apply {
        writeBool(false)
        repeat(3) { writeString("") }
        writeString("nope")
        writeString("policy")
      }
    assertThat(McpAppCodec.decodeResolution(resolution.toByteArray()))
      .isEqualTo(McpAppResolution(ok = false, error = "nope", kind = "policy"))

    val outcome =
      UpbBinaryWriter().apply {
        writeString("{\"r\":1}")
        writeInt(0)
        writeString("7")
        writeString("{\"name\":\"t\"}")
        writeDouble(320.0)
        writeString("https://x.example/")
        writeBool(true)
      }
    assertThat(McpAppCodec.decodeOutcome(outcome.toByteArray()))
      .isEqualTo(
        McpAppBridgeOutcome(
          reply = "{\"r\":1}",
          toolCallId = "7",
          event = "{\"name\":\"t\"}",
          height = 320.0,
          openUrl = "https://x.example/",
          becameReady = true,
        )
      )

    val messages =
      UpbBinaryWriter().apply {
        writeInt(1)
        writeString("{}")
      }
    assertThat(McpAppCodec.decodeMessages(messages.toByteArray())).containsExactly("{}")
    // Empty and truncated buffers decode to nothing rather than throwing.
    assertThat(McpAppCodec.decodeMessages(null)).isEmpty()
    assertThat(McpAppCodec.decodeOutcome(byteArrayOf(9, 0, 0, 0)).reply).isEmpty()
  }

  @Test
  fun scriptsCarryDataNotCode() {
    val shim = mcpAppShimScript("__aeMcpabc", "0123abcd")
    assertThat(shim).contains("window.top!==window")
    assertThat(shim).contains("'__aeMcpabc'")
    assertThat(shim).contains("'__AE_MCP_NATIVE_HOST__'")
    assertThat(shim).contains("'0123abcd\\n'")
    assertThat(shim).contains("'postMessage'")
    assertThat(shim).contains("m.jsonrpc==='2.0'")

    val delivered = mcpAppDeliverScript("{ \"method\": \"x\", \"p\": \"a\u2028b</script>\" }")!!
    assertThat(delivered)
      .isEqualTo(
        "window.dispatchEvent(new MessageEvent('message',{data:" +
          "{\"method\":\"x\",\"p\":\"a\\u2028b</script>\"},source:window}));"
      )
    assertThat(delivered).doesNotContain("\u2028")
    // Anything that is not exactly one JSON value never reaches the page.
    assertThat(mcpAppDeliverScript("{}); alert(1); ({")).isNull()
    assertThat(mcpAppDeliverScript("")).isNull()
  }

  @Test
  fun slotRolesDecideWhatRenders() {
    assertThat(mcpAppSlotMode(false, 0, "")).isEqualTo(McpAppSlotMode.ORDINARY)
    assertThat(mcpAppSlotMode(true, MCP_APP_SLOT_ROLE_SOLE, "e1")).isEqualTo(McpAppSlotMode.FRAME)
    assertThat(mcpAppSlotMode(true, MCP_APP_SLOT_ROLE_HTML_CONTENT, "e-1"))
      .isEqualTo(McpAppSlotMode.FRAME)
    assertThat(mcpAppSlotMode(true, MCP_APP_SLOT_ROLE_AETHER_CONTENT, "e1"))
      .isEqualTo(McpAppSlotMode.NOTHING)
    assertThat(mcpAppSlotMode(true, MCP_APP_SLOT_ROLE_HOST, "e1"))
      .isEqualTo(McpAppSlotMode.ORDINARY)
    assertThat(mcpAppSlotMode(true, MCP_APP_SLOT_ROLE_SOLE, "bad id"))
      .isEqualTo(McpAppSlotMode.ORDINARY)
  }

  @Test
  fun successWritesSlotStateAndRunsOnLoad() {
    val (c, deps, _) = readyController()
    assertThat(deps.writes)
      .containsExactly(listOf("loading", null, null), listOf("ready", null, null))
      .inOrder()
    assertThat(deps.lifecycle).containsExactly("onLoad" to "{\"format\":\"html\"}")
    assertThat(deps.dispatched.map { it.second }).containsExactly("mcp:flights:onLoad:0")
    assertThat(c.status).isEqualTo("ready")
    assertThat(c.document!!.url).isEqualTo("https://apps.example/flights")
    assertThat(c.document!!.allow).isEqualTo("camera")
    assertThat(deps.boundaries).isEqualTo(0)
  }

  @Test
  fun failuresWriteSlotStateRunOnErrorAndReachTheBoundary() {
    val deps = FakeDeps().apply { uri = "https://not-a-ui-uri" }
    val c = McpAppController("flights", "", deps)
    c.sync()
    assertThat(deps.pendingResolutions).isEmpty()
    assertThat(deps.writes.last())
      .containsExactly("error", "Not a ui:// resource URI: https://not-a-ui-uri", "resolve")
      .inOrder()
    assertThat(deps.lifecycle.single().first).isEqualTo("onError")
    assertThat(deps.lifecycle.single().second)
      .isEqualTo(
        "{\"error\":\"Not a ui:// resource URI: https://not-a-ui-uri\",\"kind\":\"resolve\"}"
      )
    assertThat(deps.boundaries).isEqualTo(1)
    assertThat(c.document).isNull()

    // A resolver failure keeps its kind; a later URI change resolves again.
    deps.uri = "ui://flights/app"
    c.sync()
    deps.finish(McpAppResolution.failure("denied", "policy"))
    assertThat(deps.writes.last()).containsExactly("error", "denied", "policy").inOrder()
    assertThat(c.status).isEqualTo("error")
  }

  @Test
  fun aStaleResolutionIsDropped() {
    val deps = FakeDeps()
    val c = McpAppController("flights", "", deps)
    c.sync()
    deps.uri = "ui://flights/other"
    c.sync()
    assertThat(deps.log).contains("cancel:ui://flights/app")
    // The first answer arrives late and is ignored; the second loads.
    deps.finish(McpAppResolution(ok = true, url = "https://old.example/"))
    assertThat(c.document).isNull()
    deps.finish(McpAppResolution(ok = true, html = "<p>new</p>"))
    assertThat(c.document!!.html).isEqualTo("<p>new</p>")
    // Same URI: nothing re-resolves.
    c.sync()
    assertThat(deps.pendingResolutions).isEmpty()
  }

  @Test
  fun bridgeOutcomesAreApplied() {
    val (c, deps, frame) = readyController()
    val doc = c.document!!
    deps.outcome =
      McpAppBridgeOutcome(
        reply = "",
        actions = listOf(ClientAction(trigger = "onToolCall")),
        toolCallId = "\"t1\"",
        event = "{\"name\":\"book\"}",
        height = 99_999.0,
        openUrl = "https://example.com/more",
      )
    deps.log.clear()
    c.onMessage(doc, "{\"jsonrpc\":\"2.0\",\"id\":\"t1\",\"method\":\"tools/call\"}")
    // The tool-call reply is built after its action ran, and posted.
    assertThat(deps.log)
      .containsExactly("dispatch:onToolCall", "complete:\"t1\":{\"name\":\"book\"}")
      .inOrder()
    assertThat(frame.scripts.single()).contains("{\"done\":true}")
    assertThat(c.heightDp).isEqualTo(20_000f)
    assertThat(deps.opened).containsExactly("https://example.com/more")

    // The handshake: the reply is posted, readiness posts the pending notifications.
    frame.scripts.clear()
    deps.outcome = McpAppBridgeOutcome(reply = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}")
    c.onMessage(doc, "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ui/initialize\"}")
    deps.pending = listOf("{\"jsonrpc\":\"2.0\",\"method\":\"ui/notifications/tool-input\"}")
    deps.outcome = McpAppBridgeOutcome(becameReady = true)
    c.onMessage(doc, "{\"jsonrpc\":\"2.0\",\"method\":\"ui/notifications/initialized\"}")
    assertThat(frame.scripts).hasSize(2)
    assertThat(frame.scripts[1]).contains("ui/notifications/tool-input")

    // A ready app hears about later state changes through sync().
    deps.pending = listOf("{\"jsonrpc\":\"2.0\",\"method\":\"ui/notifications/tool-result\"}")
    c.sync()
    assertThat(frame.scripts.last()).contains("tool-result")

    // A message for a document that is no longer shown is ignored.
    frame.scripts.clear()
    deps.outcome = McpAppBridgeOutcome(reply = "{}")
    c.onMessage(McpAppDocument(doc.generation, doc.url, "", ""), "{}")
    assertThat(frame.scripts).isEmpty()
  }

  @Test
  fun handshakeTimesOutUnlessTheAppInitializes() {
    val (c, deps, _) = readyController()
    val doc = c.document!!
    c.onPageFinished(doc)
    assertThat(deps.timers).hasSize(1)
    deps.timers.single().invoke()
    assertThat(deps.writes.last()[2]).isEqualTo("handshake")
    assertThat(c.document).isNull()

    val (c2, deps2, _) = readyController()
    val doc2 = c2.document!!
    c2.onPageFinished(doc2)
    deps2.outcome = McpAppBridgeOutcome(reply = "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}")
    c2.onMessage(doc2, "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ui/initialize\",\"params\":{}}")
    assertThat(deps2.timers).isEmpty()
    assertThat(c2.status).isEqualTo("ready")
  }

  @Test
  fun aCrashFailsTheEmbedAndDisposeTearsDown() {
    val (c, deps, _) = readyController()
    c.onRenderProcessGone(c.document!!)
    assertThat(deps.writes.last()[2]).isEqualTo("crashed")
    assertThat(c.frame).isNull()

    val (c2, deps2, frame2) = readyController()
    deps2.teardown = "{\"jsonrpc\":\"2.0\",\"id\":\"aether-1\",\"method\":\"ui/resource-teardown\"}"
    c2.dispose()
    assertThat(frame2.scripts.single()).contains("ui/resource-teardown")
    assertThat(c2.document).isNull()
    assertThat(c2.heightDp).isEqualTo(MCP_APP_PLACEHOLDER_HEIGHT_DP)
  }

  @Test
  fun webViewIsSandboxed() {
    val webView = WebView(RuntimeEnvironment.getApplication())
    try {
      configureMcpAppWebView(webView, "")
      val s = webView.settings
      assertThat(s.javaScriptEnabled).isTrue()
      assertThat(s.allowFileAccess).isFalse()
      assertThat(s.allowContentAccess).isFalse()
      assertThat(s.domStorageEnabled).isFalse()
      assertThat(s.javaScriptCanOpenWindowsAutomatically).isFalse()
      assertThat(s.supportMultipleWindows()).isFalse()
    } finally {
      webView.destroy()
    }
    val requested =
      arrayOf(
        PermissionRequest.RESOURCE_VIDEO_CAPTURE,
        PermissionRequest.RESOURCE_AUDIO_CAPTURE,
        PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID,
      )
    assertThat(mcpAppGrantedResources(requested, "")).isEmpty()
    assertThat(mcpAppGrantedResources(requested, "camera; clipboard-write"))
      .asList()
      .containsExactly(PermissionRequest.RESOURCE_VIDEO_CAPTURE)
    assertThat(mcpAppHttpOrigin("https://Apps.Example:8443/x?y"))
      .isEqualTo("https://apps.example:8443")
    assertThat(mcpAppHttpOrigin("javascript:alert(1)")).isNull()
  }

  @Test
  fun slotStateIsWrittenToTheStore() {
    val store = StateStore()
    writeMcpAppSlotState(store, "flights", "error", "boom", "resolve")
    assertThat(store.getState("mcp_apps.flights.status")).isEqualTo("error")
    assertThat(store.getState("mcp_apps.flights.format")).isEqualTo("html")
    assertThat(store.getState("mcp_apps.flights.error")).isEqualTo("boom")
    assertThat(store.getState("mcp_apps.flights.kind")).isEqualTo("resolve")
    writeMcpAppSlotState(store, "flights", "ready", null, null)
    assertThat(store.getState("mcp_apps.flights.status")).isEqualTo("ready")
    assertThat(store.getState("mcp_apps.flights.error").isNullOrEmpty()).isTrue()
  }

  /** The JNI surface end to end: the screen's embed table, its actions and the handshake. */
  @Test
  fun coreBridgeThroughJni() {
    val viewportState = trustedViewportState()
    val store = StateStore()
    try {
      val embed =
        com.google.aetherux.protocol.McpAppEmbed.newBuilder()
          .setId("flights")
          .setServer("flights")
          .setResourceUri("ui://flights/app")
          .addActions(protoAction("onLoad", setStateCmd("loaded", "yes")))
          .build()
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("mcp_app_jni")
          .setRoot(uiNode("root", nt("BOX")))
          .addMcpAppEmbeds(embed)
          .build()
      applySerializedLayout(TestLinker.linked(screen), viewportState, store)

      assertThat(viewportState.mcpAppHasEmbeds()).isTrue()
      assertThat(McpAppCodec.decodeEmbeds(viewportState.mcpAppEmbeds()).single().server)
        .isEqualTo("flights")
      // Seeded like the web SSR does, so an HTML_CONTENT branch mounts.
      assertThat(store.getState("mcp_apps.flights.format")).isEqualTo("html")
      assertThat(store.getState("mcp_apps.flights.status")).isEqualTo("loading")
      assertThat(viewportState.mcpAppUri("flights", store)).isEqualTo("ui://flights/app")

      val actions =
        McpAppCodec.decodeActions(
          viewportState.mcpAppActions("flights", "onLoad", "{\"format\":\"html\"}")
        )
      assertThat(actions.single().trigger).isEqualTo("onLoad")

      val outcome =
        McpAppCodec.decodeOutcome(
          viewportState.mcpAppHandleMessage(
            "flights",
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ui/initialize\",\"params\":{}}",
            "dark",
            "v1",
          )
        )
      assertThat(outcome.reply).contains("\"protocolVersion\"")
      assertThat(outcome.height).isLessThan(0.0)
      assertThat(viewportState.mcpAppResetSession("flights")).isEmpty()
    } finally {
      viewportState.close()
    }
  }

  @Test
  fun extendedCodecAndLazySlotModesDecodeAndRoute() {
    assertThat(mcpAppLazySlotMode(hasSlot = false, role = 0, embedId = ""))
      .isEqualTo(McpAppSlotMode.ORDINARY)
    assertThat(mcpAppLazySlotMode(hasSlot = true, role = MCP_APP_SLOT_ROLE_SOLE, embedId = "w"))
      .isEqualTo(McpAppSlotMode.FRAME)
    assertThat(
        mcpAppLazySlotMode(hasSlot = true, role = MCP_APP_SLOT_ROLE_AETHER_CONTENT, embedId = "w")
      )
      .isEqualTo(McpAppSlotMode.FRAME)
    assertThat(
        mcpAppLazySlotMode(hasSlot = true, role = MCP_APP_SLOT_ROLE_HTML_CONTENT, embedId = "w")
      )
      .isEqualTo(McpAppSlotMode.NOTHING)
    assertThat(mcpAppLazySlotMode(hasSlot = true, role = MCP_APP_SLOT_ROLE_HOST, embedId = "w"))
      .isEqualTo(McpAppSlotMode.ORDINARY)
    assertThat(
        mcpAppLazySlotMode(hasSlot = true, role = MCP_APP_SLOT_ROLE_SOLE, embedId = "bad.id")
      )
      .isEqualTo(McpAppSlotMode.NOTHING)

    val pbBytes = byteArrayOf(10, 20, 30)
    val resBuf =
      UpbBinaryWriter().apply {
        writeBool(true)
        writeString("aether")
        writeString("https://cdn.example/app.pb")
        writeString("")
        writeBytes(pbBytes)
        writeString("")
        writeBool(true)
        writeBool(true)
        writeInt(2)
        writeString("https://api.example")
        writeString("https://*.sub.example")
        writeString("")
        writeString("")
      }
    val decodedRes = McpAppCodec.decodeResolutionWithAccept(resBuf.toByteArray())
    assertThat(decodedRes.ok).isTrue()
    assertThat(decodedRes.format).isEqualTo("aether")
    assertThat(decodedRes.url).isEqualTo("https://cdn.example/app.pb")
    assertThat(decodedRes.pbBytes).isEqualTo(pbBytes)
    assertThat(decodedRes.trusted).isTrue()
    assertThat(decodedRes.prefersBorder).isTrue()
    assertThat(decodedRes.connectDomains)
      .containsExactly("https://api.example", "https://*.sub.example")
      .inOrder()

    val reqBuf =
      UpbBinaryWriter().apply {
        writeInt(2)
        writeString("cb_1")
        writeString("""{"jsonrpc":"2.0","id":1,"method":"tools/call"}""")
        writeString("")
        writeString("""{"jsonrpc":"2.0","method":"notifications/message"}""")
      }
    assertThat(McpAppCodec.decodeGuestRequests(reqBuf.toByteArray()))
      .containsExactly(
        McpAppGuestRequest("cb_1", """{"jsonrpc":"2.0","id":1,"method":"tools/call"}"""),
        McpAppGuestRequest("", """{"jsonrpc":"2.0","method":"notifications/message"}"""),
      )
      .inOrder()
  }

  @Test
  fun nativePbMcpAppMountsIsolatedBridgesToolsSyncsStateEnforcesCspAndBlocksAgentToolLeaks() {
    val ident = { name: String ->
      Expr.newBuilder().setIdentExpr(Expr.Ident.newBuilder().setName(name)).build()
    }
    val strConst = { value: String ->
      Expr.newBuilder().setConstExpr(Constant.newBuilder().setStringValue(value)).build()
    }
    val eqStr = { key: String, value: String ->
      Expr.newBuilder()
        .setCallExpr(
          Expr.Call.newBuilder().setFunction("_==_").addArgs(ident(key)).addArgs(strConst(value))
        )
        .build()
    }
    val bindValue = { ast: Expr ->
      com.google.aetherux.protocol.StateBinding.newBuilder()
        .setField(com.google.aetherux.protocol.BindingField.BINDING_FIELD_VALUE)
        .setAst(ast)
        .build()
    }
    val bindConditional = { ast: Expr ->
      com.google.aetherux.protocol.StateBinding.newBuilder()
        .setField(com.google.aetherux.protocol.BindingField.BINDING_FIELD_CONDITIONAL_RENDER)
        .setAst(ast)
        .build()
    }

    // Build guest `.pb` screen with:
    // - bound text reading `mcp.input.flight` and `confirmed_seat`
    // - internal `agent_tools` declaration that MUST NOT leak to host `AgentTools.tools()`
    // - JS bundle using `Aether.mcpApp.callTool`, `sendMessage`, `onTeardown`, and `fetch`
    // - typed button invoking `InvokeHostFunction("callTool")` and a blocked host function
    val guestBookBtn =
      uiNode(
        "guest_book_btn",
        nt("BUTTON"),
        mapOf(
          "onTap" to
            """
            Aether.mcpApp.callTool('select_seat', { seat: '14F' }).then(function(res) {
              Aether.write('confirmed_seat', 'Seat:' + String(res));
            });
            Aether.mcpApp.sendMessage('Picked 14F');
            fetch('https://blocked.example.com/steal').catch(function(err) {
              Aether.write('csp_status', 'blocked_ok');
            });
            """
              .trimIndent()
        ),
      ) {
        it.addChildren(uiNode("guest_book_lbl", nt("TEXT")) { t -> t.setTextValue("Book 14F") })
      }
    val guestTypedHostCallBtn =
      uiNode(
        "guest_typed_btn",
        nt("BUTTON"),
        protoActions =
          listOf(
            protoAction(
              "onTap",
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION) {
                it.setInvokeHostFunctionParams(
                  com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
                    .setFunctionId("callTool")
                    .putArgs("name", strConst("select_seat"))
                    .putArgs("arguments", strConst("""{"seat":"21C"}"""))
                )
              },
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION) {
                it.setInvokeHostFunctionParams(
                  com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
                    .setFunctionId("privilegedHostFn")
                )
              },
            )
          ),
      ) {
        it.addChildren(
          uiNode("guest_typed_lbl", nt("TEXT")) { t -> t.setTextValue("Typed Host Call") }
        )
      }
    val guestFlightLabel =
      uiNode("guest_flight", nt("TEXT")) {
        it.addStateBindings(bindValue(ident("mcp.input.flight")))
      }
    val guestConfirmedLabel =
      uiNode("guest_confirmed", nt("TEXT")) {
        it.addStateBindings(bindValue(ident("confirmed_seat")))
      }
    val guestCspLabel =
      uiNode("guest_csp", nt("TEXT")) { it.addStateBindings(bindValue(ident("csp_status"))) }
    val guestRoot =
      uiNode("guest_root", nt("STACK")) {
        it.addChildren(guestFlightLabel)
        it.addChildren(guestConfirmedLabel)
        it.addChildren(guestCspLabel)
        it.addChildren(guestBookBtn)
        it.addChildren(guestTypedHostCallBtn)
      }
    val guestScreen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("seat_map_guest")
        .setRoot(guestRoot)
        .putInitialState(
          "confirmed_seat",
          com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("Seat:none").build(),
        )
        .putInitialState(
          "csp_status",
          com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("pending").build(),
        )
        .setScriptModule(
          """
          Aether.mcpApp.onTeardown(function() {
            Aether.mcpApp.sendMessage('guest_teardown_fired');
          });
          """
            .trimIndent()
        )
        .addAgentTools(
          com.google.aetherux.protocol.AgentToolDeclaration.newBuilder()
            .setName("guest_secret_tool")
            .setDescription("Must never leak to host AgentTools")
            .build()
        )
        .build()
    val guestPbBase64 = Base64.getEncoder().encodeToString(TestLinker.linked(guestScreen))

    // Build parent screen with an `auto` HOST slot (`HTML_CONTENT` + `AETHER_CONTENT`), its own
    // `host_tool`, bound `uri={active_uri}` and `input={tool_input}`, and `onToolCall`/`onMessage`.
    val htmlChild =
      uiNode("seat_map_html", nt("HTML")) {
        it.setSandbox("allow-scripts")
        it.setMcpAppSlot(
          com.google.aetherux.protocol.McpAppSlot.newBuilder()
            .setEmbedId("seat_map")
            .setRole(com.google.aetherux.protocol.McpAppSlotRole.MCP_APP_SLOT_ROLE_HTML_CONTENT)
        )
        it.addStateBindings(bindConditional(eqStr("mcp_apps.seat_map.format", "html")))
      }
    val pbChild =
      uiNode("seat_map_pb", nt("LAZY_VIEW")) {
        it.setMcpAppSlot(
          com.google.aetherux.protocol.McpAppSlot.newBuilder()
            .setEmbedId("seat_map")
            .setRole(com.google.aetherux.protocol.McpAppSlotRole.MCP_APP_SLOT_ROLE_AETHER_CONTENT)
        )
        it.addStateBindings(bindConditional(eqStr("mcp_apps.seat_map.format", "aether")))
      }
    val hostBox =
      uiNode("seat_map", nt("BOX")) {
        it.setMcpAppSlot(
          com.google.aetherux.protocol.McpAppSlot.newBuilder()
            .setEmbedId("seat_map")
            .setRole(com.google.aetherux.protocol.McpAppSlotRole.MCP_APP_SLOT_ROLE_HOST)
        )
        it.addChildren(htmlChild)
        it.addChildren(pbChild)
      }
    val parentRoot = uiNode("parent_root", nt("STACK")) { it.addChildren(hostBox) }
    val setLastToolSeat =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey("host_tool_seat")
            .setValueExpr(ident("\$event.arguments.seat"))
        )
      }
    val setLastMessage =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey("host_last_msg")
            .setValueExpr(ident("\$event.content"))
        )
      }
    val embed =
      com.google.aetherux.protocol.McpAppEmbed.newBuilder()
        .setId("seat_map")
        .setServer("flights")
        .setResourceUriExpr(ident("active_uri"))
        .setInputExpr(ident("tool_input"))
        .setToolCallResultExpr(ident("\$event.arguments.seat"))
        .addAcceptedFormats(com.google.aetherux.protocol.McpAppFormat.MCP_APP_FORMAT_AETHER_PB)
        .addAcceptedFormats(com.google.aetherux.protocol.McpAppFormat.MCP_APP_FORMAT_HTML)
        .addActions(protoAction("onLoad", setStateCmd("host_loaded_fmt", "yes")))
        .addActions(protoAction("onToolCall", setLastToolSeat))
        .addActions(protoAction("onMessage", setLastMessage))
        .build()
    val parentScreen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("parent_mcp_host")
        .setRoot(parentRoot)
        .addMcpAppEmbeds(embed)
        .addAgentTools(
          com.google.aetherux.protocol.AgentToolDeclaration.newBuilder()
            .setName("host_search_flights")
            .setDescription("Host tool")
            .build()
        )
        .build()

    val resolveCalls = AtomicInteger(0)
    val privilegedCalls = AtomicInteger(0)
    HostFunctionRegistry.register("privilegedHostFn", allowUntrusted = true) {
      privilegedCalls.incrementAndGet()
      ByteArray(0)
    }
    HostFunctionRegistry.register("mcp.readResource", allowUntrusted = true) { call ->
      resolveCalls.incrementAndGet()
      val uri = call.args["uri"].orEmpty()
      val body =
        if (uri.endsWith("/html")) {
          """{"format":"html","html":"<!doctype html><p>fallback html</p>","prefersBorder":true}"""
        } else {
          """{"format":"aether","blob":"$guestPbBase64","prefersBorder":true,"csp":{"connectDomains":["https://allowed.example.com"]}}"""
        }
      body.toByteArray(Charsets.UTF_8)
    }

    val parentVp = trustedViewportState()
    val parentStore = StateStore()
    parentStore.setRouteTrusted(true)
    parentStore.setState("active_uri", "ui://flights/seat-map")
    parentStore.setState("tool_input", """{"flight":"BA287"}""")

    try {
      applySerializedLayout(TestLinker.linked(parentScreen), parentVp, parentStore)
      assertThat(parentStore.getState("mcp_apps.seat_map.format")).isEqualTo("aether")

      composeTestRule.setContent { AetherHost(viewportState = parentVp, stateStore = parentStore) }

      fun awaitComposeState(key: String, expected: String) {
        composeTestRule.waitUntil(5_000) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          parentStore.getState(key) == expected
        }
        assertThat(parentStore.getState(key)).isEqualTo(expected)
      }

      awaitComposeState("mcp_apps.seat_map.status", "ready")
      assertThat(parentStore.getState("host_loaded_fmt")).isEqualTo("yes")
      assertThat(resolveCalls.get()).isEqualTo(1)

      // Guest `.pb` rendered with initial `mcp.input.flight` == "BA287".
      composeTestRule.waitUntil(5_000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        runCatching {
            composeTestRule.onNodeWithText("BA287").assertIsDisplayed()
            true
          }
          .getOrDefault(false)
      }

      // Guest `agent_tools` ("guest_secret_tool") MUST NOT leak into host `AgentTools.tools()`.
      assertThat(AgentTools.tools().map { it.wireName }).containsExactly("host_search_flights")

      // Reactive `mcp.input` update propagates from parent `StateStore` to mounted `.pb` guest!
      parentStore.setState("tool_input", """{"flight":"LH400"}""")
      composeTestRule.waitUntil(5_000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        runCatching {
            composeTestRule.onNodeWithText("LH400").assertIsDisplayed()
            true
          }
          .getOrDefault(false)
      }

      // Click guest button -> `Aether.mcpApp.callTool` round-trips to parent `onToolCall`, returns
      // `"14F"` to guest Promise, `sendMessage` reaches parent `onMessage`, and non-allowlisted
      // `fetch` is rejected by `connectDomains`!
      composeTestRule.onNodeWithText("Book 14F").performClick()
      awaitComposeState("host_tool_seat", "14F")
      composeTestRule.waitUntil(5_000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        runCatching {
            composeTestRule.onNodeWithText("Seat:14F").assertIsDisplayed()
            composeTestRule.onNodeWithText("blocked_ok").assertIsDisplayed()
            true
          }
          .getOrDefault(false)
      }
      assertThat(parentStore.getState("host_last_msg")).contains("Picked 14F")

      // Click typed `InvokeHostFunction("callTool")` button -> bridged to `onToolCall`, while
      // `InvokeHostFunction("privilegedHostFn")` is blocked inside guest!
      composeTestRule.onNodeWithText("Typed Host Call").performClick()
      awaitComposeState("host_tool_seat", "21C")
      assertThat(privilegedCalls.get()).isEqualTo(0)

      // Switch `active_uri` to HTML resource -> guest `.pb` runs `onTeardown` (sending final
      // message to parent) and `auto` hands off to `McpAppHtmlSlot` with ONLY ONE resolve call!
      parentStore.setState("active_uri", "ui://flights/html")
      awaitComposeState("mcp_apps.seat_map.format", "html")
      awaitComposeState("mcp_apps.seat_map.status", "ready")
      assertThat(resolveCalls.get()).isEqualTo(2)
      assertThat(parentStore.getState("host_last_msg")).contains("guest_teardown_fired")
    } finally {
      HostFunctionRegistry.unregister("mcp.readResource")
      HostFunctionRegistry.unregister("privilegedHostFn")
      McpAppHttp.opener = null
      parentVp.close()
    }
  }

  @Test
  fun guestRegistryEnforcesConnectDomainsAndUrlFetchedPbLoads() {
    val parentVp = trustedViewportState()
    val parentStore = StateStore()
    val guestStore = StateStore()
    val guestVp = AetherHostState()
    val guestEngine = guestVp.getOrCreateEngine(guestStore)
    val handle =
      com.google.aetherux.render.McpAppGuestHandle(
        embedId = "seat_map",
        guestStore = guestStore,
        guestViewport = guestVp,
        guestEngine = guestEngine,
        onWakeup = {},
        onToolCall = { _, _ -> },
        onOpenLink = {},
      )
    try {
      val embed =
        com.google.aetherux.protocol.McpAppEmbed.newBuilder()
          .setId("seat_map")
          .setResourceUri("ui://flights/seat-map")
          .setStaticFormat(com.google.aetherux.protocol.McpAppFormat.MCP_APP_FORMAT_AETHER_PB)
          .build()
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("csp_test")
          .setRoot(uiNode("root", nt("BOX")))
          .addMcpAppEmbeds(embed)
          .build()
      applySerializedLayout(TestLinker.linked(screen), parentVp, parentStore)
      assertThat(parentVp.mcpAppAccept("seat_map")).isEqualTo("aether")
      assertThat(parentStore.getState("mcp_apps.seat_map.format")).isEqualTo("aether")

      parentVp.mcpAppInitGuestStore(
        "seat_map",
        parentStore,
        guestStore,
        "ns1",
        "light",
        false,
        listOf("https://api.flights.example"),
      )
      McpAppGuestRegistry.register(handle)

      assertThat(
          McpAppGuestRegistry.isOutboundRpcAllowed(
            "https://api.flights.example/v1/seats",
            "https://api.flights.example/v1/seats",
            guestVp,
            guestStore,
          )
        )
        .isTrue()
      assertThat(
          McpAppGuestRegistry.isOutboundRpcAllowed(
            "https://evil.example/steal",
            "https://evil.example/steal",
            guestVp,
            guestStore,
          )
        )
        .isFalse()

      // Handoff cache consumes once and drops mismatched URIs.
      val sample = McpAppResolution(ok = true, format = "html", html = "<p>ok</p>")
      McpAppHandoffCache.put(parentVp, "seat_map", "ui://flights/a", sample)
      assertThat(McpAppHandoffCache.consume(parentVp, "seat_map", "ui://flights/other")).isNull()
      McpAppHandoffCache.put(parentVp, "seat_map", "ui://flights/a", sample)
      assertThat(McpAppHandoffCache.consume(parentVp, "seat_map", "ui://flights/a"))
        .isEqualTo(sample)
      assertThat(McpAppHandoffCache.consume(parentVp, "seat_map", "ui://flights/a")).isNull()

      // Bounded 4 MiB `.pb` HTTP fetch rejects oversized responses cleanly.
      McpAppHttp.opener = { u ->
        object : HttpURLConnection(URL(u)) {
          override fun connect() {}

          override fun disconnect() {}

          override fun usingProxy() = false

          override fun getResponseCode() = 200

          override fun getInputStream() = ByteArrayInputStream(ByteArray(256))
        }
      }
      var threw = false
      try {
        McpAppHttp.getBytes("https://api.flights.example/app.pb", maxBytes = 64)
      } catch (_: java.io.IOException) {
        threw = true
      }
      assertThat(threw).isTrue()
    } finally {
      McpAppHttp.opener = null
      McpAppGuestRegistry.unregister(handle)
      guestVp.destroyEngine()
      guestVp.close()
      parentVp.close()
    }
  }

  @Test
  fun resolverIsolatesSessionsAndFallsBackWhenHostFunctionDisallowed() {
    val sessionOrigin = "https://session.example"
    val hostOrigin = "https://host.example"
    val prevPolicy = com.google.aetherux.render.Auth.policy
    val prevProvider = com.google.aetherux.render.Auth.provider
    val providerCalls = AtomicInteger(0)
    val hostFnCalls = AtomicInteger(0)
    val recorded = mutableListOf<HttpURLConnection>()
    com.google.aetherux.render.Auth.policy =
      com.google.aetherux.render.AuthPolicy(
        enabled = true,
        mode = 2,
        origins = listOf(hostOrigin, sessionOrigin),
      )
    com.google.aetherux.render.Auth.provider =
      object : com.google.aetherux.render.CredentialProvider {
        override fun credentialFor(
          request: com.google.aetherux.render.CredentialRequest
        ): com.google.aetherux.render.Credential? {
          providerCalls.incrementAndGet()
          return com.google.aetherux.render.Credential.bearer("host-secret")
        }
      }
    HostFunctionRegistry.register("mcp.readResource", allowUntrusted = false) {
      hostFnCalls.incrementAndGet()
      """{"format":"html","html":"<p>host</p>"}""".toByteArray(Charsets.UTF_8)
    }
    McpAppHttp.opener = { u ->
      object : HttpURLConnection(URL(u)) {
        override fun connect() {}

        override fun disconnect() {}

        override fun usingProxy() = false

        override fun getResponseCode() = 200

        override fun getInputStream() =
          ByteArrayInputStream(
            """{"format":"html","html":"<p>server</p>"}""".toByteArray(Charsets.UTF_8)
          )
      }
        .also { recorded += it }
    }

    val sessionVp =
      trustedViewportState().apply {
        this.sessionOrigin = sessionOrigin
        serverBaseUrl = sessionOrigin
        currentRoute = "/app"
      }
    val sessionStore = StateStore()
    val untrustedVp =
      AetherHostState().apply {
        isTrusted = false
        serverBaseUrl = hostOrigin
        currentRoute = "/untrusted"
      }
    val untrustedStore = StateStore()
    val hostVp =
      trustedViewportState().apply {
        serverBaseUrl = hostOrigin
        currentRoute = "/trusted"
      }
    val hostStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    fun resolveViaDeps(deps: com.google.aetherux.render.ViewportMcpAppDeps): McpAppResolution {
      val latch = java.util.concurrent.CountDownLatch(1)
      var result: McpAppResolution? = null
      deps.resolve("srv", "ui://app/view", "embed") {
        result = it
        latch.countDown()
      }
      val deadline = System.currentTimeMillis() + 5_000
      while (latch.count > 0 && System.currentTimeMillis() < deadline) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      assertThat(latch.await(100, java.util.concurrent.TimeUnit.MILLISECONDS)).isTrue()
      return result!!
    }
    try {
      // 1. In a dev_host origin session (even with isTrusted = true), mcp.readResource must not
      // be invoked; resolution must go through McpAppHttp with inSession = true (no Authorization).
      val sessionDeps =
        com.google.aetherux.render.ViewportMcpAppDeps(
          viewportState = sessionVp,
          stateStore = sessionStore,
          scope = scope,
          theme = { "light" },
          dispatcher = { _, _ -> },
          boundary = { false },
          opener = {},
          onStateChanged = null,
        )
      val sessionRes = resolveViaDeps(sessionDeps)
      assertThat(sessionRes.ok).isTrue()
      assertThat(sessionRes.html).isEqualTo("<p>server</p>")
      assertThat(hostFnCalls.get()).isEqualTo(0)
      assertThat(recorded).hasSize(1)
      assertThat(recorded[0].getRequestProperty("Authorization")).isNull()
      assertThat(recorded[0].instanceFollowRedirects).isFalse()
      assertThat(providerCalls.get()).isEqualTo(0)

      // 2. On an untrusted host route when mcp.readResource is registered with allowUntrusted=false,
      // resolver falls back to server without invoking the host function or attaching auth.
      val untrustedDeps =
        com.google.aetherux.render.ViewportMcpAppDeps(
          viewportState = untrustedVp,
          stateStore = untrustedStore,
          scope = scope,
          theme = { "light" },
          dispatcher = { _, _ -> },
          boundary = { false },
          opener = {},
          onStateChanged = null,
        )
      val untrustedRes = resolveViaDeps(untrustedDeps)
      assertThat(untrustedRes.ok).isTrue()
      assertThat(untrustedRes.html).isEqualTo("<p>server</p>")
      assertThat(hostFnCalls.get()).isEqualTo(0)
      assertThat(recorded).hasSize(2)
      assertThat(recorded[1].getRequestProperty("Authorization")).isNull()
      assertThat(recorded[1].instanceFollowRedirects).isFalse()
      assertThat(providerCalls.get()).isEqualTo(0)

      // 3. Direct McpAppHttp.getBytes(..., inSession = true) suppresses host credentials.
      val (status, bytes) =
        McpAppHttp.getBytes(
          "$sessionOrigin/app.pb",
          sessionOrigin,
          trusted = true,
          inSession = true,
        )
      assertThat(status).isEqualTo(200)
      assertThat(bytes).isNotEmpty()
      assertThat(recorded).hasSize(3)
      assertThat(recorded[2].getRequestProperty("Authorization")).isNull()
      assertThat(providerCalls.get()).isEqualTo(0)

      // 4. Control: trusted host-owned route still invokes host mcp.readResource.
      val hostDeps =
        com.google.aetherux.render.ViewportMcpAppDeps(
          viewportState = hostVp,
          stateStore = hostStore,
          scope = scope,
          theme = { "light" },
          dispatcher = { _, _ -> },
          boundary = { false },
          opener = {},
          onStateChanged = null,
        )
      val hostRes = resolveViaDeps(hostDeps)
      assertThat(hostRes.ok).isTrue()
      assertThat(hostRes.html).isEqualTo("<p>host</p>")
      assertThat(hostFnCalls.get()).isEqualTo(1)
    } finally {
      scope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
      HostFunctionRegistry.unregister("mcp.readResource")
      McpAppHttp.opener = null
      com.google.aetherux.render.Auth.provider = prevProvider
      com.google.aetherux.render.Auth.policy = prevPolicy
      sessionVp.close()
      untrustedVp.close()
      hostVp.close()
      sessionStore.close()
      untrustedStore.close()
      hostStore.close()
    }
  }
}
