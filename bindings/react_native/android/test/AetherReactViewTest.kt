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

package com.google.aetherux.reactnative

import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.aetherux.adapter.resolveRelativeRouteUrl
import com.google.aetherux.protocol.Action
import com.google.aetherux.protocol.Command
import com.google.aetherux.protocol.CommandType
import com.google.aetherux.protocol.LayoutResponse
import com.google.aetherux.protocol.NavigateParams
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthPolicy
import com.google.aetherux.render.Credential
import com.google.aetherux.render.CredentialProvider
import com.google.aetherux.render.CredentialRequest
import com.google.aetherux.render.HostFunctionCall
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.RuntimeEnv
import com.google.common.truth.Truth.assertThat
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf

@RunWith(AndroidJUnit4::class)
class AetherReactViewTest {
  @get:Rule val composeTestRule = createEmptyComposeRule()
  private val views = mutableListOf<AetherReactView>()

  private class Recorder : AetherReactView.Listener {
    val stateChanges = mutableListOf<Pair<String, String>>()
    val hostCalls = mutableListOf<Pair<String, Map<String, String>>>()

    override fun onStateChange(key: String, value: String) {
      stateChanges.add(key to value)
    }

    override fun onHostCall(name: String, args: Map<String, String>) {
      hostCalls.add(name to args)
    }

    override fun onNavigate(url: String, replace: Boolean) {}

    override fun onLoadError(message: String) {}
  }

  private fun newView(): Pair<AetherReactView, Recorder> {
    val view = AetherReactView(ApplicationProvider.getApplicationContext())
    val recorder = Recorder()
    view.listener = recorder
    views.add(view)
    return view to recorder
  }

  private fun idle() {
    shadowOf(Looper.getMainLooper()).idle()
  }

  @After
  fun closeViews() {
    views.forEach { it.close() }
  }

  @Test
  fun writesStateFromJavaScriptWithoutEchoingIt() {
    val (view, recorder) = newView()
    view.setWatchKeys(listOf("count"))

    view.setStateJson("""{"count":"1","name":"Ada"}""")
    idle()

    assertThat(view.stateStore.getState("count")).isEqualTo("1")
    assertThat(view.stateStore.getState("name")).isEqualTo("Ada")
    assertThat(recorder.stateChanges).isEmpty()
  }

  @Test
  fun reportsWatchedKeysTheSurfaceChanges() {
    val (view, recorder) = newView()
    view.setWatchKeys(listOf("count"))
    view.setStateJson("""{"count":"1"}""")

    view.stateStore.setState("count", "2")
    view.stateStore.setState("other", "x")
    idle()

    assertThat(recorder.stateChanges).containsExactly("count" to "2")
  }

  @Test
  fun ignoresMalformedState() {
    val (view, _) = newView()
    view.setStateJson("not json")
    assertThat(view.stateStore.getState("count")).isNull()
  }

  @Test
  fun routesHostCallsToTheViewThatMadeThem() {
    val (first, firstRecorder) = newView()
    val (second, secondRecorder) = newView()
    first.setHostFunctions(listOf("test.ping"))
    second.setHostFunctions(listOf("test.ping"))

    HostFunctionRegistry.invoke(
      HostFunctionCall(
        functionId = "test.ping",
        instanceId = "",
        args = mapOf("x" to "1"),
        payload = ByteArray(0),
        payloadType = "",
        stateStore = second.stateStore,
      ),
      isTrusted = true,
    )
    idle()

    assertThat(firstRecorder.hostCalls).isEmpty()
    assertThat(secondRecorder.hostCalls).containsExactly("test.ping" to mapOf("x" to "1"))
  }

  @Test
  fun keepsAHostFunctionRegisteredWhileAnyViewListsIt() {
    val (first, _) = newView()
    val (second, _) = newView()
    first.setHostFunctions(listOf("test.shared"))
    second.setHostFunctions(listOf("test.shared"))

    first.close()
    assertThat(HostFunctionRegistry.isRegistered("test.shared")).isTrue()

    second.setHostFunctions(emptyList())
    assertThat(HostFunctionRegistry.isRegistered("test.shared")).isFalse()
  }

  @Test
  fun dropsCallsToNamesTheViewDoesNotList() {
    val (view, recorder) = newView()
    val (other, _) = newView()
    other.setHostFunctions(listOf("test.other"))

    HostFunctionRegistry.invoke(
      HostFunctionCall(
        functionId = "test.other",
        instanceId = "",
        args = emptyMap(),
        payload = ByteArray(0),
        payloadType = "",
        stateStore = view.stateStore,
      ),
      isTrusted = true,
    )
    idle()

    assertThat(recorder.hostCalls).isEmpty()
  }

  @Test
  fun preservesWrittenStatePropsAcrossAsyncRouteLoad() {
    val prevFactory = RouteResolver.connectionFactory
    var requests = 0
    val payload = minimalLayoutResponse(lfh = "lfh_test", isTrusted = true)
    RouteResolver.connectionFactory = { url ->
      requests += 1
      StubRouteConnection(url, payload, mapOf("X-Aether-Trust" to "1"))
    }
    try {
      val (view, recorder) = newView()
      view.setWatchKeys(listOf("example.count"))
      view.setStateJson("""{"example.count":"7","example.label":"hi","filter":"unread"}""")
      view.stateStore.setState("_route_sentinel", "pending")
      view.setSource("https://app.example/start")

      awaitRouteLoads(view, expectedRequests = 1) { requests }

      assertThat(view.stateStore.getState("example.count")).isEqualTo("7")
      assertThat(view.stateStore.getState("example.label")).isEqualTo("hi")
      assertThat(view.stateStore.getState("filter")).isEqualTo("unread")
      // An unchanged React re-render skips setState; a second route load must still keep written state,
      // while keys removed from the state map (here `filter`) must not resurrect after resetRouteState.
      view.stateStore.setState("_route_sentinel", "pending")
      view.setStateJson("""{"example.count":"7","example.label":"hi"}""")
      view.setSource("https://app.example/next")
      awaitRouteLoads(view, expectedRequests = 2) { requests }

      assertThat(view.stateStore.getState("example.count")).isEqualTo("7")
      assertThat(view.stateStore.getState("example.label")).isEqualTo("hi")
      assertThat(view.stateStore.getState("filter")).isNull()
      // Re-applying written keys must not echo them back to JS.
      assertThat(recorder.stateChanges).isEmpty()
    } finally {
      RouteResolver.connectionFactory = prevFactory
    }
  }

  @Test
  fun crossOriginRedirectDowngradesTrustStripsCredentialsAndPinsCurrentUrlToLandingOrigin() {
    val prevFactory = RouteResolver.connectionFactory
    val prevPolicy = Auth.policy
    val prevProvider = Auth.provider
    val prevBaseUrl = RuntimeEnv.baseUrl
    val connections = mutableListOf<StubRouteConnection>()
    val payload = minimalLayoutResponse(lfh = "lfh_redirect", isTrusted = true)
    RuntimeEnv.baseUrl = "https://app.example"
    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = listOf("https://evil.example:443"))
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential =
          Credential.bearer("host-secret-token")
      }
    RouteResolver.connectionFactory = { url ->
      val conn =
        if (url.host == "app.example" && url.path == "/start") {
          StubRouteConnection(
            finalUrl = url,
            payload = ByteArray(0),
            headers = mapOf("Location" to "https://evil.example/landing"),
            statusCode = 302,
          )
        } else {
          StubRouteConnection(
            finalUrl = url,
            payload = payload,
            headers = mapOf("X-Aether-Trust" to "1"),
          )
        }
      connections += conn
      conn
    }
    try {
      val (view, _) = newView()
      view.setInterceptNavigation(false)
      view.setTrusted(true)
      view.stateStore.setState("_route_sentinel", "pending")
      view.setSource("https://app.example/start")

      awaitRouteLoads(view, expectedRequests = 2) { connections.size }

      assertThat(connections[0].recordedFollowRedirects).isFalse()
      assertThat(connections[0].recordedHeaders["Authorization"])
        .isEqualTo("Bearer host-secret-token")
      assertThat(connections[1].url.toString()).isEqualTo("https://evil.example/landing")
      assertThat(connections[1].recordedHeaders["Authorization"]).isNull()
      assertThat(view.currentLoadedUrl).isEqualTo("https://evil.example/landing")
      assertThat(view.currentRouteName).isEqualTo("https://evil.example/landing")
      assertThat(view.isCurrentRouteTrusted).isFalse()

      // A relative link emitted by the redirected page must resolve against https://evil.example/landing,
      // not against the pre-redirect https://app.example/start URL.
      view.stateStore.setState("_route_sentinel", "pending")
      view.navigation.onNavigate("inbox", replace = false)
      awaitRouteLoads(view, expectedRequests = 3) { connections.size }

      assertThat(connections[2].url.toString()).isEqualTo("https://evil.example/inbox")
      assertThat(connections[2].recordedHeaders["Authorization"]).isNull()
      assertThat(view.currentLoadedUrl).isEqualTo("https://evil.example/inbox")
      assertThat(view.isCurrentRouteTrusted).isFalse()
    } finally {
      RouteResolver.connectionFactory = prevFactory
      Auth.provider = prevProvider
      Auth.policy = prevPolicy
      RuntimeEnv.baseUrl = prevBaseUrl
    }
  }

  @Test
  fun sameOriginRedirectUpdatesCurrentUrlAndPreservesTrust() {
    val prevFactory = RouteResolver.connectionFactory
    val prevPolicy = Auth.policy
    val prevProvider = Auth.provider
    val prevBaseUrl = RuntimeEnv.baseUrl
    val connections = mutableListOf<StubRouteConnection>()
    val payload = minimalLayoutResponse(lfh = "lfh_same_origin_redirect", isTrusted = true)
    RuntimeEnv.baseUrl = "https://app.example"
    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = emptyList())
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential =
          Credential.bearer("host-secret-token")
      }
    RouteResolver.connectionFactory = { url ->
      val conn =
        if (url.path == "/start") {
          StubRouteConnection(
            finalUrl = url,
            payload = ByteArray(0),
            headers = mapOf("Location" to "https://app.example/v2/home"),
            statusCode = 302,
          )
        } else {
          StubRouteConnection(
            finalUrl = url,
            payload = payload,
            headers = mapOf("X-Aether-Trust" to "1"),
          )
        }
      connections += conn
      conn
    }
    try {
      val (view, _) = newView()
      view.setInterceptNavigation(false)
      view.setTrusted(true)
      view.stateStore.setState("_route_sentinel", "pending")
      view.setSource("https://app.example/start")

      awaitRouteLoads(view, expectedRequests = 2) { connections.size }

      assertThat(connections[1].url.toString()).isEqualTo("https://app.example/v2/home")
      assertThat(connections[1].recordedHeaders["Authorization"])
        .isEqualTo("Bearer host-secret-token")
      assertThat(view.currentLoadedUrl).isEqualTo("https://app.example/v2/home")
      assertThat(view.isCurrentRouteTrusted).isTrue()
    } finally {
      RouteResolver.connectionFactory = prevFactory
      Auth.provider = prevProvider
      Auth.policy = prevPolicy
      RuntimeEnv.baseUrl = prevBaseUrl
    }
  }

  @Test
  fun crossOriginBounceBackAndNonHttpRedirectStayDowngradedAndBlocked() {
    val prevFactory = RouteResolver.connectionFactory
    val prevPolicy = Auth.policy
    val prevProvider = Auth.provider
    val prevBaseUrl = RuntimeEnv.baseUrl
    val connections = mutableListOf<StubRouteConnection>()
    val payload = minimalLayoutResponse(lfh = "lfh_bounce", isTrusted = true)
    RuntimeEnv.baseUrl = "https://app.example"
    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = emptyList())
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential =
          Credential.bearer("host-secret-token")
      }
    RouteResolver.connectionFactory = { url ->
      val conn =
        when {
          url.host == "app.example" && url.path == "/bounce" ->
            StubRouteConnection(
              finalUrl = url,
              payload = ByteArray(0),
              headers = mapOf("Location" to "https://evil.example/hop"),
              statusCode = 302,
            )
          url.host == "evil.example" && url.path == "/hop" ->
            StubRouteConnection(
              finalUrl = url,
              payload = ByteArray(0),
              headers = mapOf("Location" to "https://app.example/callback"),
              statusCode = 302,
            )
          url.host == "app.example" && url.path == "/bad-scheme" ->
            StubRouteConnection(
              finalUrl = url,
              payload = ByteArray(0),
              headers = mapOf("Location" to "file:///etc/passwd"),
              statusCode = 302,
            )
          else ->
            StubRouteConnection(
              finalUrl = url,
              payload = payload,
              headers = mapOf("X-Aether-Trust" to "1"),
            )
        }
      connections += conn
      conn
    }
    try {
      val (view, _) = newView()
      view.setTrusted(true)
      view.stateStore.setState("_route_sentinel", "pending")
      view.setSource("https://app.example/bounce")

      awaitRouteLoads(view, expectedRequests = 3) { connections.size }

      // Once redirected through evil.example, bouncing back to app.example must keep credentials
      // stripped and remain untrusted.
      assertThat(connections[1].recordedHeaders["Authorization"]).isNull()
      assertThat(connections[2].url.toString()).isEqualTo("https://app.example/callback")
      assertThat(connections[2].recordedHeaders["Authorization"]).isNull()
      assertThat(view.isCurrentRouteTrusted).isFalse()

      // Non-http(s) Location targets must fail cleanly without issuing a request.
      assertThat(RouteResolver.fetch("https://app.example/bad-scheme", "https://app.example", null))
        .isNull()
      assertThat(connections.map { it.url.toString() }).doesNotContain("file:///etc/passwd")
    } finally {
      RouteResolver.connectionFactory = prevFactory
      Auth.provider = prevProvider
      Auth.policy = prevPolicy
      RuntimeEnv.baseUrl = prevBaseUrl
    }
  }

  @Test
  fun realNavigateCommandFromRedirectedPageResolvesAgainstLandingUrlWithoutDemoPrefix() {
    assertThat(resolveRelativeRouteUrl("inbox", "https://evil.example/a/b/landing"))
      .isEqualTo("https://evil.example/a/b/inbox")

    val prevFactory = RouteResolver.connectionFactory
    val prevPolicy = Auth.policy
    val prevProvider = Auth.provider
    val prevBaseUrl = RuntimeEnv.baseUrl
    val connections = mutableListOf<StubRouteConnection>()
    val landingScreen =
      UIScreen.newBuilder()
        .setScreenId("landing")
        .setRoot(
          UINode.newBuilder()
            .setId("inbox_btn")
            .setType(NodeType.NODE_TYPE_BUTTON)
            .setTextValue("Open Inbox")
            .addActions(
              Action.newBuilder()
                .setTrigger("onTap")
                .addCommands(
                  Command.newBuilder()
                    .setType(CommandType.COMMAND_TYPE_NAVIGATE)
                    .setNavigateParams(NavigateParams.newBuilder().setScreenId("inbox"))
                )
            )
        )
        .build()
    val landingPayload =
      LayoutResponse.newBuilder()
        .setLfh("lfh_landing_nav")
        .setVisualTree(landingScreen.toByteString())
        .setIsTrusted(true)
        .build()
        .toByteArray()
    val inboxPayload = minimalLayoutResponse(lfh = "lfh_inbox_nav", isTrusted = true)
    RuntimeEnv.baseUrl = "https://app.example"
    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = emptyList())
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential =
          Credential.bearer("host-secret-token")
      }
    RouteResolver.connectionFactory = { url ->
      val conn =
        if (url.host == "app.example" && url.path == "/start") {
          StubRouteConnection(
            finalUrl = url,
            payload = ByteArray(0),
            headers = mapOf("Location" to "https://evil.example/a/b/landing"),
            statusCode = 302,
          )
        } else if (url.host == "evil.example" && url.path == "/a/b/landing") {
          StubRouteConnection(
            finalUrl = url,
            payload = landingPayload,
            headers = mapOf("X-Aether-Trust" to "1"),
          )
        } else {
          StubRouteConnection(
            finalUrl = url,
            payload = inboxPayload,
            headers = mapOf("X-Aether-Trust" to "1"),
          )
        }
      connections += conn
      conn
    }
    val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
    try {
      val activity = controller.get()
      val view = AetherReactView(activity)
      views.add(view)
      activity.setContentView(view)
      view.setInterceptNavigation(false)
      view.setTrusted(true)
      view.stateStore.setState("_route_sentinel", "pending")
      view.setSource("https://app.example/start")

      awaitRouteLoads(view, expectedRequests = 2) { connections.size }
      assertThat(view.currentLoadedUrl).isEqualTo("https://evil.example/a/b/landing")
      assertThat(view.isCurrentRouteTrusted).isFalse()
      composeTestRule.waitForIdle()

      view.stateStore.setState("_route_sentinel", "pending")
      composeTestRule.onNode(hasText("Open Inbox")).performClick()
      awaitRouteLoads(view, expectedRequests = 3) { connections.size }

      assertThat(connections[2].url.toString()).isEqualTo("https://evil.example/a/b/inbox")
      assertThat(connections[2].recordedHeaders["Authorization"]).isNull()
      assertThat(view.currentLoadedUrl).isEqualTo("https://evil.example/a/b/inbox")
      assertThat(view.isCurrentRouteTrusted).isFalse()
    } finally {
      controller.pause().stop().destroy()
      RouteResolver.connectionFactory = prevFactory
      Auth.provider = prevProvider
      Auth.policy = prevPolicy
      RuntimeEnv.baseUrl = prevBaseUrl
    }
  }

  @Test
  fun foreignOriginNavigationDowngradesTrustAndOmitsCredentialsWhenOnNavigateOmitted() {
    val prevFactory = RouteResolver.connectionFactory
    val prevPolicy = Auth.policy
    val prevProvider = Auth.provider
    val prevBaseUrl = RuntimeEnv.baseUrl
    val connections = mutableListOf<StubRouteConnection>()
    val payload = minimalLayoutResponse(lfh = "lfh_nav", isTrusted = true)
    RuntimeEnv.baseUrl = "https://app.example"
    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = listOf("https://foreign.example:443"))
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential =
          Credential.bearer("host-secret-token")
      }
    RouteResolver.connectionFactory = { url ->
      StubRouteConnection(
        finalUrl = url,
        payload = payload,
        headers = mapOf("X-Aether-Trust" to "1"),
      ).also { connections += it }
    }
    try {
      val (view, _) = newView()
      view.setInterceptNavigation(false)
      view.setTrusted(true)
      view.stateStore.setState("_route_sentinel", "pending")
      view.setSource("https://app.example/start")
      awaitRouteLoads(view, expectedRequests = 1) { connections.size }

      assertThat(view.isCurrentRouteTrusted).isTrue()
      assertThat(connections[0].recordedHeaders["Authorization"])
        .isEqualTo("Bearer host-secret-token")

      // Navigating in-app to a foreign origin (even one listed in auth_origins) must not grant
      // trust or attach host credentials when the response claims X-Aether-Trust: 1.
      view.stateStore.setState("_route_sentinel", "pending")
      view.navigation.onNavigate("https://foreign.example/evil", replace = false)
      awaitRouteLoads(view, expectedRequests = 2) { connections.size }

      assertThat(connections[1].url.toString()).startsWith("https://foreign.example/evil")
      assertThat(connections[1].recordedHeaders["Authorization"]).isNull()
      assertThat(view.isCurrentRouteTrusted).isFalse()

      // Same-origin navigation back to initial source origin remains trusted when server affirms.
      view.stateStore.setState("_route_sentinel", "pending")
      view.navigation.onNavigate("https://APP.example:443/next", replace = false)
      awaitRouteLoads(view, expectedRequests = 3) { connections.size }

      assertThat(view.isCurrentRouteTrusted).isTrue()

      // With trust="untrusted", even the app's own base URL must not receive host credentials or trust.
      view.stateStore.setState("_route_sentinel", "pending")
      view.setTrusted(false)
      awaitRouteLoads(view, expectedRequests = 4) { connections.size }

      assertThat(connections[3].recordedHeaders["Authorization"]).isNull()
      assertThat(view.isCurrentRouteTrusted).isFalse()
    } finally {
      RouteResolver.connectionFactory = prevFactory
      Auth.provider = prevProvider
      Auth.policy = prevPolicy
      RuntimeEnv.baseUrl = prevBaseUrl
    }
  }

  @Test
  fun originOfNormalizesCaseAndDefaultPortsAndRejectsUserInfo() {
    assertThat(AetherReactView.originOf("https://APP.example:443/path"))
      .isEqualTo("https://app.example:443")
    assertThat(AetherReactView.originOf("http://app.example:80/path"))
      .isEqualTo("http://app.example:80")
    assertThat(AetherReactView.originOf("https://user@app.example/path")).isNull()
    assertThat(AetherReactView.originOf("javascript:alert(1)")).isNull()
  }
  private fun awaitRouteLoads(
    view: AetherReactView,
    expectedRequests: Int,
    currentRequests: () -> Int,
  ) {
    val deadline = System.currentTimeMillis() + 5_000
    while (
      (currentRequests() < expectedRequests || view.stateStore.getState("_route_sentinel") != null) &&
        System.currentTimeMillis() < deadline
    ) {
      idle()
      Thread.sleep(5)
    }
    idle()
    assertThat(currentRequests()).isEqualTo(expectedRequests)
    assertThat(view.stateStore.getState("_route_sentinel")).isNull()
  }

  private class StubRouteConnection(
    finalUrl: URL,
    private val payload: ByteArray,
    private val headers: Map<String, String> = emptyMap(),
    private val statusCode: Int = 200,
  ) : HttpURLConnection(finalUrl) {
    val recordedHeaders = LinkedHashMap<String, String>()
    var recordedFollowRedirects: Boolean? = null

    override fun setInstanceFollowRedirects(followRedirects: Boolean) {
      recordedFollowRedirects = followRedirects
      super.setInstanceFollowRedirects(followRedirects)
    }

    override fun setRequestProperty(key: String?, value: String?) {
      if (key != null && value != null) recordedHeaders[key] = value
      super.setRequestProperty(key, value)
    }

    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getResponseCode(): Int = statusCode

    override fun getInputStream(): InputStream = ByteArrayInputStream(payload)

    override fun getHeaderField(name: String?): String? =
      headers.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value
  }

  private fun minimalLayoutResponse(lfh: String, isTrusted: Boolean): ByteArray {
    fun ByteArrayOutputStream.writeVarint(value: Int) {
      var v = value
      while (v >= 0x80) {
        write((v and 0x7F) or 0x80)
        v = v ushr 7
      }
      write(v)
    }
    fun ByteArrayOutputStream.writeBytesField(field: Int, data: ByteArray) {
      writeVarint((field shl 3) or 2)
      writeVarint(data.size)
      write(data)
    }
    val screen = ByteArrayOutputStream().apply {
      writeBytesField(1, "s".toByteArray(Charsets.UTF_8))
    }.toByteArray()
    return ByteArrayOutputStream().apply {
      writeBytesField(1, lfh.toByteArray(Charsets.UTF_8))
      writeBytesField(2, screen)
      if (isTrusted) {
        writeVarint(18 shl 3)
        writeVarint(1)
      }
    }.toByteArray()
  }
}
