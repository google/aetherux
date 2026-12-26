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
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.aetherux.render.HostFunctionCall
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.RouteResolver
import com.google.common.truth.Truth.assertThat
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Shadows.shadowOf

@RunWith(AndroidJUnit4::class)
class AetherReactViewTest {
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
    url: URL,
    private val payload: ByteArray,
    private val headers: Map<String, String> = emptyMap(),
  ) : HttpURLConnection(url) {
    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getResponseCode(): Int = 200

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
