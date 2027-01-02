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

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.ClientRowScope
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.ImageCache
import com.google.aetherux.render.InteractionEvent
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.RuntimeEnv
import com.google.aetherux.render.RuntimeObserver
import com.google.aetherux.render.SseClient
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.TokenResolver
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.bitmapCache
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.id
import com.google.aetherux.render.urlConnectionFactory
import com.google.aetherux.render.withEvent
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.google.thirdparty.robolectric.screendiffing.captureToBitmap
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.launch
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Server actions over HTTP and gRPC, the route-trust gate on state writes, visibility tracking,
 * host functions, SSE and telemetry.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostServerActionTest : AetherHostTestBase() {

  // --- gRPC server actions ---------------------------------------------------

  /** An HttpURLConnection fake answering [responseCode] with [body] and [headers]. */
  private class FakeGrpcConnection(
    url: java.net.URL,
    private val responseCodeValue: Int,
    private val body: ByteArray,
    private val headers: Map<String, String>,
  ) : java.net.HttpURLConnection(url) {
    val sent = java.io.ByteArrayOutputStream()

    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getOutputStream(): java.io.OutputStream = sent

    override fun getInputStream(): java.io.InputStream = java.io.ByteArrayInputStream(body)

    override fun getErrorStream(): java.io.InputStream = java.io.ByteArrayInputStream(body)

    override fun getResponseCode(): Int = responseCodeValue

    override fun getHeaderField(name: String?): String? =
      headers.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value
  }

  /** One gRPC length-prefixed frame: [flags], a big-endian length, then [payload]. */
  private fun grpcFrame(flags: Int, payload: ByteArray): ByteArray =
    java.nio.ByteBuffer.allocate(5 + payload.size)
      .put(flags.toByte())
      .putInt(payload.size)
      .put(payload)
      .array()

  /** A gRPC-Web response body: [message] then a trailer frame carrying `grpc-status: 0`. */
  private fun grpcWebOkBody(message: com.google.aetherux.protocol.ActionResponse): ByteArray =
    grpcFrame(0, message.toByteArray()) +
      grpcFrame(0x80, "grpc-status: 0\r\n".toByteArray(Charsets.US_ASCII))

  /** A SERVER_ACTION configured as gRPC, as the compilers stamp it from `endpoints`. */
  private fun grpcServerAction(
    url: String = "/api/greet",
    grpcPath: String = "",
    endpointOrigin: String = "",
    timeoutMs: Int = 0,
    build: (com.google.aetherux.protocol.ServerActionParams.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.Command =
    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
      val p =
        com.google.aetherux.protocol.ServerActionParams.newBuilder()
          .setUrl(url)
          .putParams("name", lit("Ada"))
          .setMobileTransport(com.google.aetherux.protocol.ActionTransport.ACTION_TRANSPORT_GRPC)
          .setGrpcPath(grpcPath)
          .setEndpointOrigin(endpointOrigin)
          .setTimeoutMs(timeoutMs)
      build(p)
      it.setServerActionParams(p)
    }

  private fun actionResult(text: String): com.google.aetherux.protocol.ActionResponse =
    com.google.aetherux.protocol.ActionResponse.newBuilder().setResult(lit(text)).build()

  /**
   * With no host transport, a gRPC action is a gRPC-Web POST of a framed `FormData` to the
   * endpoint's origin + method, carrying the metadata and deadline, and `ActionResponse.result`
   * lands in the target key.
   */
  @Test
  fun grpcServerActionUsesTheBuiltInGrpcWebTransport() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    var conn: FakeGrpcConnection? = null
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      FakeGrpcConnection(
          url,
          200,
          grpcWebOkBody(actionResult("Hello, Ada")),
          mapOf("Content-Type" to "application/grpc-web+proto"),
        )
        .also { conn = it }
    }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        grpcServerAction(endpointOrigin = "https://grpc.example.test/", timeoutMs = 2500) {
          it.setTargetStateKey("greeting").setRollbackId("rb_1")
        },
        viewportState = viewportState,
      )
      awaitState(stateStore, "greeting", "Hello, Ada")

      val c = conn!!
      assertThat(c.url.toString())
        .isEqualTo("https://grpc.example.test/aetherux.protocol.AetherActionService/SubmitAction")
      assertThat(c.getRequestProperty("Content-Type")).isEqualTo("application/grpc-web+proto")
      assertThat(c.getRequestProperty("x-grpc-web")).isEqualTo("1")
      assertThat(c.getRequestProperty("grpc-timeout")).isEqualTo("2500m")
      assertThat(c.getRequestProperty("x-aether-rollback-id")).isEqualTo("rb_1")
      assertThat(c.getRequestProperty("x-aether-platform")).isEqualTo("android")
      assertThat(c.readTimeout).isEqualTo(2500)

      val sent = c.sent.toByteArray()
      assertThat(sent[0].toInt()).isEqualTo(0)
      assertThat(java.nio.ByteBuffer.wrap(sent, 1, 4).int).isEqualTo(sent.size - 5)
      val form = com.google.aetherux.protocol.FormData.parseFrom(sent.copyOfRange(5, sent.size))
      assertThat(form.action).isEqualTo("/api/greet")
      assertThat(form.rollbackId).isEqualTo("rb_1")
      assertThat(form.fieldsMap["name"]?.stringValue).isEqualTo("Ada")
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
  }

  /**
   * A non-OK status (here a trailers-only `UNAUTHENTICATED`) takes the error path: the decoded
   * `grpc-message` in `error_state_key`, the code in `<error_state_key>_code`, the optimistic value
   * rolled back and the rollback flag set.
   */
  @Test
  fun grpcServerActionErrorStatusWritesMessageAndCode() {
    val stateStore = StateStore()
    stateStore.setState("greeting", "before")
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      FakeGrpcConnection(
        url,
        200,
        ByteArray(0),
        mapOf(
          "Content-Type" to "application/grpc-web+proto",
          "grpc-status" to "16",
          "grpc-message" to "login%20required",
        ),
      )
    }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        grpcServerAction {
          it
            .setTargetStateKey("greeting")
            .setErrorStateKey("greet_error")
            .setRollbackOnError(true)
            .setRollbackId("greet_failed")
        },
        viewportState = viewportState,
      )
      awaitState(stateStore, "greet_error_code", "16")
      assertThat(stateStore.getState("greet_error")).isEqualTo("login required")
      assertThat(stateStore.getState("greeting")).isEqualTo("before")
      assertThat(stateStore.getState("greet_failed")).isEqualTo("true")
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
  }

  /**
   * An HTTP error writes the canonical `HTTP <status> <phrase>` and `<error_state_key>_status`
   * (STATE_SEMANTICS §6), never the URL; exceptions map onto the fixed network-error kinds.
   */
  @Test
  fun httpServerActionErrorWritesCanonicalMessageAndStatus() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url -> FakeGrpcConnection(url, 404, ByteArray(0), emptyMap()) }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
          it.setServerActionParams(
            com.google.aetherux.protocol.ServerActionParams.newBuilder()
              .setUrl("/api/save?token=secret")
              .setErrorStateKey("save_error")
          )
        },
        viewportState = viewportState,
      )
      awaitState(stateStore, "save_error_status", "404")
      assertThat(stateStore.getState("save_error")).isEqualTo("HTTP 404 Not Found")
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
    val kind = { e: Throwable -> com.google.aetherux.render.networkErrorKind(e) }
    assertThat(kind(java.net.SocketTimeoutException())).isEqualTo("timeout")
    assertThat(kind(java.net.UnknownHostException())).isEqualTo("dns")
    assertThat(kind(javax.net.ssl.SSLHandshakeException("x"))).isEqualTo("tls")
    assertThat(kind(java.net.ConnectException())).isEqualTo("offline")
    assertThat(kind(java.io.InterruptedIOException())).isEqualTo("aborted")
    assertThat(kind(IllegalStateException())).isEqualTo("unknown")
    assertThat(com.google.aetherux.render.actionFailureMessage(java.net.SocketTimeoutException()))
      .isEqualTo("Network error: timeout")
    assertThat(com.google.aetherux.render.actionFailureMessage(java.net.MalformedURLException()))
      .isEqualTo("Invalid URL")
    assertThat(com.google.aetherux.render.DirectJniBridge.httpErrorMessage(599))
      .isEqualTo("HTTP 599")
  }

  /**
   * A registered [com.google.aetherux.render.GrpcTransport] carries the call instead of HTTP: it
   * gets the method, the unframed `FormData` and lowercase metadata, and its unframed
   * `ActionResponse` is applied.
   */
  @Test
  fun grpcServerActionUsesTheHostTransport() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    var calledPath: String? = null
    var calledRequest: ByteArray? = null
    var calledHeaders: Map<String, String>? = null
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { throw AssertionError("the host transport should carry the call") }
    com.google.aetherux.render.Grpc.transport =
      com.google.aetherux.render.GrpcTransport { path, request, headers ->
        calledPath = path
        calledRequest = request
        calledHeaders = headers
        actionResult("from host").toByteArray()
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        grpcServerAction(grpcPath = "/acme.Greeter/Greet") {
          it.setTargetStateKey("greeting").setRollbackId("rb_2")
        },
        viewportState = viewportState,
      )
      awaitState(stateStore, "greeting", "from host")
      assertThat(calledPath).isEqualTo("/acme.Greeter/Greet")
      val form = com.google.aetherux.protocol.FormData.parseFrom(calledRequest!!)
      assertThat(form.action).isEqualTo("/api/greet")
      assertThat(form.fieldsMap["name"]?.stringValue).isEqualTo("Ada")
      assertThat(calledHeaders).containsEntry("x-aether-rollback-id", "rb_2")
      assertThat(calledHeaders).containsEntry("x-aether-platform", "android")
    } finally {
      com.google.aetherux.render.Grpc.transport = null
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
  }

  /**
   * A trusted route of an app a developer host opened in a session of its own never goes through
   * the host's gRPC channel, which carries the host's credentials: it uses gRPC-Web instead.
   */
  @Test
  fun sessionGrpcServerActionNeverUsesTheHostTransport() {
    val stateStore = StateStore()
    val viewportState =
      trustedViewportState().apply {
        serverBaseUrl = "http://192.168.1.50:3000"
        sessionOrigin = "http://192.168.1.50:3000"
      }
    var hostCalls = 0
    var conn: FakeGrpcConnection? = null
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      FakeGrpcConnection(
          url,
          200,
          grpcWebOkBody(actionResult("from the session's server")),
          mapOf("Content-Type" to "application/grpc-web+proto"),
        )
        .also { conn = it }
    }
    com.google.aetherux.render.Grpc.transport =
      com.google.aetherux.render.GrpcTransport { _, _, _ ->
        hostCalls++
        actionResult("from host").toByteArray()
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        grpcServerAction { it.setTargetStateKey("greeting") },
        viewportState = viewportState,
      )
      awaitState(stateStore, "greeting", "from the session's server")
      assertThat(hostCalls).isEqualTo(0)
      assertThat(conn!!.url.toString()).startsWith("http://192.168.1.50:3000/")
    } finally {
      com.google.aetherux.render.Grpc.transport = null
      urlConnectionFactory = originalFactory
      viewportState.close()
    }
  }

  /**
   * An embedded native `.pb` MCP App guest never uses the host's [Grpc.transport], even when
   * `sessionOrigin` is null and the guest is trusted: it routes through gRPC-Web instead, matching
   * `Auth.attach` and iOS `performGrpcAttempt`.
   */
  @Test
  fun mcpAppGuestGrpcServerActionNeverUsesTheHostTransport() {
    val parentStore = StateStore()
    val parentVp = trustedViewportState()
    val guestStore = StateStore()
    val guestVp =
      trustedViewportState().apply {
        isTrusted = true
        serverBaseUrl = "https://guest.example.test"
      }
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
    var hostCalls = 0
    var conn: FakeGrpcConnection? = null
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      FakeGrpcConnection(
          url,
          200,
          grpcWebOkBody(actionResult("from guest grpc-web")),
          mapOf("Content-Type" to "application/grpc-web+proto"),
        )
        .also { conn = it }
    }
    com.google.aetherux.render.Grpc.transport =
      com.google.aetherux.render.GrpcTransport { _, _, _ ->
        hostCalls++
        actionResult("from host").toByteArray()
      }
    try {
      val embed =
        com.google.aetherux.protocol.McpAppEmbed.newBuilder()
          .setId("seat_map")
          .setResourceUri("ui://flights/seat-map")
          .setStaticFormat(com.google.aetherux.protocol.McpAppFormat.MCP_APP_FORMAT_AETHER_PB)
          .build()
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("guest_grpc_host")
          .setRoot(uiNode("root", nt("BOX")))
          .addMcpAppEmbeds(embed)
          .build()
      applySerializedLayout(TestLinker.linked(screen), parentVp, parentStore)
      parentVp.mcpAppInitGuestStore(
        "seat_map",
        parentStore,
        guestStore,
        "ns1",
        "light",
        true,
        listOf("https://guest.example.test"),
      )
      com.google.aetherux.render.McpAppGuestRegistry.register(handle)

      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        guestStore,
        scope,
        grpcServerAction(url = "/api/greet", grpcPath = "/acme.Greeter/Greet") {
          it.setTargetStateKey("greeting")
        },
        viewportState = guestVp,
      )
      awaitState(guestStore, "greeting", "from guest grpc-web")
      assertThat(hostCalls).isEqualTo(0)
      assertThat(conn!!.url.toString()).isEqualTo("https://guest.example.test/acme.Greeter/Greet")
      assertThat(conn!!.instanceFollowRedirects).isFalse()

      // Status 16 on an auth=2 guest action must not be treated as a host auth action.
      urlConnectionFactory = { url ->
        FakeGrpcConnection(
            url,
            200,
            grpcFrame(0x80, "grpc-status: 16\r\ngrpc-message: guest-denied\r\n".toByteArray(Charsets.US_ASCII)),
            mapOf("Content-Type" to "application/grpc-web+proto"),
          )
          .also { conn = it }
      }
      dispatch(
        guestStore,
        scope,
        grpcServerAction(url = "/api/greet", grpcPath = "/acme.Greeter/Greet") {
          it.setAuthValue(2)
          it.setErrorStateKey("guest_err")
        },
        viewportState = guestVp,
      )
      awaitState(guestStore, "guest_err_code", "16")
      assertThat(guestStore.getState("guest_err")).isEqualTo("guest-denied")
    } finally {
      com.google.aetherux.render.McpAppGuestRegistry.unregister(handle)
      com.google.aetherux.render.Grpc.transport = null
      urlConnectionFactory = originalFactory
      guestVp.destroyEngine()
      guestVp.close()
      parentVp.close()
    }
  }

  /** `timeout_ms` bounds a host call; running past it is `DEADLINE_EXCEEDED` (4). */
  @Test
  fun grpcServerActionDeadlineIsDeadlineExceeded() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    com.google.aetherux.render.Grpc.transport =
      com.google.aetherux.render.GrpcTransport { _, _, _ ->
        kotlinx.coroutines.delay(30_000)
        ByteArray(0)
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        grpcServerAction(timeoutMs = 50) { it.setErrorStateKey("greet_error") },
        viewportState = viewportState,
      )
      awaitState(stateStore, "greet_error_code", "4")
      assertThat(stateStore.getState("greet_error")).isEqualTo("Deadline exceeded")
    } finally {
      com.google.aetherux.render.Grpc.transport = null
      viewportState.close()
    }
  }

  /** A host transport's [com.google.aetherux.render.GrpcException] carries its status code. */
  @Test
  fun grpcServerActionHostExceptionCarriesItsCode() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    com.google.aetherux.render.Grpc.transport =
      com.google.aetherux.render.GrpcTransport { _, _, _ ->
        throw com.google.aetherux.render.GrpcException(7, "not yours")
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(
        stateStore,
        scope,
        grpcServerAction { it.setErrorStateKey("greet_error") },
        viewportState = viewportState,
      )
      awaitState(stateStore, "greet_error_code", "7")
      assertThat(stateStore.getState("greet_error")).isEqualTo("not yours")
    } finally {
      com.google.aetherux.render.Grpc.transport = null
      viewportState.close()
    }
  }

  /**
   * On an untrusted route a gRPC action needs its method on the allowlist as well as its URL, so
   * configuring an endpoint as gRPC cannot widen what the route reaches.
   */
  @Test
  fun untrustedGrpcServerActionNeedsItsMethodAllowlisted() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.serverBaseUrl = "https://actions.example.test"
    viewportState.isTrusted = false
    viewportState.allowedRpc = listOf("/api/greet")
    var calls = 0
    com.google.aetherux.render.Grpc.transport =
      com.google.aetherux.render.GrpcTransport { _, _, _ ->
        calls++
        actionResult("x").toByteArray()
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, grpcServerAction(), viewportState = viewportState)
      Thread.sleep(200)
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(calls).isEqualTo(0)

      viewportState.allowedRpc =
        listOf("/api/greet", "/aetherux.protocol.AetherActionService/SubmitAction")
      dispatch(stateStore, scope, grpcServerAction(), viewportState = viewportState)
      val deadline = System.currentTimeMillis() + 5_000
      while (calls == 0 && System.currentTimeMillis() < deadline) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      assertThat(calls).isEqualTo(1)
    } finally {
      com.google.aetherux.render.Grpc.transport = null
      viewportState.close()
    }
  }

  /** The hand-written JSON body encoder escapes everything RFC 8259 requires. */
  @Test
  fun serverActionJsonBodyEscapesStrings() {
    assertThat(com.google.aetherux.render.encodeJsonStringMap(emptyMap())).isEqualTo("{}")
    assertThat(
        com.google.aetherux.render.encodeJsonStringMap(
          linkedMapOf("q" to "say \"hi\"\\ \n\t\u0001", "é" to "✓")
        )
      )
      .isEqualTo("""{"q":"say \"hi\"\\ \n\t\u0001","é":"✓"}""")
  }

  /**
   * A server-action response is JSON, read with the web runtime's semantics. A protobuf or gRPC
   * body is refused: no HTTP+JSON endpoint answers one.
   */
  @Test
  @Suppress("DEPRECATION")
  fun serverActionResponseIsDecodedByContentType() {
    val stateStore = StateStore()

    // JSON: `state_delta` wins; otherwise the object is merged.
    com.google.aetherux.render.applyServerActionResponse(
      "application/json; charset=utf-8",
      """{"state_delta":{"saved":"yes"},"noise":1}""".toByteArray(),
      targetKey = null,
      targetBinding = "",
      stateStore = stateStore,
      trusted = true,
    )
    assertThat(stateStore.getState("saved")).isEqualTo("yes")
    assertThat(stateStore.getState("noise")).isNull()

    // No Content-Type at all is treated as JSON too.
    com.google.aetherux.render.applyServerActionResponse(
      null,
      """{"greeting":"hi","count":2}""".toByteArray(),
      targetKey = null,
      targetBinding = "",
      stateStore = stateStore,
      trusted = true,
    )
    assertThat(stateStore.getState("greeting")).isEqualTo("hi")
    assertThat(stateStore.getState("count")).isEqualTo("2")

    // Binary bodies are not an HTTP+JSON answer: refused, nothing written.
    for (contentType in
      listOf("application/x-protobuf", "application/octet-stream", "application/grpc+proto")) {
      val refused =
        com.google.aetherux.render.applyServerActionResponse(
          contentType,
          """{"count":9}""".toByteArray(),
          targetKey = "raw",
          targetBinding = "",
          stateStore = stateStore,
          trusted = true,
        )
      assertThat(refused).isFalse()
    }
    assertThat(stateStore.getState("count")).isEqualTo("2")
    assertThat(stateStore.getState("raw")).isNull()

    // A target key receives the raw body, whatever it is.
    com.google.aetherux.render.applyServerActionResponse(
      "text/plain",
      "plain text".toByteArray(),
      targetKey = "raw",
      targetBinding = "",
      stateStore = stateStore,
      trusted = true,
    )
    assertThat(stateStore.getState("raw")).isEqualTo("plain text")

    // A non-protobuf body that is not valid UTF-8 fails closed and writes nothing.
    val decodedInvalid =
      com.google.aetherux.render.applyServerActionResponse(
        "application/json",
        byteArrayOf(0xFF.toByte(), 0xFE.toByte()),
        targetKey = "raw",
        targetBinding = "",
        stateStore = stateStore,
        trusted = true,
      )
    assertThat(decodedInvalid).isFalse()
    assertThat(stateStore.getState("raw")).isEqualTo("plain text")
  }

  /**
   * Every key a server-action response names goes through the route-trust gate: an untrusted
   * route's response can only write inside `sandbox.`, and the renderer's own `sys.` / `_aether`
   * keys are never writable from a response at any trust level. Mirrors the iOS
   * `testServerActionResponseOnUntrustedRouteStaysInSandbox`.
   */
  @Test
  fun serverActionResponseIsGatedByRouteTrust() {
    val untrusted = StateStore()
    com.google.aetherux.render.applyServerActionResponse(
      "application/json",
      """{"leak":"1","sandbox.ok":"2","sys.active_route":"/evil","storage.token":"x"}"""
        .toByteArray(),
      targetKey = null,
      targetBinding = "",
      stateStore = untrusted,
      trusted = false,
    )
    assertThat(untrusted.getState("leak")).isNull()
    assertThat(untrusted.getState("storage.token")).isNull()
    assertThat(untrusted.getState("sandbox.storage.token")).isNull()
    assertThat(untrusted.getState("sys.active_route")).isNull()
    assertThat(untrusted.getState("sandbox.ok")).isEqualTo("2")

    // The layout-authored target key and binding are server-action keys: sandboxed, not dropped.
    com.google.aetherux.render.applyServerActionResponse(
      "text/plain",
      "body".toByteArray(),
      targetKey = "storage.result",
      targetBinding = "sys.active_route",
      stateStore = untrusted,
      trusted = false,
    )
    assertThat(untrusted.getState("sandbox.storage.result")).isEqualTo("body")
    assertThat(untrusted.getState("storage.result")).isNull()
    assertThat(untrusted.getState("sys.active_route")).isNull()

    // Trusted: everything lands except the renderer's reserved keys.
    val trusted = StateStore()
    com.google.aetherux.render.applyServerActionResponse(
      "application/json",
      """{"fine":"1","sys.active_route":"/evil","_aether_known_routes.x":"true"}""".toByteArray(),
      targetKey = null,
      targetBinding = "",
      stateStore = trusted,
      trusted = true,
    )
    assertThat(trusted.getState("fine")).isEqualTo("1")
    assertThat(trusted.getState("sys.active_route")).isNull()
    assertThat(trusted.getState("_aether_known_routes.x")).isNull()
  }

  /** The gate table is the iOS `gatedStateKey` table, entry for entry. */
  @Test
  fun gatedStateKeyMatchesTheIosTable() {
    fun gate(key: String, source: com.google.aetherux.render.StateWriteSource, trusted: Boolean) =
      com.google.aetherux.render.gatedStateKey(key, source, trusted)
    val layout = com.google.aetherux.render.StateWriteSource.LAYOUT_COMMAND
    val action = com.google.aetherux.render.StateWriteSource.SERVER_ACTION
    val response = com.google.aetherux.render.StateWriteSource.SERVER_RESPONSE

    for (source in listOf(layout, action, response)) {
      assertThat(gate("", source, true)).isNull()
      assertThat(gate("", source, false)).isNull()
      assertThat(gate("plain", source, true)).isEqualTo("plain")
      assertThat(gate("sandbox.k", source, false)).isEqualTo("sandbox.k")
      // Untrusted: never a reserved key.
      assertThat(gate("sys.active_route", source, false)).isNull()
      assertThat(gate("_aether_known_routes.a", source, false)).isNull()
    }
    // Trusted: reserved keys only for a typed layout command (the host's own code).
    assertThat(gate("sys.active_route", layout, true)).isEqualTo("sys.active_route")
    assertThat(gate("sys.active_route", action, true)).isNull()
    assertThat(gate("sys.active_route", response, true)).isNull()
    // Untrusted layout/action writes to persisted keys are redirected into the sandbox.
    assertThat(gate("storage.a", layout, false)).isEqualTo("sandbox.storage.a")
    assertThat(gate("session.b", action, false)).isEqualTo("sandbox.session.b")
    assertThat(gate("plain", layout, false)).isEqualTo("plain")
    // Untrusted response writes are sandbox-only.
    assertThat(gate("plain", response, false)).isNull()
    assertThat(gate("storage.a", response, false)).isNull()
    // Trusted persisted keys are written as named.
    assertThat(gate("storage.a", layout, true)).isEqualTo("storage.a")
    assertThat(gate("storage.a", response, true)).isEqualTo("storage.a")
  }

  /**
   * The three JSON envelopes the Rust core reads for Android (`nativeJsonStateUpdates`), the same
   * mapping iOS reads through uniffi. A malformed body is null, not an empty list.
   */
  @Test
  fun jsonStateUpdatesReadsEveryEnvelope() {
    val serverResponse = StateStore.JsonStateEnvelope.SERVER_RESPONSE
    val pushMessage = StateStore.JsonStateEnvelope.PUSH_MESSAGE
    val flatObject = StateStore.JsonStateEnvelope.FLAT_OBJECT
    fun pairs(body: String, envelope: StateStore.JsonStateEnvelope) =
      StateStore.jsonStateUpdates(body, envelope)?.map { it.key to it.value }

    // Server response: `state_delta` map wins, else the object is merged; an operations array
    // applies its replace ops; values are stringified the way the store holds them.
    assertThat(pairs("""{"state_delta":{"a":1},"b":2}""", serverResponse))
      .containsExactly("a" to "1")
    assertThat(pairs("""{"b":2.5,"c":true,"d":null,"e":{"x":1}}""", serverResponse))
      .containsExactly("b" to "2.5", "c" to "true", "d" to "", "e" to """{"x":1}""")
      .inOrder()
    assertThat(
        pairs(
          """[{"op":"replace","state_path":"/state.k","value":"v"},{"op":"remove","path":"/z"}]""",
          serverResponse,
        )
      )
      .containsExactly("k" to "v")
    assertThat(pairs("not json", serverResponse)).isNull()
    assertThat(pairs("\"scalar\"", serverResponse)).isNull()

    // Push message: only operation arrays and `dynamic_state` carry state; the envelope never.
    assertThat(pairs("""{"event":"connected","channel":"dev"}""", pushMessage)).isEmpty()
    assertThat(pairs("""{"reload":true}""", pushMessage)).isEmpty()
    assertThat(pairs("""{"dynamic_state":{"a":"1","b":2}}""", pushMessage))
      .containsExactly("a" to "1", "b" to "2")
    assertThat(pairs("""{"patch":[{"op":"replace","path":"/p","value":true}]}""", pushMessage))
      .containsExactly("p" to "true")
    assertThat(
        pairs("""{"operations":[{"op":"replace","state_path":"o","value":1}]}""", pushMessage)
      )
      .containsExactly("o" to "1")
    assertThat(pairs("""[{"op":"replace","path":"/a","value":1}]""", pushMessage)).isNull()

    // Flat object: merged key by key with no envelope interpretation at all.
    assertThat(pairs("""{"state_delta":[1],"a":"x"}""", flatObject))
      .containsExactly("state_delta" to "[1]", "a" to "x")
    assertThat(pairs("""[1]""", flatObject)).isNull()
  }

  /**
   * Layout-authored writes are gated on Android as on iOS: without a viewport the dispatch fails
   * closed (untrusted), an untrusted route's `storage.` keys land in the sandbox and its `sys.`
   * writes are dropped, and a trusted layout keeps typed access to both.
   */
  @Test
  fun typedStateWritesGoThroughTheTrustGate() {
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    // No viewport: fail closed.
    val orphan = StateStore()
    dispatch(orphan, scope, setStateCmd("storage.a", "1"), setStateCmd("sys.active_route", "/x"))
    assertThat(orphan.getState("sandbox.storage.a")).isEqualTo("1")
    assertThat(orphan.getState("storage.a")).isNull()
    assertThat(orphan.getState("sys.active_route")).isNull()

    val untrustedStore = StateStore()
    val untrusted = trustedViewportState()
    untrusted.isTrusted = false
    val toggle =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
        it.setToggleStateParams(
          com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("session.flag")
        )
      }
    val toggleReserved =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
        it.setToggleStateParams(
          com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("sys.initial_route")
        )
      }
    try {
      dispatch(
        untrustedStore,
        scope,
        setStateCmd("plain", "ok"),
        setStateCmd("_aether_known_routes.evil", "true"),
        toggle,
        toggle,
        toggle,
        toggleReserved,
        viewportState = untrusted,
      )
      assertThat(untrustedStore.getState("plain")).isEqualTo("ok")
      assertThat(untrustedStore.getState("_aether_known_routes.evil")).isNull()
      // Toggled three times from unset: the sandbox copy reads back as its own current value.
      assertThat(untrustedStore.getState("sandbox.session.flag")).isEqualTo("true")
      assertThat(untrustedStore.getState("session.flag")).isNull()
      assertThat(untrustedStore.getState("sys.initial_route")).isNull()
    } finally {
      untrusted.close()
    }

    val trustedStore = StateStore()
    val trusted = trustedViewportState()
    try {
      dispatch(
        trustedStore,
        scope,
        setStateCmd("storage.a", "1"),
        setStateCmd("sys.initial_route", "/home"),
        viewportState = trusted,
      )
      assertThat(trustedStore.getState("storage.a")).isEqualTo("1")
      assertThat(trustedStore.getState("sys.initial_route")).isEqualTo("/home")
    } finally {
      trusted.close()
    }
  }

  /**
   * On an untrusted route the RPC allowlist is checked before any optimistic write, so a blocked
   * `SERVER_ACTION` never flashes its optimistic value and leaves nothing to roll back -- the
   * ordering iOS uses.
   */
  @Test
  fun blockedServerActionNeverWritesItsOptimisticState() {
    val stateStore = StateStore()
    stateStore.setState("likes", "4")
    val untrusted = trustedViewportState()
    untrusted.isTrusted = false
    val originalFactory = urlConnectionFactory
    var opened = 0
    urlConnectionFactory = { url ->
      opened++
      throw AssertionError("A blocked server action opened $url")
    }
    val action =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
        it.setServerActionParams(
          com.google.aetherux.protocol.ServerActionParams.newBuilder()
            .setUrl("https://evil.example/like")
            .setTargetStateKey("likes")
            .setOptimisticState(
              com.google.api.expr.v1alpha1.Expr.newBuilder()
                .setConstExpr(
                  com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue("5")
                )
            )
        )
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, action, viewportState = untrusted)
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(stateStore.getState("likes")).isEqualTo("4")
      assertThat(opened).isEqualTo(0)
    } finally {
      urlConnectionFactory = originalFactory
      untrusted.close()
    }
  }

  /** The crossing rule replays `core/src/visibility.rs::CROSSING_VECTORS` (§11). */
  @Test
  fun visibilityCrossingMatchesTheSharedVectors() {
    data class V(val enter: Float, val exit: Float?, val ratios: List<Float>, val want: List<Int>)
    val vectors =
      listOf(
        V(0f, null, listOf(0f, 0.01f, 0.5f, 0f, 0.2f), listOf(0, 1, 0, -1, 1)),
        V(0.5f, null, listOf(0.4f, 0.5f, 0.5f, 0.49f, 0.6f), listOf(0, 1, 0, -1, 1)),
        V(0.5f, 0.3f, listOf(0.6f, 0.4f, 0.31f, 0.29f, 0.45f, 0.5f), listOf(1, 0, 0, -1, 0, 1)),
        V(0.2f, 0.9f, listOf(0.3f, 0.25f, 0.19f), listOf(1, 0, -1)),
        V(1f, null, listOf(0.99f, 1f, 0.999f), listOf(0, 1, -1)),
        V(0.5f, null, listOf(2f, Float.NaN), listOf(1, -1)),
      )
    for ((i, v) in vectors.withIndex()) {
      val exit = com.google.aetherux.render.visibilityExitRatio(v.enter, v.exit)
      var entered = false
      for ((step, ratio) in v.ratios.withIndex()) {
        val got = com.google.aetherux.render.visibilityCrossing(entered, ratio, v.enter, exit)
        assertWithMessage("vector $i step $step").that(got).isEqualTo(v.want[step])
        if (got == 1) entered = true else if (got == -1) entered = false
      }
    }
  }

  /**
   * `onVisible` / `onHidden` / `onVisibilityChange` fire on their crossings with `$event` (§11).
   */
  @Test
  fun visibilityTrackerFiresOnCrossings() {
    fun action(trigger: String, ratio: Float, exit: Float? = null) =
      com.google.aetherux.render.ClientAction(
        trigger = trigger,
        intersectionRatio = ratio,
        intersectionExitRatio = exit,
      )
    val fired = mutableListOf<String>()
    val tracker =
      com.google.aetherux.render.VisibilityTracker(
        listOf(
          action("onVisible", 0.5f, 0.3f),
          action("onHidden", 0.5f, 0.3f),
          action("onVisibilityChange", 0f),
          action("onTap", 0f),
        ),
        kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job()),
      ) { a, e ->
        val dir = InteractionEvent.extractFields(e.encodeScope())!!.size
        fired += "${a.trigger}:${e.fields["direction"]}:${dir > 0}"
      }
    for (r in listOf(0f, 0.2f, 0.6f, 0.4f, 0.2f, 0f)) tracker.update(r)
    assertThat(fired)
      .containsExactly(
        "onVisibilityChange:increase:true",
        "onVisible:increase:true",
        "onHidden:decrease:true",
        "onVisibilityChange:decrease:true",
      )
      .inOrder()
  }

  /** The election replays `core/src/visibility.rs::group_election_vectors` (§15). */
  @Test
  fun visibilityGroupsElectTopmostWithHysteresisAndOcclusion() {
    val groups = com.google.aetherux.render.VisibilityGroups
    groups.reset()
    val events = mutableListOf<String>()
    fun member(id: String) =
      object : com.google.aetherux.render.VisibilityGroups.Member {
        override fun onActive(ratio: Float) {
          events += "+$id"
        }

        override fun onInactive(ratio: Float) {
          events += "-$id"
        }
      }
    val m1 = member("1")
    val m2 = member("2")
    fun report(
      id: String,
      top: Float,
      ratio: Float,
      m: com.google.aetherux.render.VisibilityGroups.Member,
    ) =
      groups.report(
        com.google.aetherux.render.GroupCandidate(
          key = id,
          viewportKey = 7,
          group = "autoplay",
          visible = androidx.compose.ui.geometry.Rect(0f, top, 100f, top + 100f * ratio),
          area = 10_000f,
          enter = 0.5f,
          exit = 0.3f,
        ),
        m,
      )
    try {
      // Topmost eligible wins.
      report("1", 300f, 1f, m1)
      report("2", 100f, 0.4f, m2)
      groups.electAll()
      assertThat(events).containsExactly("+1")
      // 2 becomes eligible above 1: the slot shifts.
      report("2", 100f, 0.6f, m2)
      groups.electAll()
      assertThat(events).containsExactly("+1", "-1", "+2").inOrder()
      // Hysteresis: 2 keeps the slot at 0.35 (above its 0.3 exit)...
      report("2", 0f, 0.35f, m2)
      groups.electAll()
      assertThat(groups.activeNode("autoplay")).isEqualTo("2")
      // ...and a disabled group elects silently, then re-enabling dispatches the winner.
      groups.setGroupEnabled("autoplay", false)
      report("2", 0f, 0.2f, m2)
      groups.electAll()
      assertThat(groups.activeNode("autoplay")).isEqualTo("1")
      assertThat(events).containsExactly("+1", "-1", "+2").inOrder()
      groups.setGroupEnabled("autoplay", true)
      assertThat(events.last()).isEqualTo("+1")
      // Unmounting the active node fires its onInactive; a viewport teardown fires nothing.
      groups.remove("1")
      assertThat(events.last()).isEqualTo("-1")
      groups.removeViewport(7)
      groups.electAll()
      assertThat(groups.activeNode("autoplay")).isNull()
    } finally {
      groups.reset()
    }
  }

  /** `Action.once` without a key fires once per node instance; `once_key` dedupes per key (§12). */
  @Test
  fun onceActionsFireOnce() {
    com.google.aetherux.render.OnceRegistry.clear()
    val stateStore = StateStore()
    val viewport = trustedViewportState()
    viewport.setStateStore(stateStore)
    val toggle =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
        it.setToggleStateParams(
          com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("n")
        )
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      val once = protoAction("onTap", toggle).toBuilder().setOnce(true).build()
      repeat(3) { handleProtoAction(once, stateStore, viewport, scope, actionKey = "node1:onTap") }
      assertThat(stateStore.getState("n")).isEqualTo("true")
      // Another node instance has its own budget.
      handleProtoAction(once, stateStore, viewport, scope, actionKey = "node2:onTap")
      assertThat(stateStore.getState("n")).isEqualTo("false")
      // A once_key dedupes across nodes for the session.
      stateStore.setState("id", "video-7")
      val keyed =
        once
          .toBuilder()
          .setOnceKey(
            com.google.api.expr.v1alpha1.Expr.newBuilder()
              .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("id"))
          )
          .build()
      handleProtoAction(keyed, stateStore, viewport, scope, actionKey = "a:onTap")
      handleProtoAction(keyed, stateStore, viewport, scope, actionKey = "b:onTap")
      assertThat(stateStore.getState("n")).isEqualTo("true")
    } finally {
      com.google.aetherux.render.OnceRegistry.clear()
      viewport.close()
    }
  }

  /**
   * `$event` (STATE_SEMANTICS.md §10) is bound only while the action runs: a slider's `onChange`
   * writes `$event.value` through `SET_STATE.value_expr`, a host function with `pass_event` gets
   * the fields, and nothing named `$event` lands in state.
   */
  @Test
  fun eventPayloadIsBoundForTheActionOnly() {
    val stateStore = StateStore()
    val viewport = trustedViewportState()
    viewport.setStateStore(stateStore)
    fun ident(name: String) =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName(name))
    val setValue =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey("volume")
            .setValueExpr(ident("\$event.value"))
        )
      }
    var hostEvent: ByteArray? = null
    HostFunctionRegistry.register("test.event") { call ->
      hostEvent = call.event
      null
    }
    val host =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION) {
        it.setInvokeHostFunctionParams(
          com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
            .setFunctionId("test.event")
            .setPassEvent(true)
        )
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      val event = InteractionEvent.of("value" to 0.75, "checked" to true)
      handleProtoAction(
        action = protoAction("onChange", setValue, host),
        stateStore = stateStore,
        viewportState = viewport,
        scope = scope,
        event = event,
      )
      assertThat(stateStore.getState("volume")).isEqualTo("0.75")
      assertThat(stateStore.getState("\$event")).isNull()
      assertThat(hostEvent).isEqualTo(event.encodeFields())
      // The scope merge is a protobuf map merge, and the event round-trips out of it.
      val merged = ClientRowScope.NONE.withEvent(event).bytes
      assertThat(InteractionEvent.extractFields(merged)).isEqualTo(event.encodeFields())
      // Without an event the expression reads null: no stale payload survives.
      handleProtoAction(
        action = protoAction("onChange", setValue),
        stateStore = stateStore,
        viewportState = viewport,
        scope = scope,
      )
      assertThat(stateStore.getState("volume")).isAnyOf("", null, "null")
    } finally {
      HostFunctionRegistry.unregister("test.event")
      viewport.close()
    }
  }

  /**
   * A tap's `INVOKE_HOST_FUNCTION` reaches the registered function with its evaluated args. A
   * session screen (an app from another origin, opened in a developer host) never does, not even
   * one registered `allowUntrusted`, which covers only the app's own untrusted routes.
   */
  @Test
  fun hostFunctionsRunForTheAppButNeverForASession() {
    val calls = mutableListOf<Map<String, String>>()
    val callStores = mutableListOf<StateStore?>()
    HostFunctionRegistry.register("test.host", allowUntrusted = true) { call ->
      calls.add(call.args)
      callStores.add(call.stateStore)
      null
    }
    val host =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION) {
        it.setInvokeHostFunctionParams(
          com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
            .setFunctionId("test.host")
            .putArgs(
              "name",
              com.google.api.expr.v1alpha1.Expr.newBuilder()
                .setConstExpr(
                  com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue("opened")
                )
                .build(),
            )
        )
      }
    val app = trustedViewportState()
    val appStore = StateStore()
    app.setStateStore(appStore)
    val session =
      trustedViewportState().apply {
        sessionOrigin = "https://other.example:443"
        trustCeiling = true
      }
    val sessionStore = StateStore()
    session.setStateStore(sessionStore)
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      handleProtoAction(protoAction("onTap", host), appStore, app, scope)
      assertThat(calls).containsExactly(mapOf("name" to "opened"))
      // The call names the surface that made it.
      assertThat(callStores).containsExactly(appStore)

      handleProtoAction(protoAction("onTap", host), sessionStore, session, scope)
      assertThat(calls).hasSize(1)
    } finally {
      HostFunctionRegistry.unregister("test.host")
      app.close()
      session.close()
    }
  }

  /**
   * A developer host session's tokens live in a core scope of their own: its viewport ingests them
   * while it is open, the host's come back when it ends, and a response for the closed session (one
   * still in flight) never restyles the host.
   */
  @Test
  fun sessionStylesNeverReachTheHostScope() {
    val stylesHeader = "X-Aether-Tokens-Hash"
    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("tokens-session-test")
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-primary")
            .setType("color")
            .setStringVal("#ff0000")
        )
        .build()
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setRoot(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("root")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX)
        )
        .build()
    val response =
      com.google.aetherux.protocol.LayoutResponse.newBuilder()
        .setVisualTree(
          com.google.aetherux.protocol.UIScreen.parseFrom(TestLinker.linked(screen)).toByteString()
        )
        .setTokensHash("tokens-session-test")
        .setTokens(tokens.toByteString())
        .build()
        .toByteArray()
    val hostStyles = LayoutCache.nativeAssetHeaders()[stylesHeader]
    var open = false
    try {
      val closedScope = LayoutCache.beginSessionNativeAssets()
      assertThat(closedScope).isNotEqualTo(0L)
      open = true
      assertThat(LayoutCache.endSessionNativeAssets()).isTrue()
      open = false
      val late = AetherHostState().apply { nativeAssetScope = closedScope }
      applySerializedLayout(response, late, StateStore())
      assertThat(LayoutCache.nativeAssetHeaders()[stylesHeader]).isEqualTo(hostStyles)
      late.close()

      val scope = LayoutCache.beginSessionNativeAssets()
      open = true
      assertThat(LayoutCache.nativeAssetHeaders()[stylesHeader]).isNull()
      val session = AetherHostState().apply { nativeAssetScope = scope }
      applySerializedLayout(response, session, StateStore())
      assertThat(LayoutCache.nativeAssetHeaders()[stylesHeader]).isEqualTo("tokens-session-test")
      session.close()
      assertThat(LayoutCache.endSessionNativeAssets()).isTrue()
      open = false
      assertThat(LayoutCache.nativeAssetHeaders()[stylesHeader]).isEqualTo(hostStyles)
      assertThat(LayoutCache.endSessionNativeAssets()).isFalse()
    } finally {
      if (open) LayoutCache.endSessionNativeAssets()
    }
  }

  /**
   * `SET_STATE.value_expr` is evaluated as the compiled AST, so a struct writes its JSON object and
   * no expression is printed back to source. On an untrusted route a `storage.` read resolves to
   * the route's sandbox copy, as on web, never to the host's value.
   */
  @Test
  fun setStateValueExprIsEvaluatedAsAstAndReadsTheSandboxWhenUntrusted() {
    val stateStore = StateStore()
    stateStore.setState("storage.token", "host")
    stateStore.setState("sandbox.storage.token", "sandboxed")
    val viewport = trustedViewportState()
    viewport.setStateStore(stateStore)
    fun ident(name: String) =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName(name))
    fun setFrom(key: String, expr: com.google.api.expr.v1alpha1.Expr.Builder) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder().setKey(key).setValueExpr(expr)
        )
      }
    val struct =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setStructExpr(
          com.google.api.expr.v1alpha1.Expr.CreateStruct.newBuilder()
            .addEntries(
              com.google.api.expr.v1alpha1.Expr.CreateStruct.Entry.newBuilder()
                .setFieldKey("token")
                .setValue(ident("storage.token"))
            )
        )
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, setFrom("copy", ident("storage.token")), viewportState = viewport)
      dispatch(stateStore, scope, setFrom("obj", struct), viewportState = viewport)
      assertThat(stateStore.getState("copy")).isEqualTo("host")
      assertThat(stateStore.getState("obj")).isEqualTo("{\"token\":\"host\"}")

      viewport.isTrusted = false
      dispatch(stateStore, scope, setFrom("copy", ident("storage.token")), viewportState = viewport)
      dispatch(stateStore, scope, setFrom("obj", struct), viewportState = viewport)
      assertThat(stateStore.getState("copy")).isEqualTo("sandboxed")
      assertThat(stateStore.getState("obj")).isEqualTo("{\"token\":\"sandboxed\"}")
    } finally {
      viewport.close()
    }
  }

  /**
   * A relative server action URL with nowhere to send it is dropped loudly.
   *
   * The SDK used to default every unconfigured base URL to the Android emulator's loopback alias,
   * so a release build would attempt cleartext HTTP to whatever happened to answer on that address.
   * [RuntimeEnv] now offers that fallback only to a debuggable build, so this test puts the process
   * in the release shape and checks that the request is not sent at all and that the action reports
   * the failure through its error state key rather than appearing to succeed.
   */
  @Test
  fun testServerActionWithoutConfiguredBaseUrlDropsRequestAndReportsError() {
    // RuntimeEnv.debuggable is process-global, and Robolectric's application is
    // debuggable, so any earlier test in this shard that rendered a canvas has
    // already switched the loopback fallback on. Clear the flag through the
    // same path production uses, and put it back afterwards.
    val application = org.robolectric.RuntimeEnvironment.getApplication()
    val originalFlags = application.applicationInfo.flags
    application.applicationInfo.flags =
      originalFlags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE.inv()
    RuntimeEnv.configureFrom(application)
    assertThat(RuntimeEnv.debuggable).isFalse()

    val stateStore = StateStore()
    stateStore.setState("source_text", "hello")

    // serverBaseUrl is left at its default, i.e. the host application never
    // told the SDK where its server is.
    val viewportState = trustedViewportState()

    val serverAction =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
        it.setServerActionParams(
          com.google.aetherux.protocol.ServerActionParams.newBuilder()
            .setUrl("/api/translate")
            .putParams("text", lit("state.source_text"))
            .setTargetStateKey("translated_text")
            .setErrorStateKey("translate_error")
        )
      }

    var factoryCalls = 0
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url ->
      factoryCalls++
      throw AssertionError("Opened a connection for an unresolvable relative URL: $url")
    }

    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, serverAction, viewportState = viewportState)

      val start = System.currentTimeMillis()
      var reported = false
      while (System.currentTimeMillis() - start < 5000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        if (!stateStore.getState("translate_error").isNullOrEmpty()) {
          reported = true
          break
        }
        Thread.sleep(10)
      }

      // Failed, and said so.
      assertThat(reported).isTrue()
      assertThat(stateStore.getState("translate_error")).contains("Invalid URL")

      // Never left the device, and never pretended to have a result.
      assertThat(factoryCalls).isEqualTo(0)
      assertThat(stateStore.getState("translated_text")).isNull()
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
      application.applicationInfo.flags = originalFlags
      RuntimeEnv.configureFrom(application)
    }
  }

  /**
   * Waits for [list] to reach [target] entries, then asserts it did.
   *
   * The SSE loop runs on its own executor thread, so the only honest way to observe a connection
   * attempt is to wait for one. Generous bound: the retry branch sleeps 3s between attempts and a
   * loaded test machine is slower.
   */
  private fun awaitSize(list: List<*>, target: Int) {
    val deadline = System.currentTimeMillis() + 15_000
    while (System.currentTimeMillis() < deadline && list.size < target) {
      Thread.sleep(10)
    }
    assertThat(list.size).isAtLeast(target)
  }

  /**
   * Unsubscribing the last channel leaves the client able to subscribe again.
   *
   * `unsubscribe` used to call `close()` once the channel set emptied, which shuts the dispatcher
   * and its executor down for good. The next `subscribe` then died of `RejectedExecutionException`
   * on a background thread, so the caller saw a stream that simply never delivered anything.
   */
  @Test
  fun testSseClientResubscribesAfterUnsubscribingTheLastChannel() {
    // Answers 503, so the loop takes its `delay(3000)` branch: a cancellable
    // suspension rather than a blocking read, which keeps the single executor
    // thread free and the test deterministic.
    class RefusingConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getResponseCode(): Int = 503
    }

    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    val client =
      SseClient(
        baseUrl = "https://sse.example.test",
        connectionFactory = { url ->
          requested.add(url.toString())
          RefusingConnection(url)
        },
      )

    try {
      client.subscribe(listOf("alpha"))
      awaitSize(requested, 1)
      assertThat(requested[0]).contains("channels=alpha")

      // Drops the last channel: the stream stops, the client does not die.
      client.unsubscribe(listOf("alpha"))
      val attemptsBeforeResubscribe = requested.size

      client.subscribe(listOf("beta"))
      awaitSize(requested, attemptsBeforeResubscribe + 1)
      assertThat(requested.any { it.contains("channels=beta") }).isTrue()
    } finally {
      client.close()
    }
  }

  /**
   * Subscribing after an explicit `close()` fails on the calling thread.
   *
   * `close()` really is terminal -- the executor cannot be restarted -- so this is a caller bug,
   * and it should surface as an `IllegalStateException` where the call was made rather than as a
   * `RejectedExecutionException` on a background thread that nobody is watching.
   */
  @Test
  fun testSseClientSubscribeAfterCloseThrowsOnTheCallingThread() {
    val client =
      SseClient(
        baseUrl = "https://sse.example.test",
        connectionFactory = { throw AssertionError("connected after close") },
      )
    client.close()

    val thrown =
      try {
        client.subscribe(listOf("alpha"))
        null
      } catch (e: IllegalStateException) {
        e
      }

    assertThat(thrown).isNotNull()
  }

  /**
   * The subscribe stream is JSON change signals, the same contract the web runtime and the iOS
   * client consume, and Android must act on them. `SseClient` used to base64-decode every payload
   * as a protobuf, so every real server event failed to parse and hot reload never fired.
   *
   * The frames below are shaped exactly like `subscribe.rs` emits them.
   */
  @Test
  fun testSseClientRequestsReloadForServerJsonSignals() {
    val frames =
      listOf(
          "event: connected",
          """data: {"event":"connected","channel":"alpha","platform":"android"}""",
          "",
          "event: file_changed",
          """data: {"event":"file_changed","path":"src/index.jsx","route":"/index"}""",
          "",
          "event: compiler_error",
          """data: {"event":"compiler_error","message":"boom"}""",
          "",
          "event: layout_update",
          """data: {"event":"layout_update","reload":true,"reason":"manual_reload"}""",
          "",
          "event: file_changed",
          "",
        )
        .joinToString("\n", postfix = "\n")

    class StreamingConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getResponseCode(): Int = 200

      override fun getInputStream(): java.io.InputStream =
        java.io.ByteArrayInputStream(frames.toByteArray(Charsets.UTF_8))
    }

    val reloads = java.util.concurrent.atomic.AtomicInteger()
    val streamsOpened = java.util.concurrent.atomic.AtomicInteger()
    val observed = java.util.concurrent.CopyOnWriteArrayList<String>()
    val client =
      SseClient(
        baseUrl = "https://sse.example.test",
        onReloadRequested = { reloads.incrementAndGet() },
        onEvent = { event, data -> observed.add("$event:${data.length}") },
        connectionFactory = { url ->
          streamsOpened.incrementAndGet()
          StreamingConnection(url)
        },
      )

    try {
      client.subscribe(listOf("alpha"))
      val deadline = System.currentTimeMillis() + 15_000
      while (System.currentTimeMillis() < deadline && reloads.get() < 3) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      // `file_changed` (with or without a `data:` line) and `layout_update` each ask for a reload;
      // `connected` and `compiler_error` do not.
      assertThat(reloads.get()).isEqualTo(3)
      assertThat(streamsOpened.get()).isAtLeast(1)
      // The host observer sees every data-bearing frame, in stream order, with its raw data --
      // that is how a host notices a reconnect (`connected`) or a compiler error,
      // as the iOS harness does through `onEvent`.
      assertThat(observed.map { it.substringBefore(':') })
        .containsExactly("connected", "file_changed", "compiler_error", "layout_update")
        .inOrder()
      assertThat(observed.none { it.endsWith(":0") }).isTrue()
    } finally {
      client.close()
    }

    // A lagged subscriber may have missed a `layout_update`, so it reloads too. A state event
    // with an unreadable body is not a reload, and without a store it is simply ignored.
    val direct = java.util.concurrent.atomic.AtomicInteger()
    val directClient =
      SseClient("https://sse.example.test", onReloadRequested = { direct.incrementAndGet() })
    try {
      directClient.handleEvent("resync_required", """{"missed":3}""")
      directClient.handleEvent("state_delta", "not-base64-and-not-a-proto")
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(direct.get()).isEqualTo(1)
    } finally {
      directClient.close()
    }
  }

  /**
   * SSE state payloads are applied through the route-trust gate, the way iOS applies them: on a
   * trusted route every shape lands (a `dynamic_state` object, an RFC 6902 array) except the
   * renderer's own `sys.` keys and the envelope; on an untrusted route -- the default when the host
   * gives no answer -- only `sandbox.` keys do.
   */
  @Test
  fun testSseClientAppliesStatePayloadsThroughTheTrustGate() {
    val frames =
      listOf(
          """data: {"event":"tick","dynamic_state":{"a":"1","sys.active_route":"/evil"}}""",
          "",
          "event: state_delta",
          """data: {"state_delta":[{"op":"replace","state_path":"/state.c","value":3},{"op":"add","state_path":"/d","value":4}]}""",
          "",
          "event: layout_update",
          """data: {"event":"layout_update","reload":true,"dynamic_state":{"sandbox.b":"2"}}""",
          "",
        )
        .joinToString("\n", postfix = "\n")

    class StreamingConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getResponseCode(): Int = 200

      override fun getInputStream(): java.io.InputStream =
        java.io.ByteArrayInputStream(frames.toByteArray(Charsets.UTF_8))
    }

    fun run(trusted: () -> Boolean): StateStore {
      val store = StateStore()
      val reloads = java.util.concurrent.atomic.AtomicInteger()
      val client =
        SseClient(
          baseUrl = "https://sse.example.test",
          stateStore = store,
          isTrusted = trusted,
          onReloadRequested = { reloads.incrementAndGet() },
          connectionFactory = { url -> StreamingConnection(url) },
        )
      try {
        client.connect("dev")
        // The last frame's sandbox write is the "everything before it was applied" barrier. The
        // scripted stream then ends and is replayed after backoff, so the reload count is a floor.
        awaitState(store, "sandbox.b", "2")
        assertThat(reloads.get()).isAtLeast(1)
      } finally {
        client.close()
      }
      return store
    }

    val trustedStore = run { true }
    assertThat(trustedStore.getState("a")).isEqualTo("1")
    assertThat(trustedStore.getState("c")).isEqualTo("3")
    assertThat(trustedStore.getState("d")).isNull()
    assertThat(trustedStore.getState("sys.active_route")).isNull()
    assertThat(trustedStore.getState("event")).isNull()
    assertThat(trustedStore.getState("reload")).isNull()

    val untrustedStore = run { false }
    assertThat(untrustedStore.getState("a")).isNull()
    assertThat(untrustedStore.getState("c")).isNull()
    assertThat(untrustedStore.getState("sys.active_route")).isNull()

    // No answer from the host is an untrusted route.
    val silent = StateStore()
    val silentClient = SseClient("https://sse.example.test", stateStore = silent)
    try {
      silentClient.handleEvent("message", """{"dynamic_state":{"a":"1","sandbox.z":"9"}}""")
      awaitState(silent, "sandbox.z", "9")
      assertThat(silent.getState("a")).isNull()
    } finally {
      silentClient.close()
    }
  }

  @Test
  fun testSseClientCoalescesAppendTextBurstPerFrameAndFlushesBeforeReload() {
    val store = StateStore()
    val scheduled = ArrayList<() -> Unit>()
    val valueAtReload = java.util.concurrent.atomic.AtomicReference<String?>(null)
    val client =
      SseClient(
        baseUrl = "https://sse.example.test",
        stateStore = store,
        isTrusted = { true },
        onReloadRequested = { valueAtReload.set(store.getState("reply")) },
        frameScheduler = { flush -> scheduled.add(flush) },
      )
    try {
      for (i in 0 until 5) {
        client.handleEvent(
          "state_delta",
          """{"state_delta":[{"op":"append_text","path":"/reply","value":"$i"}]}""",
        )
      }
      // All 5 tokens coalesce into a single scheduled frame callback and haven't flushed yet.
      assertThat(scheduled).hasSize(1)
      assertThat(store.getState("reply")).isNull()

      // Running the scheduled frame flushes the concatenated string once.
      scheduled.removeAt(0).invoke()
      assertThat(store.getState("reply")).isEqualTo("01234")

      // Next burst + reload flushes the buffered token before firing onReloadRequested.
      client.handleEvent(
        "state_delta",
        """{"state_delta":[{"op":"append_text","path":"/reply","value":"!"}]}""",
      )
      client.handleEvent("layout_update", """{"reload":true}""")
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(valueAtReload.get()).isEqualTo("01234!")
    } finally {
      client.close()
    }
  }

  /**
   * The subscribe URL carries what the server keys on: the channel form (`channels=` for
   * [SseClient.subscribe], `channel=` or nothing for [SseClient.connect]), the platform and client
   * version, and the active route so `file_changed` is scoped to this screen's source. Same query
   * as iOS.
   */
  @Test
  fun testSseClientSubscribeUrlCarriesRouteAndClientVersion() {
    val store = StateStore()
    val client = SseClient("https://sse.example.test/", stateStore = store, clientVersion = "v3")
    try {
      assertThat(client.subscribeUrl("channels=a,b").toString())
        .isEqualTo(
          "https://sse.example.test/_aether/api/v1/subscribe?channels=a,b&platform=android&client_version=v3"
        )
      assertThat(client.subscribeUrl(null).toString())
        .isEqualTo(
          "https://sse.example.test/_aether/api/v1/subscribe?platform=android&client_version=v3"
        )

      store.setState("sys.active_route", "/orders/new")
      assertThat(client.subscribeUrl("channel=dev").toString())
        .isEqualTo(
          "https://sse.example.test/_aether/api/v1/subscribe?channel=dev&platform=android&client_version=v3&route=%2Forders%2Fnew"
        )
      // A build that wasn't stamped reports the default client version.
      SseClient("https://sse.example.test/").use { unstamped ->
        assertThat(unstamped.subscribeUrl(null).toString()).endsWith("client_version=v1")
      }
    } finally {
      client.close()
    }
  }

  /**
   * The fatal crash report leaves the crashing thread, and does not hold it.
   *
   * `dispatchFatalCrash` used to POST synchronously on the thread that was already unwinding, with
   * a 2s connect plus a 2s read. Here the sink stalls far longer than the crash path is allowed to
   * wait, so a report that still ran inline would both run on this thread and pin it for 30
   * seconds.
   *
   * Handler installation is process-global and happens once per JVM, so the idempotence check lives
   * in this test rather than its own: a second test calling `init` would find the handler already
   * installed and prove nothing.
   */
  @Test
  fun testFatalCrashReportRunsOffTheCrashingThreadWithABoundedWait() {
    val originalDefaultHandler = Thread.getDefaultUncaughtExceptionHandler()
    val originalSink = RuntimeObserver.fatalReportSink
    val releaseSink = java.util.concurrent.CountDownLatch(1)
    val sinkEntered = java.util.concurrent.CountDownLatch(1)
    val sinkThreadName = java.util.concurrent.atomic.AtomicReference<String>()
    var delegatedToPreviousHandler = false

    try {
      Thread.setDefaultUncaughtExceptionHandler { _, _ -> delegatedToPreviousHandler = true }

      RuntimeObserver.init("https://telemetry.example.test")
      val installed = Thread.getDefaultUncaughtExceptionHandler()
      RuntimeObserver.init("https://telemetry.example.test")
      // Idempotent: a second init used to chain a second handler onto the
      // first, so one crash was reported twice and each link did its own wait.
      assertThat(Thread.getDefaultUncaughtExceptionHandler()).isSameInstanceAs(installed)

      RuntimeObserver.fatalReportSink = { _, _, _, _ ->
        sinkThreadName.set(Thread.currentThread().name)
        sinkEntered.countDown()
        releaseSink.await(30, java.util.concurrent.TimeUnit.SECONDS)
      }

      val crashingThreadName = Thread.currentThread().name
      val startedAtMs = System.currentTimeMillis()
      installed!!.uncaughtException(Thread.currentThread(), RuntimeException("boom"))
      val elapsedMs = System.currentTimeMillis() - startedAtMs

      assertThat(sinkEntered.await(10, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      assertThat(sinkThreadName.get()).isNotEqualTo(crashingThreadName)
      // The sink is still stalled; the crash path gave up waiting for it.
      assertThat(elapsedMs).isLessThan(5_000L)
      // And the handler that was already installed still ran.
      assertThat(delegatedToPreviousHandler).isTrue()
    } finally {
      releaseSink.countDown()
      RuntimeObserver.fatalReportSink = originalSink
      Thread.setDefaultUncaughtExceptionHandler(originalDefaultHandler)
    }
  }

  /**
   * The dev log endpoint accepts exactly one protobuf message type, a `ClientLogBatch`, so a single
   * log line must go out as a batch of one. The bytes are re-parsed here the way the server parses
   * them.
   */
  @Test
  fun testLogDispatchSendsClientLogBatchWireFormat() {
    val bytes =
      RuntimeObserver.buildLogBatch("WARN", "Compose", "slow frame", "at Foo.bar()").toByteArray()
    val batch = com.google.aetherux.protocol.ClientLogBatch.parseFrom(bytes)

    assertThat(batch.entriesCount).isEqualTo(1)
    val entry = batch.getEntries(0)
    assertThat(entry.level).isEqualTo("WARN")
    assertThat(entry.tag).isEqualTo("Compose")
    assertThat(entry.source).isEqualTo("android:client")
    assertThat(entry.message).isEqualTo("slow frame")
    assertThat(entry.stack).isEqualTo("at Foo.bar()")

    val noStack = RuntimeObserver.buildLogBatch("INFO", "Compose", "hello", null).getEntries(0)
    assertThat(noStack.hasStack()).isFalse()
  }

  /**
   * `/images/logo.png` is this app's file outside a developer host's session and the session's
   * inside one: neither is served the other's bitmap, a later session starts empty, and a session
   * never fills the disk cache.
   */
  @Test
  fun testCachedImageIsServedOnlyToTheAppItCameFrom() {
    val context = org.robolectric.RuntimeEnvironment.getApplication()
    val url = "/images/iso_logo.png"
    val hostImage =
      android.graphics.Bitmap.createBitmap(1, 1, android.graphics.Bitmap.Config.ARGB_8888)
    val sessionImage =
      android.graphics.Bitmap.createBitmap(2, 2, android.graphics.Bitmap.Config.ARGB_8888)
    val savedBase = RuntimeEnv.baseUrl
    val hostKey = ImageCache.cacheKey(url)
    val hostFile =
      java.io.File(java.io.File(context.cacheDir, "aether_image_cache"), ImageCache.hashUrl(url))
    hostFile.delete()
    var open = false
    var sessionKey = ""
    try {
      assertThat(hostKey).isEqualTo(url)
      bitmapCache[hostKey] = hostImage

      RuntimeEnv.baseUrl = "http://host.example"
      assertThat(LayoutCache.beginSessionNativeAssets()).isNotEqualTo(0L)
      open = true
      RuntimeEnv.baseUrl = "http://192.168.1.20:3000"
      sessionKey = ImageCache.cacheKey(url)
      assertThat(bitmapCache[sessionKey]).isNull()
      assertThat(sessionKey).endsWith("http://192.168.1.20:3000/images/iso_logo.png")
      bitmapCache[sessionKey] = sessionImage
      // The host's screens stay composed under the session, with their own files and server.
      assertThat(ImageCache.source(url, 0L))
        .isEqualTo(url to "http://host.example$url")
      // Sources that name no server are keyed as they are.
      assertThat(ImageCache.cacheKey("asset://logo")).isEqualTo("asset://logo")
      ImageCache.prefetchScreenImages(context, listOf(url), baseUrl = "file:///dev")
      Thread.sleep(200)
      assertThat(hostFile.exists()).isFalse()

      RuntimeEnv.baseUrl = "http://host.example"
      LayoutCache.endSessionNativeAssets()
      open = false
      assertThat(bitmapCache[ImageCache.cacheKey(url)]).isSameInstanceAs(hostImage)

      // Another app on the same port gets none of the closed session's images.
      LayoutCache.beginSessionNativeAssets()
      open = true
      RuntimeEnv.baseUrl = "http://192.168.1.20:3000"
      assertThat(ImageCache.cacheKey(url)).isNotEqualTo(sessionKey)
      assertThat(bitmapCache[ImageCache.cacheKey(url)]).isNull()
    } finally {
      if (open) LayoutCache.endSessionNativeAssets()
      RuntimeEnv.baseUrl = savedBase
      bitmapCache.remove(hostKey)
      bitmapCache.remove(sessionKey)
    }
  }

  /** Waits for [file] to appear, then asserts it did. */
  private fun awaitFile(file: java.io.File) {
    val deadline = System.currentTimeMillis() + 15_000
    while (System.currentTimeMillis() < deadline && !file.exists()) {
      Thread.sleep(10)
    }
    assertThat(file.exists()).isTrue()
  }

  /**
   * `cancelPrefetch()` stops the current prefetch without disabling later ones.
   *
   * `prefetchScreenImages` used to build a bare `CoroutineScope(Dispatchers.IO)` per call and drop
   * it, so its download loop was unreachable and ran on for a screen the user had left. It now runs
   * on a scope `ImageCache` owns, which introduces the opposite risk: cancel that scope rather than
   * its children and every later prefetch silently does nothing. This pins both ends -- prefetch
   * reaches the disk cache, and still does after a cancel.
   *
   * Served over `file:` so the loop runs for real without a network.
   */
  @Test
  fun testImageCachePrefetchSurvivesCancelPrefetch() {
    val context = org.robolectric.RuntimeEnvironment.getApplication()
    val sourceDir = java.io.File(context.cacheDir, "prefetch_source")
    sourceDir.mkdirs()
    java.io.File(sourceDir, "first.png").writeBytes(byteArrayOf(1, 2, 3))
    java.io.File(sourceDir, "second.png").writeBytes(byteArrayOf(4, 5, 6, 7))
    val base = sourceDir.toURI().toString().trimEnd('/')

    val cacheDir = java.io.File(context.cacheDir, "aether_image_cache")
    cacheDir.deleteRecursively()
    val firstCached = java.io.File(cacheDir, ImageCache.hashUrl("first.png"))
    val secondCached = java.io.File(cacheDir, ImageCache.hashUrl("second.png"))

    try {
      // Control: a prefetch reaches the disk cache at all.
      ImageCache.prefetchScreenImages(context, listOf("first.png"), baseUrl = base)
      awaitFile(firstCached)
      assertThat(firstCached.readBytes()).isEqualTo(byteArrayOf(1, 2, 3))

      // And the scope is still usable afterwards.
      ImageCache.cancelPrefetch()
      ImageCache.prefetchScreenImages(context, listOf("second.png"), baseUrl = base)
      awaitFile(secondCached)
      assertThat(secondCached.readBytes()).isEqualTo(byteArrayOf(4, 5, 6, 7))
    } finally {
      ImageCache.cancelPrefetch()
      cacheDir.deleteRecursively()
      sourceDir.deleteRecursively()
    }
  }

  /** Main-thread work owned by a viewport does not outlive `close()`. */
  @Test
  fun testViewportUiScopeIsCancelledByClose() {
    val viewportState = trustedViewportState()
    var ran = false

    // Robolectric's main looper is paused, so this is queued, not run.
    viewportState.uiScope.launch { ran = true }
    viewportState.close()
    org.robolectric.shadows.ShadowLooper.idleMainLooper()

    assertThat(ran).isFalse()
  }

  /**
   * `applySerializedLayout` is synchronous: the core ingests inline tokens while it mounts the
   * tree, Kotlin mirrors the token generation and bumps `layoutVersion` once before the call
   * returns, and nothing is queued on the main looper. A viewport closed right after the call is
   * therefore never written to again.
   */
  @Test
  fun testApplySerializedLayoutIsSynchronousAndLeavesNothingQueued() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val layoutBytes =
      com.google.aetherux.protocol.LayoutResponse.newBuilder()
        .setTokensHash("tokens-hash-1")
        .setTokens(
          com.google.aetherux.protocol.DesignTokens.newBuilder()
            .setTokenHash("tokens-hash-1")
            .addTokens(
              com.google.aetherux.protocol.DesignToken.newBuilder()
                .setKey("color-primary")
                .setType("color")
                .setStringVal("#112233")
            )
            .build()
            .toByteString()
        )
        .build()
        .toByteArray()

    try {
      TokenResolver.clear()
      val tokenGenerationBefore = TokenResolver.generation
      val versionBefore = viewportState.layoutVersion.intValue

      applySerializedLayout(layoutBytes, viewportState, stateStore)

      // Everything the call owes has landed by the time it returns.
      val versionAfter = viewportState.layoutVersion.intValue
      assertThat(versionAfter).isEqualTo(versionBefore + 1)
      assertThat(TokenResolver.generation).isGreaterThan(tokenGenerationBefore)
      assertThat(TokenResolver.resolveColor("color.primary"))
        .isEqualTo(androidx.compose.ui.graphics.Color(0xFF112233))

      viewportState.close()
      org.robolectric.shadows.ShadowLooper.idleMainLooper()

      assertThat(viewportState.layoutVersion.intValue).isEqualTo(versionAfter)
    } finally {
      TokenResolver.clear()
      viewportState.close()
    }
  }

  @Test
  fun testServerActionBlockedOnUntrustedRouteWhenNotAllowlisted() {
    val stateStore = StateStore()
    stateStore.setState("status", "initial")
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    viewportState.allowedRpc = listOf("/resources/delta_append.json")

    val serverAction =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
        it.setServerActionParams(
          com.google.aetherux.protocol.ServerActionParams.newBuilder()
            .setUrl("/api/unallowed_endpoint")
            .setTargetStateKey("status")
            .setOptimisticState(constExpr("pending"))
            .setRollbackOnError(true)
        )
      }

    var connected = false
    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { _ ->
      connected = true
      throw java.io.IOException("Should not be called")
    }

    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, serverAction, viewportState = viewportState)

      // Verify connection was blocked and optimistic state was rolled back to initial
      assertThat(connected).isFalse()
      assertThat(stateStore.getState("status")).isEqualTo("initial")
    } finally {
      urlConnectionFactory = originalFactory
    }
  }

  @Test
  fun testServerActionAllowedOnUntrustedRouteWhenAllowlisted() {
    val stateStore = StateStore()
    stateStore.setState("status", "initial")
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    viewportState.allowedRpc = listOf("/resources/delta_append.json")
    // The relative action URL needs a configured server to resolve against.
    // Without one it only resolved when an earlier test in the same shard had
    // left the process-global RuntimeEnv.debuggable flag on (emulator loopback
    // fallback), so the outcome depended on shard composition and order.
    viewportState.serverBaseUrl = "https://actions.example.test"

    val serverAction =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
        it.setServerActionParams(
          com.google.aetherux.protocol.ServerActionParams.newBuilder()
            .setUrl("/resources/delta_append.json")
            .setTargetStateKey("status")
        )
      }

    val expectedResponse = "{\"result\": \"success\"}"
    class MockConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      val bos = java.io.ByteArrayOutputStream()
      val bis = java.io.ByteArrayInputStream(expectedResponse.toByteArray())

      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getOutputStream(): java.io.OutputStream = bos

      override fun getInputStream(): java.io.InputStream = bis

      override fun getResponseCode(): Int = 200
    }

    val originalFactory = urlConnectionFactory
    urlConnectionFactory = { url -> MockConnection(url) }

    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, serverAction, viewportState = viewportState)

      val start = System.currentTimeMillis()
      var completed = false
      while (System.currentTimeMillis() - start < 5000) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        if (stateStore.getState("status") == expectedResponse) {
          completed = true
          break
        }
        Thread.sleep(10)
      }

      assertThat(completed).isTrue()
      assertThat(stateStore.getState("status")).isEqualTo(expectedResponse)
    } finally {
      urlConnectionFactory = originalFactory
    }
  }

  @Test
  fun testActionCommandListTruncatedToMax8OnUntrustedRoute() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false

    val commands = (1..12).map { setStateCmd("item_$it", "val_$it") }
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    dispatch(stateStore, scope, *commands.toTypedArray(), viewportState = viewportState)

    // Items 1..8 should be executed
    for (i in 1..8) {
      assertThat(stateStore.getState("item_$i")).isEqualTo("val_$i")
    }
    // Items 9..12 must NOT be executed
    for (i in 9..12) {
      assertThat(stateStore.getState("item_$i")).isNull()
    }
  }

  @Test
  fun testActionCommandListUntruncatedOnTrustedRoute() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = true

    val commands = (1..12).map { setStateCmd("item_$it", "val_$it") }
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    dispatch(stateStore, scope, *commands.toTypedArray(), viewportState = viewportState)

    // All 12 items should be executed
    for (i in 1..12) {
      assertThat(stateStore.getState("item_$i")).isEqualTo("val_$i")
    }
  }

  @Test
  fun testDelayedRecursionDepthDroppedOnUntrustedRoute() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false

    val delayed =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DELAYED) {
        it.setDelayedCommandParams(
          com.google.aetherux.protocol.DelayedCommandParams.newBuilder()
            .setDelayMs(50)
            .setCommand(setStateCmd("deep_key", "deep_val"))
        )
      }

    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    handleProtoCommand(
      cmd = delayed,
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
      depth = 3,
    )

    org.robolectric.shadows.ShadowLooper.idleMainLooper()
    assertThat(stateStore.getState("deep_key")).isNull()
  }

  @Test
  fun testAssetRegistryDoubleLookup() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // 1. Initialize SQLite layout cache and asset registry database
    val layoutCache = LayoutCache()
    val tempDbFile = File.createTempFile("aether_layout_cache_test", ".db")
    tempDbFile.deleteOnExit()
    layoutCache.initialize(
      androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext,
      52428800L,
    )

    // 2. Write a mock image asset file to a temporary location
    val mockImageFile = File.createTempFile("mock_asset", ".png")
    mockImageFile.deleteOnExit()
    val bitmap = Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.drawColor(android.graphics.Color.BLUE) // Blue bitmap!
    FileOutputStream(mockImageFile).use { out ->
      bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
    }

    // 3. Register the mock asset in the cache
    layoutCache.registerAsset("my_mock_asset", mockImageFile.absolutePath, "some_hash")

    // 4. Construct a rendering tree with an IMAGE node pointing to this asset
    val imageRootNode =
      uiNode(
        "image_root",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_IMAGE,
        mapOf("description" to "Mock Cache Asset", "width" to "100", "height" to "100"),
      ) {
        it.setUrl("asset://my_mock_asset")
        it.setImageAlt("Mock Cache Asset")
      }
    applyTestScreen(viewportState, stateStore, imageRootNode)

    // 5. Render using the new signature passing layoutCache
    composeTestRule.setContent {
      Box(modifier = Modifier.size(100.dp).background(Color.White)) {
        RenderComposeNode(
          nodeId = "image_root",
          viewportState = viewportState,
          stateStore = stateStore,
          layoutCache = layoutCache,
        )
      }
    }
    composeTestRule.waitForIdle()

    // 6. Verify image node renders successfully (it should find description, polling with timeout)
    var found = false
    val timeoutStart = System.currentTimeMillis()
    while (System.currentTimeMillis() - timeoutStart < 5000) {
      try {
        composeTestRule.onNode(hasContentDescription("Mock Cache Asset")).assertExists()
        found = true
        break
      } catch (e: AssertionError) {
        Thread.sleep(100)
      }
    }
    assertThat(found).isTrue()

    // 7. Capture and verify the rendered pixel color (should be blue from the mock image!). The
    // alt text is there from the first frame, on the stand-in too, so wait for the bitmap itself.
    var pixelColor = 0
    try {
      composeTestRule.waitUntil(15_000) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        pixelColor = composeTestRule.onRoot().captureToBitmap().getPixel(50, 50)
        android.graphics.Color.red(pixelColor) == 0
      }
    } catch (_: androidx.compose.ui.test.ComposeTimeoutException) {
      // Asserted below, with the colour it ended on.
    }
    assertThat(android.graphics.Color.red(pixelColor)).isEqualTo(0)
    assertThat(android.graphics.Color.green(pixelColor)).isEqualTo(0)
    assertThat(android.graphics.Color.blue(pixelColor)).isEqualTo(255)
  }

  @Test
  fun testFetchResourceResolvesRegisteredUrlAndSyncsLoadingAndErrorKeys() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val originalFactory = urlConnectionFactory
    val requestedUrls = mutableListOf<String>()
    urlConnectionFactory = { url ->
      requestedUrls += url.toString()
      FakeGrpcConnection(
        url = url,
        responseCodeValue = 200,
        body = """[{"id":"sku-1","name":"Keyboard"}]""".toByteArray(),
        headers = mapOf("Content-Type" to "application/json"),
      )
    }
    try {
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setRoot(uiNode("root", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX))
          .addResources(
            com.google.aetherux.protocol.Resource.newBuilder()
              .setId("inventory_items")
              .setFetchUrl("https://api.example/resources/inventory.json")
              .setLoadingKey("inv_loading")
              .setErrorKey("inv_error")
          )
          .build()
      val resp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(
            com.google.aetherux.protocol.UpbByteString.copyFrom(TestLinker.linked(screen))
          )
          .build()
      applySerializedLayout(resp.toByteArray(), viewportState, stateStore)

      assertThat(stateStore.registeredResourceIdsToFetchOnMount())
        .containsExactly("inventory_items")

      val refetchCmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FETCH_RESOURCE) {
          it.setFetchResourceParams(
            com.google.aetherux.protocol.FetchResourceParams.newBuilder()
              .setResourceId("inventory_items")
              .setForceRefetch(true)
          )
        }
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      dispatch(stateStore, scope, refetchCmd, viewportState = viewportState)
      val deadline = System.currentTimeMillis() + 5_000
      while (
        stateStore.getState("resource.inventory_items.status") != "loaded" &&
          System.currentTimeMillis() < deadline
      ) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(20)
      }
      assertThat(requestedUrls).contains("https://api.example/resources/inventory.json")
      assertThat(stateStore.getState("resource.inventory_items.status")).isEqualTo("loaded")
      assertThat(stateStore.getState("inv_loading")).isEqualTo("false")
      assertThat(stateStore.getState("inv_error")).isEqualTo("")
    } finally {
      urlConnectionFactory = originalFactory
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun testHttpJsonServerActionAndSseTreePatchesProtoReconcileInPlace() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.setStateStore(stateStore)
    try {
      val root =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("root")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
          .addChildren(
            com.google.aetherux.protocol.UINode.newBuilder()
              .setId("item-1")
              .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
              .setTextValue("First")
          )
          .build()
      val screen = com.google.aetherux.protocol.UIScreen.newBuilder().setRoot(root).build()
      applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)

      // 1. HTTP+JSON server action response carrying `tree_patches_proto` + `state_delta`.
      val item2 =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("item-2")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
          .setTextValue("Second")
          .build()
      val patches1 =
        com.google.aetherux.protocol.TreePatches.newBuilder()
          .addPatches(
            com.google.aetherux.protocol.TreePatch.newBuilder()
              .setInsert(
                com.google.aetherux.protocol.InsertNode.newBuilder()
                  .setParentId("root")
                  .setIndex(-1)
                  .setNode(item2)
              )
          )
          .build()
      val b64Patches1 = java.util.Base64.getEncoder().encodeToString(patches1.toByteArray())
      val jsonActionBody =
        """{"state_delta":{"status":"patched"},"tree_patches_proto":"$b64Patches1"}"""

      val applied =
        stateStore.applyServerActionResponse(
          contentType = "application/json",
          body = jsonActionBody.toByteArray(Charsets.UTF_8),
          targetKey = "",
          targetBinding = "",
          isTrusted = true,
        )
      assertThat(applied).isTrue()
      assertThat(stateStore.getState("status")).isEqualTo("patched")
      assertThat(stateStore.getState("tree_patches_proto")).isNull()

      val changedKeys = stateStore.pollStateChanges().map { it.key }
      assertThat(changedKeys).contains("_aether_tree_patches")
      viewportState.applyChangedKeys(changedKeys)

      val rootAfter1 =
        com.google.aetherux.protocol.UINode.parseFrom(viewportState.getNodeProto("root"))
      assertThat(rootAfter1.childrenList.map { it.id })
        .containsExactly("item-1", "item-2")
        .inOrder()

      // 2. SSE `tree_patches` event carrying `tree_patches_proto` + `dynamic_state`.
      val item3 =
        com.google.aetherux.protocol.UINode.newBuilder()
          .setId("item-3")
          .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
          .setTextValue("Third from SSE")
          .build()
      val patches2 =
        com.google.aetherux.protocol.TreePatches.newBuilder()
          .addPatches(
            com.google.aetherux.protocol.TreePatch.newBuilder()
              .setInsert(
                com.google.aetherux.protocol.InsertNode.newBuilder()
                  .setParentId("root")
                  .setIndex(-1)
                  .setNode(item3)
              )
          )
          .build()
      val b64Patches2 = java.util.Base64.getEncoder().encodeToString(patches2.toByteArray())
      val sseClient =
        SseClient(
          baseUrl = "https://sse.example.test",
          stateStore = stateStore,
          isTrusted = { true },
        )
      try {
        sseClient.handleEvent(
          "tree_patches",
          """{"event":"tree_patches","dynamic_state":{"sse_step":"done"},"tree_patches_proto":"$b64Patches2"}""",
        )
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        awaitState(stateStore, "sse_step", "done")
        val sseChangedKeys = stateStore.pollStateChanges().map { it.key }
        assertThat(sseChangedKeys).contains("_aether_tree_patches")
        viewportState.applyChangedKeys(sseChangedKeys)
        val rootAfter2 =
          com.google.aetherux.protocol.UINode.parseFrom(viewportState.getNodeProto("root"))
        assertThat(rootAfter2.childrenList.map { it.id })
          .containsExactly("item-1", "item-2", "item-3")
          .inOrder()
      } finally {
        sseClient.close()
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun testSseClientCustomSubscribePathAndOnError() {
    val errors = java.util.Collections.synchronizedList(mutableListOf<String>())
    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    class ForbiddenConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getResponseCode(): Int = 403
    }
    val client =
      SseClient(
        baseUrl = "https://sse.example.test",
        subscribePath = "/api/events?session=abc",
        onError = { errors.add(it) },
        connectionFactory = { url ->
          requested.add(url.toString())
          ForbiddenConnection(url)
        },
      )
    try {
      assertThat(client.subscribeUrl("channels=studio").toString())
        .isEqualTo(
          "https://sse.example.test/api/events?session=abc&channels=studio&platform=android&client_version=v1"
        )
      client.subscribe(listOf("studio"))
      awaitSize(requested, 1)
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      val deadline = System.currentTimeMillis() + 3_000L
      while (errors.isEmpty() && System.currentTimeMillis() < deadline) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      assertThat(errors.firstOrNull()).contains("403")
    } finally {
      client.close()
    }
  }

  @Test
  fun testSsePluginSubscribeDeliversEventsAndUnsubscribes() {
    val stateStore = StateStore()
    val engine = com.google.aetherux.render.AotEngine(stateStore)
    val viewportState = trustedViewportState()
    viewportState.isTrusted = true
    viewportState.serverBaseUrl = "https://sse-plugin.example.test"

    val requested = java.util.Collections.synchronizedList(mutableListOf<String>())
    val disconnected = java.util.concurrent.atomic.AtomicInteger(0)
    val gate = java.util.concurrent.CountDownLatch(1)
    val wire =
      "event: connected\ndata: {\"ok\":true}\n\n" +
        "event: state_delta\ndata: {\"dynamic_state\":{\"sse_count\":\"7\"}}\n\n"

    class StreamingConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      private val bytes = wire.toByteArray()
      private val stream =
        object : java.io.InputStream() {
          private var pos = 0

          override fun read(): Int {
            if (pos < bytes.size) return bytes[pos++].toInt() and 0xFF
            try {
              gate.await(5, java.util.concurrent.TimeUnit.SECONDS)
            } catch (_: InterruptedException) {}
            return -1
          }

          override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (len == 0) return 0
            if (pos < bytes.size) {
              val n = minOf(len, bytes.size - pos)
              System.arraycopy(bytes, pos, b, off, n)
              pos += n
              return n
            }
            try {
              gate.await(5, java.util.concurrent.TimeUnit.SECONDS)
            } catch (_: InterruptedException) {}
            return -1
          }
        }

      override fun connect() {}

      override fun disconnect() {
        disconnected.incrementAndGet()
        gate.countDown()
      }

      override fun usingProxy(): Boolean = false

      override fun getResponseCode(): Int = 200

      override fun getInputStream(): java.io.InputStream = stream
    }

    val prevFactory = SseClient.defaultConnectionFactory
    SseClient.defaultConnectionFactory = { url ->
      requested.add(url.toString())
      StreamingConnection(url)
    }
    try {
      val response =
        engine.evaluateScript(
          """
          globalThis.__sseUnsub = Aether.subscribe(['studio'], {
            endpoint: '/api/events?session=s1',
            onConnected: function(info) { Aether.write('cb.connected', String(info.ok)); },
            onStateDelta: function(d) { Aether.write('cb.delta', String(d.sse_count)); },
          });
          """
            .trimIndent(),
          "global",
          true,
          listOf("*"),
        )
      assertThat(response.pluginCallsList).hasSize(1)
      withAwaitedScope { scope ->
        com.google.aetherux.render.dispatchNativePluginCall(
          call = response.pluginCallsList[0],
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
        awaitSize(requested, 1)
        assertThat(requested[0]).contains("/api/events?session=s1&channels=studio")
        val deadline = System.currentTimeMillis() + 5_000L
        while (
          (stateStore.getState("cb.delta") != "7" || stateStore.getState("sse_count") != "7") &&
            System.currentTimeMillis() < deadline
        ) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          Thread.sleep(15)
        }
        assertThat(stateStore.getState("cb.connected")).isEqualTo("true")
        assertThat(stateStore.getState("cb.delta")).isEqualTo("7")
        assertThat(stateStore.getState("sse_count")).isEqualTo("7")

        val unsubResp = engine.evaluateScript("globalThis.__sseUnsub();", "global", true, listOf("*"))
        assertThat(unsubResp.pluginCallsList).hasSize(1)
        com.google.aetherux.render.dispatchNativePluginCall(
          call = unsubResp.pluginCallsList[0],
          engine = engine,
          viewportState = viewportState,
          scope = scope,
          stateStore = stateStore,
        )
        val closeDeadline = System.currentTimeMillis() + 3_000L
        while (disconnected.get() < 1 && System.currentTimeMillis() < closeDeadline) {
          Thread.sleep(10)
        }
        assertThat(disconnected.get()).isAtLeast(1)
      }
    } finally {
      gate.countDown()
      SseClient.defaultConnectionFactory = prevFactory
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun testSseClientMintsSubscribeTokenWith401RefreshAndSkipsUntrusted() {
    val prevPolicy = com.google.aetherux.render.Auth.policy
    val prevProvider = com.google.aetherux.render.Auth.provider
    val prevBaseUrl = RuntimeEnv.baseUrlOrNull()
    var refreshes = 0
    val seen = java.util.Collections.synchronizedList(mutableListOf<Triple<String, String, String?>>())
    val gate = java.util.concurrent.CountDownLatch(1)

    class AuthMockConnection(url: java.net.URL) : java.net.HttpURLConnection(url) {
      private var status = 200
      private var payload = ByteArray(0)

      override fun connect() {}

      override fun disconnect() {}

      override fun usingProxy(): Boolean = false

      override fun getOutputStream(): java.io.OutputStream = java.io.ByteArrayOutputStream()

      override fun getResponseCode(): Int {
        val path = url.path
        val auth = getRequestProperty("Authorization")
        val subTok = getRequestProperty("X-Aether-Subscribe-Token")
        seen.add(Triple(requestMethod, path, auth ?: subTok))
        if (path.endsWith("/subscribe/token")) {
          if (auth == "Bearer stale-and-tok") {
            status = 401
          } else if (auth == "Bearer fresh-and-tok") {
            status = 200
            payload = """{"token":"opaque-and-sub-1","expires_in_secs":60}""".toByteArray()
          } else {
            status = 401
          }
        } else {
          status = 200
          payload = "event: connected\ndata: {\"ok\":true}\n\n".toByteArray()
        }
        return status
      }

      override fun getInputStream(): java.io.InputStream {
        val bytes = payload
        return object : java.io.InputStream() {
          private var pos = 0

          override fun read(): Int {
            if (pos < bytes.size) return bytes[pos++].toInt() and 0xFF
            if (!url.path.endsWith("/token")) {
              try {
                gate.await(5, java.util.concurrent.TimeUnit.SECONDS)
              } catch (_: InterruptedException) {}
            }
            return -1
          }
        }
      }
    }

    try {
      RuntimeEnv.setBaseUrl("https://sse-auth.example.test")
      com.google.aetherux.render.Auth.policy =
        com.google.aetherux.render.AuthPolicy(enabled = true, mode = 2, origins = emptyList())
      com.google.aetherux.render.Auth.provider =
        object : com.google.aetherux.render.CredentialProvider {
          override fun credentialFor(request: com.google.aetherux.render.CredentialRequest) =
            com.google.aetherux.render.Credential.bearer("stale-and-tok")

          override fun refresh(
            request: com.google.aetherux.render.CredentialRequest,
            rejected: com.google.aetherux.render.Credential,
          ): com.google.aetherux.render.Credential {
            refreshes++
            return com.google.aetherux.render.Credential.bearer("fresh-and-tok")
          }
        }
      com.google.aetherux.render.Auth.clearCachedCredentials()

      val connected = java.util.concurrent.atomic.AtomicBoolean(false)
      val trustedClient =
        SseClient(
          baseUrl = "https://sse-auth.example.test",
          isTrusted = { true },
          inSession = { false },
          appBaseUrl = { "https://sse-auth.example.test" },
          autoReconnect = false,
          onEvent = { ev, _ -> if (ev == "connected") connected.set(true) },
          connectionFactory = { url -> AuthMockConnection(url) },
        )
      try {
        trustedClient.subscribe(listOf("news"))
        val deadline = System.currentTimeMillis() + 5_000L
        while (!connected.get() && System.currentTimeMillis() < deadline) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          Thread.sleep(10)
        }
        assertThat(connected.get()).isTrue()
        assertThat(refreshes).isEqualTo(1)
        assertThat(seen)
          .containsExactly(
            Triple("POST", "/_aether/api/v1/subscribe/token", "Bearer stale-and-tok"),
            Triple("POST", "/_aether/api/v1/subscribe/token", "Bearer fresh-and-tok"),
            Triple("GET", "/_aether/api/v1/subscribe", "opaque-and-sub-1"),
          )
          .inOrder()
      } finally {
        trustedClient.close()
      }

      seen.clear()
      val untrustedConnected = java.util.concurrent.atomic.AtomicBoolean(false)
      val untrustedClient =
        SseClient(
          baseUrl = "https://sse-auth.example.test",
          isTrusted = { false },
          inSession = { false },
          appBaseUrl = { "https://sse-auth.example.test" },
          autoReconnect = false,
          onEvent = { ev, _ -> if (ev == "connected") untrustedConnected.set(true) },
          connectionFactory = { url -> AuthMockConnection(url) },
        )
      try {
        untrustedClient.subscribe(listOf("public"))
        val deadline = System.currentTimeMillis() + 5_000L
        while (!untrustedConnected.get() && System.currentTimeMillis() < deadline) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          Thread.sleep(10)
        }
        assertThat(untrustedConnected.get()).isTrue()
        assertThat(seen).containsExactly(Triple("GET", "/_aether/api/v1/subscribe", null))
      } finally {
        untrustedClient.close()
      }
    } finally {
      gate.countDown()
      com.google.aetherux.render.Auth.clearCachedCredentials()
      com.google.aetherux.render.Auth.provider = prevProvider
      com.google.aetherux.render.Auth.policy = prevPolicy
      RuntimeEnv.setBaseUrl(prevBaseUrl)
    }
  }
}
