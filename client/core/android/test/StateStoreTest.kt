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

package com.google.aetherux.render

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.google.common.truth.Truth.assertThat
import org.junit.Assert.assertThrows
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * 100% Hand-Written, JNA-Free JNI Integration Test. Verifies the correctness of the direct JNI
 * bridge under "Do JNI Right" rules.
 */
@RunWith(RobolectricTestRunner::class)
class StateStoreTest {

  companion object {
    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      // Explicitly load the shared library before running JNI tests
      System.loadLibrary("aether_client_core_shared")
    }
  }

  @Test
  fun testStateStoreGetSetPoll() {
    StateStore().use { store ->
      // Verify initial change queue is empty
      assertThat(store.pollStateChanges()).isEmpty()

      // Set state variables
      store.setState("user_name", "Alice")
      store.setState("user_role", "Admin")

      // Verify get_state retrieves the correct values
      assertThat(store.getState("user_name")).isEqualTo("Alice")
      assertThat(store.getState("user_role")).isEqualTo("Admin")
      assertThat(store.getState("non_existent")).isNull()

      // Poll and verify changes
      val changes = store.pollStateChanges()
      assertThat(changes)
        .containsExactly(StateChange("user_name", "Alice"), StateChange("user_role", "Admin"))

      // Verify queue is flushed
      assertThat(store.pollStateChanges()).isEmpty()
    }
  }

  @Test
  fun testEngineAndBoaEvaluation() {
    StateStore().use { store ->
      AotEngine(store).use { engine ->
        // Update environment
        engine.updateEnvironment(
          colorScheme = "dark",
          fontScale = 1.5,
          viewportWidth = 360.0,
          viewportHeight = 640.0,
          platform = "Android",
        )

        // Verify environment variables are flushed into the state store
        assertThat(store.getState("sys.colorScheme")).isEqualTo("dark")
        assertThat(store.getState("sys.fontScale")).isEqualTo("1.5")
        assertThat(store.getState("sys.viewportWidth")).isEqualTo("360")
        assertThat(store.getState("sys.viewportHeight")).isEqualTo("640")
        assertThat(store.getState("sys.platform")).isEqualTo("android")

        // Evaluate simple math script in Boa
        val mathResult =
          engine
            .evaluateScript(
              script = "const x = 20; const y = 30; return (x + y).toString();",
              namespaceId = "test",
            )
            .result
        assertThat(mathResult).isEqualTo("50")

        // Evaluate script that reads state store
        store.setState("counter", "10")
        val stateResult =
          engine
            .evaluateScript(
              script = "const val = Aether.read('counter'); return (parseInt(val) + 5).toString();",
              namespaceId = "test",
            )
            .result
        assertThat(stateResult).isEqualTo("15")
      }
    }
  }

  @Test
  fun testRouterNavigationPolling() {
    StateStore().use { store ->
      AotEngine(store).use { engine ->
        val router = engine.getRouter()

        // Initially no navigation commands
        assertThat(router.pollNavigationCommands()).isEmpty()

        // Trigger a viewport refresh natively (adds a command to the queue)
        engine.refreshViewport()

        // Poll and verify the RefreshViewport command
        val commands = router.pollNavigationCommands()
        assertThat(commands).hasSize(1)
        assertThat(commands[0]).isInstanceOf(ShellNavigationCommand.RefreshViewport::class.java)

        // Verify queue is flushed
        assertThat(router.pollNavigationCommands()).isEmpty()
      }
    }
  }

  @Test
  fun testLayoutCacheWithAndroidStorageProvider() {
    val context: Context = ApplicationProvider.getApplicationContext()

    LayoutCache().use { cache ->
      // Initialize with the Android Context - this spins up StorageProvider
      cache.initialize(context)

      val assetId = "logo_primary"
      val localPath = "/data/user/0/com.example/files/logo.png"
      val hash = "xyz789hash"

      // 1. Verify resolving non-existent asset returns null
      assertThat(cache.resolveAsset(assetId)).isNull()

      // 2. Register the asset
      cache.registerAsset(assetId, localPath, hash)

      // 3. Verify it resolves to the correct path
      assertThat(cache.resolveAsset(assetId)).isEqualTo(localPath)
    }
  }

  /**
   * Server-action responses are JSON by default, and the SDK has no JSON parser of its own, so
   * `applyJsonResponse` hands them to the Rust core. Pins the web-compatible mapping end to end
   * across the JNI boundary.
   */
  @Test
  fun testApplyJsonResponseMatchesWebServerActionSemantics() {
    StateStore().use { store ->
      // A plain object merges key by key; non-strings keep their JS spelling.
      assertThat(store.applyJsonResponse("""{"name":"Ada","count":3,"user":{"id":7}}""")).isTrue()
      assertThat(store.getState("name")).isEqualTo("Ada")
      assertThat(store.getState("count")).isEqualTo("3")
      assertThat(store.getState("user")).isEqualTo("""{"id":7}""")

      // `state_delta` wins over the rest of the body.
      assertThat(store.applyJsonResponse("""{"state_delta":{"saved":true},"name":"ignored"}"""))
        .isTrue()
      assertThat(store.getState("saved")).isEqualTo("true")
      assertThat(store.getState("name")).isEqualTo("Ada")

      // An operations list applies its replace ops.
      assertThat(
          store.applyJsonResponse(
            """{"state_delta":{"operations":[{"op":"replace","path":"/status","value":"done"}]}}"""
          )
        )
        .isTrue()
      assertThat(store.getState("status")).isEqualTo("done")

      // Not JSON, or a bare scalar: rejected, nothing written.
      assertThat(store.applyJsonResponse("not json")).isFalse()
      assertThat(store.applyJsonResponse("42")).isFalse()
      assertThat(store.getState("status")).isEqualTo("done")
    }
  }

  @Test
  fun testJniBoundaryDegradesGracefullyOnMalformedAndErrorInputs() {
    StateStore().use { store ->
      AotEngine(store).use { engine ->
        // 1. Corrupt / truncated protobuf bytes passed to nativeEvaluateAst must not abort
        val corruptAst = byteArrayOf(0xFF.toByte(), 0x7F, 0x01, 0x02, 0x03)
        val corruptRes = engine.evaluateAst(corruptAst)
        assertThat(corruptRes).isNotNull()

        // 2. Empty AST byte array + typed locals passed to nativeEvaluateAst
        val emptyAstRes = engine.evaluateAst(ByteArray(0), locals = mapOf("x" to "{not valid json"))
        assertThat(emptyAstRes).isNotNull()

        // 3. Throwing / syntax-error scripts in evaluateScript must return cleanly, never abort
        val throwingResp = engine.evaluateScript("throw new Error('boom');", "test_err")
        assertThat(throwingResp.error + throwingResp.result).contains("boom")
        val syntaxResp = engine.evaluateScript("function ((( broken", "test_syntax")
        assertThat(syntaxResp.error + syntaxResp.result).isNotEmpty()

        // 4. resolvePluginResult with non-existent callbackId must not panic
        engine.resolvePluginResult(
          ClientPluginResult.error("non_existent_cb_id", "unterminated \" quote")
        )
        engine.resolvePluginResult(
          ClientPluginResult.ack("non_existent_cb_id", PluginAck.Status.PLUGIN_ACK_STATUS_SUCCESS)
        )
      }
    }
  }

  @Test
  fun testApplyResourceResponseProtobufPaginationAcrossJni() {
    StateStore().use { store ->
      fun itemStruct(id: String, title: String): com.google.aetherux.protocol.LiteralValue =
        com.google.aetherux.protocol.LiteralValue.newBuilder()
          .setStructValue(
            com.google.aetherux.protocol.LiteralStruct.newBuilder()
              .putFields(
                "id",
                com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(id).build(),
              )
              .putFields(
                "title",
                com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(title).build(),
              )
          )
          .build()

      // 1. Seed initial state via StateDelta with a native LiteralList
      val initDelta =
        com.google.aetherux.protocol.StateDelta.newBuilder()
          .addOperations(
            com.google.aetherux.protocol.StatePatchOperation.newBuilder()
              .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
              .setStatePath("feed.items")
              .setValue(
                com.google.aetherux.protocol.LiteralValue.newBuilder()
                  .setListValue(
                    com.google.aetherux.protocol.LiteralList.newBuilder()
                      .addItems(itemStruct("1", "First"))
                  )
              )
          )
          .build()
      store.applyStateDelta(initDelta.toByteArray())
      assertThat(store.getState("feed.items")).isEqualTo("""[{"id":"1","title":"First"}]""")

      // 2. Apply a Protobuf resource response with PATCH_OP_ADD on feed.items and cursor update
      val page2Delta =
        com.google.aetherux.protocol.StateDelta.newBuilder()
          .addOperations(
            com.google.aetherux.protocol.StatePatchOperation.newBuilder()
              .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_ADD)
              .setStatePath("feed.items")
              .setValue(
                com.google.aetherux.protocol.LiteralValue.newBuilder()
                  .setListValue(
                    com.google.aetherux.protocol.LiteralList.newBuilder()
                      .addItems(itemStruct("2", "Second"))
                      .addItems(itemStruct("3", "Third"))
                  )
              )
          )
          .addOperations(
            com.google.aetherux.protocol.StatePatchOperation.newBuilder()
              .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
              .setStatePath("feed.cursor")
              .setValue(
                com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("cur_3")
              )
          )
          .build()
      val layoutResp =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setLfh("lfh-page2")
          .setStateDelta(page2Delta)
          .build()

      val cached =
        store.applyResourceResponse(
          resourceId = "feed_loader",
          contentType = "application/x-protobuf",
          body = layoutResp.toByteArray(),
          isTrusted = true,
        )
      // Applied, but not replayable: it carries no value for the resource id itself.
      assertThat(cached).isFalse()
      assertThat(store.getState("feed.items"))
        .isEqualTo(
          """[{"id":"1","title":"First"},{"id":"2","title":"Second"},{"id":"3","title":"Third"}]"""
        )
      assertThat(store.getState("feed.cursor")).isEqualTo("cur_3")
      assertThat(store.getState("resource.feed_loader.status")).isEqualTo("loaded")
    }
  }

  @Test
  fun testCacheableProtobufResourceReplaysIdenticallyFromRawBytes() {
    val profile =
      com.google.aetherux.protocol.LiteralValue.newBuilder()
        .setStructValue(
          com.google.aetherux.protocol.LiteralStruct.newBuilder()
            .putFields(
              "name",
              com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("Ada").build(),
            )
            .putFields(
              "tags",
              com.google.aetherux.protocol.LiteralValue.newBuilder()
                .setListValue(
                  com.google.aetherux.protocol.LiteralList.newBuilder()
                    .addItems(
                      com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue("007")
                    )
                )
                .build(),
            )
        )
        .build()
    val body =
      com.google.aetherux.protocol.LayoutResponse.newBuilder()
        .setStateDelta(
          com.google.aetherux.protocol.StateDelta.newBuilder()
            .addOperations(
              com.google.aetherux.protocol.StatePatchOperation.newBuilder()
                .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_REPLACE)
                .setStatePath("profile")
                .setValue(profile)
            )
        )
        .build()
        .toByteArray()

    val first = StateStore()
    val second = StateStore()
    try {
      // A non-append resource whose response carries its id is replayable ...
      assertThat(first.applyResourceResponse("profile", "application/x-protobuf", body, true))
        .isTrue()
      // ... and replaying the same raw bytes (what the resource cache stores) lands the same state,
      // with "007" still a string rather than a number.
      assertThat(second.applyResourceResponse("profile", "application/x-protobuf", body, true))
        .isTrue()
      assertThat(first.getState("profile")).isEqualTo("""{"name":"Ada","tags":["007"]}""")
      assertThat(second.getState("profile")).isEqualTo(first.getState("profile"))
      assertThat(second.getState("resource.profile.status")).isEqualTo("loaded")
    } finally {
      first.close()
      second.close()
    }
  }

  @Test
  fun closeDoesNotWaitForTheNativeFree() {
    assertThat(NativeReaper.drain()).isTrue()
    val store = StateStore()
    store.setState("user_name", "Alice")
    store.registerListener(
      object : StateStore.StateChangeListener {
        override fun onStateChanged(key: String, value: String) {}
      }
    )
    val before = NativeReaper.releasedCount()

    // Park the reaper: close() must return without waiting for it, and the free must not run
    // until the reaper does.
    val hold = NativeReaper.holdForTest()
    try {
      store.close()
      // Unusable at once, though the native free is still queued.
      assertThat(NativeReaper.releasedCount()).isEqualTo(before)
      assertThrows(IllegalStateException::class.java) { store.getState("user_name") }
      // A second close queues nothing more.
      store.close()
    } finally {
      hold.countDown()
    }

    assertThat(NativeReaper.drain()).isTrue()
    assertThat(NativeReaper.releasedCount()).isEqualTo(before + 1)
  }

  @Test
  fun viewportCloseDoesNotWaitForTheNativeFree() {
    assertThat(NativeReaper.drain()).isTrue()
    val store = StateStore()
    val viewport = AetherHostState()
    try {
      viewport.setStateStore(store)
      assertThat(viewport.getRawHandleOrZero()).isNotEqualTo(0L)
      val before = NativeReaper.releasedCount()

      val hold = NativeReaper.holdForTest()
      try {
        viewport.close()
        // Closed at once: the handle is gone, though the native free is still queued.
        assertThat(viewport.getRawHandleOrZero()).isEqualTo(0L)
        assertThat(NativeReaper.releasedCount()).isEqualTo(before)
        // A second close queues nothing more.
        viewport.close()
      } finally {
        hold.countDown()
      }

      assertThat(NativeReaper.drain()).isTrue()
      assertThat(NativeReaper.releasedCount()).isEqualTo(before + 1)
      // The store the viewport referenced is still usable: the viewport held its own reference.
      store.setState("user_name", "Alice")
      assertThat(store.getState("user_name")).isEqualTo("Alice")
    } finally {
      store.close()
    }
  }

  @Test
  fun testOnDeviceExperimentSyncSurvivesRouteResetAndSupportsRemoval() {
    StateStore().use { store ->
      com.google.aetherux.adapter.ExperimentUtils.syncExperimentFlags(
        stateStore = store,
        flags = mapOf("new_header" to true, "max_cards" to 4),
        exposures = mapOf("serp_study" to "treatment_1"),
      )
      store.setState("route_temp", "ephemeral")

      assertThat(store.getState("sys.experiments.new_header")).isEqualTo("true")
      assertThat(store.getState("sys.experiments.max_cards")).isEqualTo("4")
      assertThat(store.getState("sys.experiments._active_studies"))
        .isEqualTo("serp_study:treatment_1")
      assertThat(store.getState("route_temp")).isEqualTo("ephemeral")

      store.resetRouteState()
      assertThat(store.getState("route_temp")).isNull()
      assertThat(store.getState("sys.experiments.new_header")).isEqualTo("true")
      assertThat(store.getState("sys.experiments.max_cards")).isEqualTo("4")

      com.google.aetherux.adapter.ExperimentUtils.removeExperimentFlag(store, "max_cards")
      assertThat(store.getState("sys.experiments.max_cards")).isNull()
      store.resetRouteState()
      assertThat(store.getState("sys.experiments.max_cards")).isNull()
      assertThat(store.getState("sys.experiments.new_header")).isEqualTo("true")
    }
  }

  /**
   * Regression test ensuring null/mismatched-array arguments to FastText, FlatScene, and UpbTree
   * JNI entry points never leave a pending Java exception on the thread before subsequent JNI calls.
   */
  @Test
  fun testNullAndShortJniBuffersLeaveNoPendingException() {
    val upbTreeBridge = Class.forName("com.google.aetherux.render.UpbTreeBridge")
    val flatSceneBridge = Class.forName("com.google.aetherux.render.FlatSceneBridge")
    val takePhases =
      upbTreeBridge.getDeclaredMethod(
        "nativeTakeDirtyPhases",
        Long::class.java,
        LongArray::class.java,
        ByteArray::class.java,
      )
    val itemTopos =
      upbTreeBridge.getDeclaredMethod(
        "nativeTreeItemTopologies",
        Long::class.java,
        LongArray::class.java,
        LongArray::class.java,
        IntArray::class.java,
      )
    val measureHeights =
      flatSceneBridge.getDeclaredMethod(
        "nativeMeasureEagerRowHeights",
        Long::class.java,
        LongArray::class.java,
        Int::class.java,
        Int::class.java,
        Int::class.java,
        Float::class.java,
        Float::class.java,
        Boolean::class.java,
        Boolean::class.java,
        Boolean::class.java,
        IntArray::class.java,
      )
    val setFallback =
      upbTreeBridge.getDeclaredMethod(
        "nativeSetFastTextFontFallback",
        Boolean::class.java,
        String::class.java,
      )
    val findById =
      upbTreeBridge.getDeclaredMethod(
        "nativeTreeFindById",
        Long::class.java,
        String::class.java,
      )

    assertThat(takePhases.invoke(null, 0L, longArrayOf(1L), null)).isEqualTo(0)
    assertThat(takePhases.invoke(null, 0L, null, ByteArray(1))).isEqualTo(0)
    assertThat(itemTopos.invoke(null, 0L, longArrayOf(1L), null, null)).isEqualTo(0)
    assertThat(itemTopos.invoke(null, 0L, null, LongArray(1), IntArray(1))).isEqualTo(0)
    assertThat(
        measureHeights.invoke(null, 0L, null, 0, 1, 100, 1f, 1f, false, false, false, IntArray(1))
      )
      .isEqualTo(0)
    assertThat(setFallback.invoke(null, false, null)).isEqualTo(false)
    assertThat(findById.invoke(null, 0L, "")).isEqualTo(-1L)

    // Subsequent JNI calls on the same thread must succeed without CheckJNI/pending-exception errors.
    StateStore().use { store ->
      store.setState("after_null_jni", "ok")
      assertThat(store.getState("after_null_jni")).isEqualTo("ok")
    }
  }
}
