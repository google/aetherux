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
import com.google.common.truth.Truth.assertThat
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
}
