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

// The conformance runs drive the SDK's own main-thread dispatch, as the canvas does.
@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Looper
import com.google.aetherux.render.HostFunction
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.OnceRegistry
import com.google.aetherux.render.OpenDialogStack
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.childCount
import com.google.aetherux.render.findProtoAction
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.resolves
import com.google.aetherux.render.setAppCompatApplicationLocales
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.upbRoot
import com.google.aetherux.render.urlConnectionFactory
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import java.util.Base64
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.json.JSONObject
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * Cross-Platform Behavioral Conformance Runner for Android Jetpack Compose.
 *
 * Executes every case in `conformance/testdata/client_behavior_corpus.json` against the real
 * Android UPB arena (`applySerializedLayout`, `upbFindById`, `findProtoAction`), command dispatcher
 * (`handleProtoAction`), and repeater expansion engine (`childCount`), verifying 100% parity with
 * iOS (`ClientConformanceTest.swift`) and Web SSR (`behavior_conformance_test.rs`) with zero
 * platform divergences. The corpus schema is documented in `behavior_conformance_test.rs`.
 *
 * Asynchronous work runs on the main looper, which Robolectric pauses: nothing scheduled by the
 * dispatch runs until the runner idles it, so `expected_state_immediate` sees exactly the
 * synchronous effects, and settling advances the looper's virtual clock (timers fire in deadline
 * order) while real time passes for the mocked transport's I/O thread.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ClientConformanceTest {

  @Test
  fun testClientBehaviorCorpusConformance() {
    val corpusFile = findFile("conformance/testdata/client_behavior_corpus.json")
    val corpus = JSONObject(corpusFile.readText())
    assertWithMessage("corpus top-level keys")
      .that(corpus.keys().asSequence().toSet())
      .containsExactly("cases")
    val cases = corpus.getJSONArray("cases")
    assertThat(cases.length()).isAtLeast(90)
    val context = RuntimeEnvironment.getApplication()
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager

    // Every case runs even after one fails, so a run reports all divergences at once.
    val failures = mutableListOf<String>()
    for (i in 0 until cases.length()) {
      val testCase = cases.getJSONObject(i)
      val caseId = testCase.getString("id")
      try {
        runCase(testCase, caseId, context, clipboard)
      } catch (e: AssertionError) {
        failures += e.message ?: "[$caseId] assertion failed"
      }
    }
    assertWithMessage("Conformance failures:\n${failures.joinToString("\n")}")
      .that(failures)
      .isEmpty()
  }

  private fun runCase(
    testCase: JSONObject,
    caseId: String,
    context: Context,
    clipboard: ClipboardManager,
  ) {
    val unknown = testCase.keys().asSequence().toSet() - KNOWN_CASE_KEYS
    assertWithMessage("[$caseId] unknown corpus fields").that(unknown).isEmpty()

    val pbBytes = Base64.getDecoder().decode(testCase.getString("screen_pb_base64"))
    val viewportState = UiViewportState()
    val stateStore = StateStore()
    OpenDialogStack.clear()
    OnceRegistry.clear()
    clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val originalConnectionFactory = urlConnectionFactory
    val hostFunctionIds = mutableListOf<String>()
    try {
      val isTrusted = testCase.getBoolean("is_trusted")
      viewportState.currentRoute = if (isTrusted) "/trusted" else "/guest"
      viewportState.allowedRpc =
        testCase.optJSONArray("allowed_rpc")?.let { rpc ->
          (0 until rpc.length()).map { rpc.getString(it) }
        } ?: emptyList()
      viewportState.isTrusted = isTrusted
      stateStore.setRouteTrusted(isTrusted)

      testCase.optJSONObject("mock_http_response")?.let { mock ->
        val response = MockHttpResponse.fromJson(mock)
        urlConnectionFactory = { url -> MockHttpConnection(url, response) }
      }
      testCase.optJSONArray("host_functions")?.let { functions ->
        for (f in 0 until functions.length()) {
          val spec = functions.getJSONObject(f)
          val functionId = spec.getString("function_id")
          HostFunctionRegistry.register(
            functionId,
            spec.getBoolean("allow_untrusted"),
            ECHO_ARGS_HOST_FUNCTION,
          )
          hostFunctionIds += functionId
        }
      }

      // 1. Seed initial_state before mounting the layout so arena repeaters see initial items.
      val initialState = testCase.getJSONObject("initial_state")
      for (key in initialState.keys()) {
        stateStore.setState(key, initialState.getString(key))
      }

      // 2. Parse and mount the UIScreen protobuf into the UPB arena.
      applySerializedLayout(pbBytes, viewportState, stateStore)
      viewportState.isTrusted = isTrusted
      stateStore.setRouteTrusted(isTrusted)

      val vp = viewportState.getRawHandleOrZero()
      assertWithMessage("[$caseId] UPB viewport handle must be non-zero").that(vp).isNotEqualTo(0L)
      assertWithMessage("[$caseId] UPB root node must resolve")
        .that(upbRoot(vp).resolves(vp))
        .isTrue()

      // 3. Fire the declarative Action trigger if specified.
      if (testCase.has("trigger") && !testCase.isNull("trigger")) {
        val trigger = testCase.getJSONObject("trigger")
        val nodeId = trigger.getString("node_id")
        val event = trigger.getString("event")
        val targetNode = upbFindById(vp, nodeId)
        assertWithMessage("[$caseId] Trigger target node '$nodeId' must resolve in UPB arena")
          .that(targetNode.resolves(vp))
          .isTrue()
        val protoAction = targetNode.findProtoAction(vp, event, viewportState = viewportState)
        assertWithMessage("[$caseId] Action '$event' must exist on node '$nodeId'")
          .that(protoAction)
          .isNotNull()

        handleProtoAction(
          action = protoAction!!,
          stateStore = stateStore,
          scope = scope,
          context = context,
          viewportState = viewportState,
          currentPath = viewportState.currentRoute,
          actionKey = "$nodeId:$event",
        )
      }

      // 4. The synchronous effects, before anything scheduled runs.
      testCase.optJSONObject("expected_state_immediate")?.let { immediate ->
        for (key in immediate.keys()) {
          assertWithMessage("[$caseId] Immediate state mismatch for key '$key'")
            .that(stateStore.getState(key) ?: ABSENT)
            .isEqualTo(immediate.getString(key))
        }
      }

      // 5. Settle, then verify StateStore contents against canonical expected_state.
      val expectedState = testCase.getJSONObject("expected_state")
      // What the canvas does on every state change: reconcile the native tree (repeater
      // expansion, bindings) with the keys that changed.
      val reconcile: () -> Unit = { viewportState.applyChangedKeys(stateStore.pollChangedKeys()) }
      settle(reconcile) {
        expectedState.keys().asSequence().all {
          (stateStore.getState(it) ?: ABSENT) == expectedState.getString(it)
        }
      }
      reconcile()
      for (key in expectedState.keys()) {
        val expectedVal = expectedState.getString(key)
        val actualVal = stateStore.getState(key) ?: ABSENT
        assertWithMessage("[$caseId] Canonical state mismatch for key '$key'")
          .that(actualVal)
          .isEqualTo(expectedVal)
      }

      // 6. Verify Repeater visibility if specified.
      if (testCase.has("repeater_check") && !testCase.isNull("repeater_check")) {
        val repCheck = testCase.getJSONObject("repeater_check")
        val repNodeId = repCheck.getString("repeater_node_id")
        val expectedVisible = repCheck.getInt("expected_visible_count")
        val repNode = upbFindById(vp, repNodeId)
        assertWithMessage("[$caseId] Repeater node '$repNodeId' must resolve in UPB arena")
          .that(repNode.resolves(vp))
          .isTrue()
        val actualVisible = repNode.childCount(vp)
        assertWithMessage("[$caseId] Repeater visible item count mismatch for '$repNodeId'")
          .that(actualVisible)
          .isEqualTo(expectedVisible)
      }

      // 7. Verify the system clipboard if specified.
      if (testCase.has("expected_clipboard_text")) {
        val clip = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text
        assertWithMessage("[$caseId] Clipboard text mismatch")
          .that(clip?.toString() ?: "")
          .isEqualTo(testCase.getString("expected_clipboard_text"))
      }
    } finally {
      scope.cancel()
      urlConnectionFactory = originalConnectionFactory
      hostFunctionIds.forEach { HostFunctionRegistry.unregister(it) }
      setAppCompatApplicationLocales(androidx.core.os.LocaleListCompat.getEmptyLocaleList())
      shadowOf(Looper.getMainLooper()).idle()
      viewportState.close()
      stateStore.close()
    }
  }

  /**
   * Runs main-looper work until [done] or [SETTLE_DEADLINE_MS] of virtual time: each step advances
   * the looper's clock by [SETTLE_STEP_MS] (firing the timers due by then, in deadline order),
   * reconciles the native tree like the canvas, and lets the transport's I/O thread run for a real
   * millisecond.
   */
  private fun settle(reconcile: () -> Unit, done: () -> Boolean) {
    val looper = shadowOf(Looper.getMainLooper())
    looper.idle()
    reconcile()
    var elapsed = 0L
    while (!done() && elapsed < SETTLE_DEADLINE_MS) {
      looper.idleFor(SETTLE_STEP_MS, TimeUnit.MILLISECONDS)
      reconcile()
      Thread.sleep(1)
      elapsed += SETTLE_STEP_MS
    }
  }

  private fun findFile(relativeSuffix: String): File {
    for (prefix in listOf("", "../", "../../", "../../../")) {
      val f = File(prefix + relativeSuffix)
      if (f.exists()) return f
    }
    val srcDir = checkNotNull(System.getenv("TEST_SRCDIR"))
    return File(srcDir).walkTopDown().first {
      it.isFile && it.path.replace('\\', '/').endsWith(relativeSuffix)
    }
  }

  /** `mock_http_response`: what every request of a case receives. */
  private class MockHttpResponse(
    val status: Int,
    val body: ByteArray,
    val latencyMs: Long,
    val dnsFailure: Boolean,
  ) {
    companion object {
      fun fromJson(json: JSONObject): MockHttpResponse {
        val unknown =
          json.keys().asSequence().toSet() - setOf("status", "body", "latency_ms", "dns_failure")
        check(unknown.isEmpty()) { "unknown mock_http_response fields: $unknown" }
        return MockHttpResponse(
          status = json.optInt("status", 0),
          body = json.optString("body", "").toByteArray(Charsets.UTF_8),
          latencyMs = json.optLong("latency_ms", 0L),
          dnsFailure = json.optBoolean("dns_failure", false),
        )
      }
    }
  }

  /** An `HttpURLConnection` answering [response] (JSON) after its latency, or failing on DNS. */
  private class MockHttpConnection(url: java.net.URL, private val response: MockHttpResponse) :
    java.net.HttpURLConnection(url) {
    private val sent = java.io.ByteArrayOutputStream()
    private var answered = false

    private fun answer() {
      if (response.dnsFailure) throw java.net.UnknownHostException(url.host)
      if (!answered) {
        answered = true
        if (response.latencyMs > 0) Thread.sleep(response.latencyMs)
      }
    }

    override fun connect() = answer()

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getOutputStream(): java.io.OutputStream {
      if (response.dnsFailure) throw java.net.UnknownHostException(url.host)
      return sent
    }

    override fun getResponseCode(): Int {
      answer()
      return response.status
    }

    override fun getContentType(): String = "application/json"

    override fun getInputStream(): java.io.InputStream {
      answer()
      if (response.status >= 400) throw java.io.FileNotFoundException(url.toString())
      return java.io.ByteArrayInputStream(response.body)
    }

    override fun getErrorStream(): java.io.InputStream = java.io.ByteArrayInputStream(response.body)

    override fun getHeaderField(name: String?): String? =
      if (name.equals("Content-Type", ignoreCase = true)) "application/json" else null
  }

  private companion object {
    const val ABSENT = "__ABSENT__"
    const val SETTLE_STEP_MS = 5L
    const val SETTLE_DEADLINE_MS = 10_000L

    val KNOWN_CASE_KEYS =
      setOf(
        "id",
        "description",
        "is_trusted",
        "initial_state",
        "screen_pb_base64",
        "allowed_rpc",
        "mock_http_response",
        "host_functions",
        "trigger",
        "repeater_check",
        "expected_state_immediate",
        "expected_state",
        "expected_clipboard_text",
        "expected_web_ssr_substrings",
        "expected_web_action_js_substrings",
      )

    /** `host_functions`: replaces `host.<arg>` with each evaluated argument. */
    val ECHO_ARGS_HOST_FUNCTION = HostFunction { call ->
      val delta = com.google.aetherux.protocol.StateDelta.newBuilder()
      for ((arg, value) in call.args.toSortedMap()) {
        delta.addOperations(
          com.google.aetherux.protocol.StatePatchOperation.newBuilder()
            .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
            .setStatePath("host.$arg")
            .setValue(com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(value))
        )
      }
      delta.build().toByteArray()
    }
  }
}
