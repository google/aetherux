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

import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.OfflinePolicy
import com.google.aetherux.render.OfflineQueue
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.urlConnectionFactory
import com.google.common.truth.Truth.assertThat
import org.junit.After
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/** The Android offline action queue (`STATE_SEMANTICS.md` §6a). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class OfflineQueueTest : AetherHostTestBase() {

  /** One request the fake server saw. */
  private data class Seen(
    val method: String,
    val path: String,
    val idempotencyKey: String?,
    val contentType: String?,
    val body: String,
  )

  /** Answers every request with the next of [statuses] (the last repeats), recording each. */
  private class FakeServer(vararg statuses: Int, private val body: String = "{}") {
    private val queue = ArrayDeque(statuses.toList())
    val seen = java.util.Collections.synchronizedList(mutableListOf<Seen>())
    var offline = false

    fun connection(url: java.net.URL): java.net.HttpURLConnection {
      if (offline) throw java.net.ConnectException("offline")
      val status = if (queue.size > 1) queue.removeFirst() else queue.first()
      return object : java.net.HttpURLConnection(url) {
        val sent = java.io.ByteArrayOutputStream()
        var recorded = false

        override fun connect() {}

        override fun disconnect() {}

        override fun usingProxy(): Boolean = false

        override fun getOutputStream(): java.io.OutputStream = sent

        override fun getInputStream(): java.io.InputStream =
          java.io.ByteArrayInputStream(body.toByteArray())

        override fun getContentType(): String = "application/json"

        override fun getResponseCode(): Int {
          if (recorded) return status
          recorded = true
          seen.add(
            Seen(
              method = requestMethod,
              path = url.path,
              idempotencyKey = getRequestProperty("Idempotency-Key"),
              contentType = getRequestProperty("Content-Type"),
              body = sent.toString(Charsets.UTF_8.name()),
            )
          )
          return status
        }
      }
    }
  }

  private lateinit var originalFactory: (java.net.URL) -> java.net.HttpURLConnection
  private var online = true

  @Before
  fun setUpQueue() {
    originalFactory = urlConnectionFactory
    OfflineQueue.resetForTest()
    OfflineQueue.isOnlineOverrideForTest = { online }
  }

  @After
  fun tearDownQueue() {
    urlConnectionFactory = originalFactory
    OfflineQueue.resetForTest()
  }

  private fun configured(
    store: StateStore,
    vararg patterns: String,
    route: (() -> String?)? = null,
  ) {
    OfflineQueue.configure(
      context = RuntimeEnvironment.getApplication(),
      policy = OfflinePolicy(patterns.toList()),
      stateStore = store,
      currentRoute = route,
    )
  }

  private fun viewport(): AetherHostState =
    trustedViewportState().apply { serverBaseUrl = "https://app.example.test" }

  /** `POST url` with `{"title": "Milk"}`, `status = "pending"` until it settles. */
  private fun saveAction(url: String = "/api/todos") =
    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
      it.setServerActionParams(
        com.google.aetherux.protocol.ServerActionParams.newBuilder()
          .setUrl(url)
          .putParams("title", lit("Milk"))
          .setTargetStateKey("status")
          .setOptimisticState(constExpr("pending"))
          .setRollbackOnError(true)
          .setErrorStateKey("save_error")
      )
    }

  private fun awaitPending(store: StateStore, expected: Int) {
    awaitState(store, "sys.offline.pending", expected.toString())
    val deadline = System.currentTimeMillis() + 5_000
    while (System.currentTimeMillis() < deadline && OfflineQueue.pendingCount() != expected) {
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      Thread.sleep(10)
    }
    assertThat(OfflineQueue.pendingCount()).isEqualTo(expected)
  }

  @Test
  fun policyMatchesExactPathsAndPrefixes() {
    val policy = OfflinePolicy(listOf("/api/todos", "/api/notes/*"))
    assertThat(policy.matchesPath("/api/todos")).isTrue()
    assertThat(policy.matchesPath("/api/todos/1")).isFalse()
    assertThat(policy.matchesPath("/api/notes/1")).isTrue()
    assertThat(policy.matchesPath("/api/notes")).isFalse()
    assertThat(OfflinePolicy.fromBundle(ByteArray(0))).isEqualTo(OfflinePolicy.CLOSED)
  }

  @Test
  fun anActionWithNoResponseIsQueuedAndReplayedWithAStableIdempotencyKey() {
    val store = StateStore()
    store.setState("status", "idle")
    configured(store, "/api/todos")
    val server = FakeServer(200, body = """{"saved":"yes"}""").apply { offline = true }
    urlConnectionFactory = server::connection
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    dispatch(store, scope, saveAction(), viewportState = viewport(), currentPath = "/todos")
    awaitPending(store, 1)

    // Kept, not failed: the optimistic value stays and no error is written.
    assertThat(store.getState("status")).isEqualTo("pending")
    assertThat(store.getState("save_error")).isNull()
    val entry = OfflineQueue.readEntries().single()
    assertThat(entry.method).isEqualTo("POST")
    assertThat(entry.url).isEqualTo("https://app.example.test/api/todos")
    assertThat(entry.trusted).isTrue()
    assertThat(entry.route).isEqualTo("/todos")

    server.offline = false
    OfflineQueue.flushAsync()
    awaitPending(store, 0)
    awaitState(store, "saved", "yes")

    val replay = server.seen.single()
    assertThat(replay.method).isEqualTo("POST")
    assertThat(replay.path).isEqualTo("/api/todos")
    assertThat(replay.idempotencyKey).isEqualTo(entry.id)
    assertThat(replay.contentType).isEqualTo(entry.headers["Content-Type"])
    assertThat(replay.body).contains("Milk")
  }

  @Test
  fun theQueueSurvivesARestartAndAFinalAnswerRejectsTheAction() {
    val store = StateStore()
    configured(store, "/api/*")
    val server = FakeServer(409).apply { offline = true }
    urlConnectionFactory = server::connection
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    dispatch(store, scope, saveAction("/api/todos"), viewportState = viewport())
    awaitPending(store, 1)

    // A new process: the queue is read back from disk.
    val rejected = mutableListOf<Pair<String, Int>>()
    val fresh = StateStore()
    server.offline = false
    OfflineQueue.onRejected = { path, status -> rejected.add(path to status) }
    configured(fresh, "/api/*")
    OfflineQueue.flushAsync()
    awaitPending(fresh, 0)

    assertThat(fresh.getState("sys.offline.rejected")).contains("409")
    assertThat(fresh.getState("sys.offline.rejected")).contains("/api/todos")
    assertThat(rejected).containsExactly("/api/todos" to 409)
  }

  @Test
  fun aReplyAskingToRetryKeepsTheActionAndStopsTheDrain() {
    val store = StateStore()
    configured(store, "/api/todos")
    val server = FakeServer(503).apply { offline = true }
    urlConnectionFactory = server::connection
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    dispatch(store, scope, saveAction(), viewportState = viewport())
    awaitPending(store, 1)
    dispatch(store, scope, saveAction(), viewportState = viewport())
    awaitPending(store, 2)

    server.offline = false
    OfflineQueue.flushAsync()
    val deadline = System.currentTimeMillis() + 5_000
    // The queue records the attempt after the server answers, so wait for the
    // record, not just the request.
    while (
      System.currentTimeMillis() < deadline &&
        OfflineQueue.readEntries().firstOrNull()?.attempts != 1
    ) Thread.sleep(10)
    awaitPending(store, 2)
    // Only the oldest was tried: a later action never overtakes it.
    assertThat(server.seen).hasSize(1)
    assertThat(OfflineQueue.readEntries().first().attempts).isEqualTo(1)
    // Each queued dispatch got its own idempotency key.
    assertThat(OfflineQueue.readEntries().map { it.id }.toSet()).hasSize(2)
  }

  @Test
  fun anUnlistedActionFailsAsUsual() {
    val store = StateStore()
    store.setState("status", "idle")
    configured(store, "/api/todos")
    urlConnectionFactory = FakeServer(200).apply { offline = true }::connection
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    dispatch(store, scope, saveAction("/api/other"), viewportState = viewport())
    awaitState(store, "save_error_status", "0")
    assertThat(store.getState("save_error")).startsWith("Network error")
    assertThat(store.getState("status")).isEqualTo("idle")
    assertThat(OfflineQueue.pendingCount()).isEqualTo(0)
  }

  @Test
  fun anotherAccountDiscardsTheQueue() {
    val store = StateStore()
    configured(store, "/api/todos")
    OfflineQueue.onAuthSnapshot("signed_in", "alice")
    urlConnectionFactory = FakeServer(200).apply { offline = true }::connection
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    dispatch(store, scope, saveAction(), viewportState = viewport())
    awaitPending(store, 1)
    assertThat(OfflineQueue.readEntries().single().account).isEqualTo("alice")

    // The same account again (a cold start's first snapshot) keeps it; "unknown" is a hold.
    OfflineQueue.onAuthSnapshot("signed_in", "alice")
    OfflineQueue.onAuthSnapshot("unknown", null)
    assertThat(OfflineQueue.pendingCount()).isEqualTo(1)

    OfflineQueue.onAuthSnapshot("signed_in", "bob")
    assertThat(OfflineQueue.pendingCount()).isEqualTo(0)
    assertThat(store.getState("sys.offline.pending")).isEqualTo("0")
  }

  @Test
  fun aForeignOriginOrAGrpcOrGetActionIsNeverQueued() {
    configured(StateStore(), "/api/todos")
    val base = "https://app.example.test"
    assertThat(
        OfflineQueue.isQueueable("https://app.example.test/api/todos", base, "POST", false, false)
      )
      .isTrue()
    assertThat(
        OfflineQueue.isQueueable("https://evil.example/api/todos", base, "POST", false, false)
      )
      .isFalse()
    assertThat(
        OfflineQueue.isQueueable("https://app.example.test/api/todos", base, "GET", false, false)
      )
      .isFalse()
    assertThat(
        OfflineQueue.isQueueable("https://app.example.test/api/todos", base, "POST", true, false)
      )
      .isFalse()
    assertThat(
        OfflineQueue.isQueueable("https://app.example.test/api/todos", base, "POST", false, true)
      )
      .isFalse()
  }
}
