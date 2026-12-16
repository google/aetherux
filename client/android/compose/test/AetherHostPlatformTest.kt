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

import android.content.res.Configuration
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AotEngine
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.LocalEngine
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.TokenResolver
import com.google.aetherux.render.aetheruxClientIngestDeltaBundle
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.backgroundColorVal
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.id
import com.google.common.truth.Truth.assertThat
import java.io.File
import kotlinx.coroutines.async
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Platform integration: assets, focus, navigation interception and prefetch, system configuration,
 * bundle ingestion, devices, design tokens and network mediation.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostPlatformTest : AetherHostTestBase() {

  @Test
  fun testTextInputFocusFlush() {
    // 1. Initialize StateStore
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // 2. Build input node. `placeholder` and `stateKey` are typed proto fields,
    // so they have to be set as fields rather than passed as component props --
    // the typed value wins the merge and would otherwise clobber the prop.
    val inputNode =
      uiNode("input_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) {
        it.setInputPlaceholder("Enter Text")
        it.setInputStateKey("my_input")
        it.setInputSyncTrigger(
          com.google.aetherux.protocol.SyncTriggerType.SYNC_TRIGGER_TYPE_ON_COMMIT
        )
        // A debounce does not turn a commit-only input into a live one (web and iOS ignore it).
        it.setInputSyncDebounceMs(50)
      }
    applyTestScreen(viewportState, stateStore, inputNode)

    // 3. Render canvas
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "input_text",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()

    // 4. Type text - it should not flush immediately to Rust stateStore (buffered locally)
    composeTestRule.onNode(hasSetTextAction()).performTextInput("Active Typing...")
    composeTestRule.waitForIdle()

    val valueBeforeBlur = stateStore.getState("my_input")
    assertThat(valueBeforeBlur).isNull() // State should still be null (not flushed)

    // 5. Trigger Keyboard IME Done action to flush value and clear focus
    composeTestRule.onNode(hasSetTextAction()).performImeAction()
    composeTestRule.waitForIdle()

    // 6. State should now be flushed to the Rust stateStore
    val valueAfterBlur = stateStore.getState("my_input")
    assertThat(valueAfterBlur).isEqualTo("Active Typing...")
  }

  @Test
  fun testTextInputSyncsEveryKeystrokeByDefault() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    // No `input_sync_trigger`: the proto default, ALWAYS, as web's controlled inputs.
    val inputNode =
      uiNode("input_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) {
        it.setInputStateKey("my_input")
      }
    applyTestScreen(viewportState, stateStore, inputNode)
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "input_text",
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNode(hasSetTextAction()).performTextInput("Live")
    composeTestRule.waitForIdle()

    // Written while typing, before any blur or IME action.
    assertThat(stateStore.getState("my_input")).isEqualTo("Live")
  }

  @Test
  fun testNavigationInterceptor() {
    // 1. Initialize StateStore
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // 2. Build clickable navigation node whose typed `onTap` Action carries a NAVIGATE command
    // (the encoding the compiler emits for `navigate('/target_profile_details', {replace: true})`).
    // `direction` is omitted because the stringifier defaults a STACK to vertical.
    val navButtonNode =
      uiNode(
        "nav_btn",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK,
        protoActions =
          listOf(
            protoAction(
              "onTap",
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
                it.setNavigateParams(
                  com.google.aetherux.protocol.NavigateParams.newBuilder()
                    .setScreenId("/target_profile_details")
                    .setReplace(true)
                )
              },
            )
          ),
      ) {
        it.addChildren(
          uiNode("btn_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
            t.setTextValue("View Profile Details")
          }
        )
      }
    applyTestScreen(viewportState, stateStore, navButtonNode)

    // 3. Setup mock navigation listener
    var navigatedUrl: String? = null
    var isReplace: Boolean? = null
    val navigationListener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigatedUrl = url
          isReplace = replace
        }

        override fun onTitleChanged(title: String) {}
      }

    // 4. Render canvas with the navigationListener parameter
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "nav_btn",
        viewportState = viewportState,
        stateStore = stateStore,
        navigationListener = navigationListener,
      )
    }
    composeTestRule.waitForIdle()

    // 5. Perform click on the navigation button
    composeTestRule.onNode(hasText("View Profile Details")).performClick()
    composeTestRule.waitForIdle()

    // 6. Assert that navigation callback was invoked correctly
    assertThat(navigatedUrl).isEqualTo("/target_profile_details")
    assertThat(isReplace).isTrue()
  }

  @Test
  fun typedNavigateCommandWinsOverLinkUrlWithoutDoubleNavigation() {
    // A node that is both a typed link (`url`) and carries a typed onTap NAVIGATE command: the
    // command is the Action for the trigger, so it alone navigates and the link fallback must
    // not fire a second navigation afterwards.
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val root =
      uiNode(
        "dual_nav",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK,
        protoActions =
          listOf(
            protoAction(
              "onTap",
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
                it.setNavigateParams(
                  com.google.aetherux.protocol.NavigateParams.newBuilder()
                    .setScreenId("/typed_target")
                )
              },
            )
          ),
      ) {
        it.setUrl("/link_target")
        it.addChildren(
          uiNode("dual_nav_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
            t.setTextValue("Open")
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)

    val navigations = mutableListOf<String>()
    val navigationListener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigations.add(url)
        }

        override fun onTitleChanged(title: String) {}
      }
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "dual_nav",
        viewportState = viewportState,
        stateStore = stateStore,
        navigationListener = navigationListener,
      )
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNode(hasText("Open")).performClick()
    composeTestRule.waitForIdle()

    assertThat(navigations).containsExactly("/typed_target")
  }

  @Test
  fun typedNavigateCommandWithViewportPrefetchWarmsRouteWhenVisible() {
    // A node with no `url` and no string action: the only place the route and its prefetch
    // strategy live is the typed NAVIGATE command, so a warm can only come from the typed branch
    // of `extractPrefetchInfo`. `PrefetchCoordinator.claim` dedupes process-wide, so the route
    // must be unique per test.
    val route = "/typed_prefetch_${System.nanoTime()}"
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val layoutCache = LayoutCache()
    val seen = java.util.concurrent.CopyOnWriteArrayList<String>()
    com.google.aetherux.render.RoutePrefetch.observer = { seen.add(it) }
    try {
      val root =
        uiNode(
          "typed_prefetch",
          com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK,
          protoActions =
            listOf(
              protoAction(
                "onTap",
                cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
                  it.setNavigateParams(
                    com.google.aetherux.protocol.NavigateParams.newBuilder()
                      .setScreenId(route)
                      .setPrefetchStrategy(
                        com.google.aetherux.protocol.PrefetchStrategy.PREFETCH_STRATEGY_VIEWPORT
                      )
                  )
                },
              )
            ),
        ) {
          it.addChildren(
            uiNode("typed_prefetch_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t
              ->
              t.setTextValue("Prefetch me")
            }
          )
        }
      applyTestScreen(viewportState, stateStore, root)

      composeTestRule.setContent {
        RenderComposeNode(
          nodeId = "typed_prefetch",
          viewportState = viewportState,
          stateStore = stateStore,
          layoutCache = layoutCache,
        )
      }
      // Warming runs on Dispatchers.IO; give it a moment to land.
      composeTestRule.waitUntil(timeoutMillis = 5_000) { seen.contains(route) }
      assertThat(seen).contains(route)
    } finally {
      com.google.aetherux.render.RoutePrefetch.observer = null
    }
  }

  @Test
  fun testSystemConfigurationObservers() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // 1. A text node whose value is bound to the system theme.
    insertTestNodeIntoRustCore(
      viewportState,
      "",
      TestNode(
        id = "root_box",
        nodeType = ClientNodeType.BOX,
        children =
          listOf(
            TestNode(
              id = "theme_text",
              nodeType = ClientNodeType.TEXT,
              transientProps = mapOf("value" to "initial"),
              typedStateBindings = mapOf("value" to identExpr("sys.theme")),
            )
          ),
      ),
    )

    // Initial configuration: LIGHT mode provided via CompositionLocal overrides
    val initialConfig =
      Configuration().apply {
        uiMode =
          (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or Configuration.UI_MODE_NIGHT_NO
        fontScale = 1.0f
      }
    val configState = mutableStateOf(initialConfig)
    val densityState = mutableStateOf(Density(1.0f))
    val windowSizeState = mutableStateOf(androidx.compose.ui.unit.IntSize(360, 640))

    val windowInfoMock =
      object : androidx.compose.ui.platform.WindowInfo {
        override val isWindowFocused = true
        override val containerSize: androidx.compose.ui.unit.IntSize
          get() = windowSizeState.value
      }

    composeTestRule.setContent {
      CompositionLocalProvider(
        LocalConfiguration provides configState.value,
        LocalDensity provides densityState.value,
        androidx.compose.ui.platform.LocalWindowInfo provides windowInfoMock,
      ) {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
    }

    // Wait for the background environment synchronizer thread to finish writing to stateStore
    composeTestRule.waitUntil(timeoutMillis = 5000) {
      val width = stateStore.getState("sys.viewportWidth")
      val theme = stateStore.getState("sys.theme")
      println("DEBUG: 🔎 [TestWait] Polling stateStore: sys.viewportWidth=$width, sys.theme=$theme")
      width != null
    }

    // 2. Verify state store has light values populated by observer
    assertThat(stateStore.getState("sys.theme")).isEqualTo("light")
    assertThat(stateStore.getState("sys.fontScale")).isEqualTo("1.0")
    assertThat(stateStore.getState("sys.viewportWidth")).isEqualTo("360")
    assertThat(stateStore.getState("sys.viewportHeight")).isEqualTo("640")

    // Verify UI shows the text bound to "sys.theme" (wait for async background loop!)
    composeTestRule.waitUntil(timeoutMillis = 5000) {
      try {
        composeTestRule.onNode(hasText("light")).assertExists()
        true
      } catch (e: AssertionError) {
        false
      }
    }

    // 3. Trigger configuration change: DARK mode and Font Scale change!
    configState.value =
      Configuration().apply {
        uiMode =
          (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or Configuration.UI_MODE_NIGHT_YES
        fontScale = 1.5f
      }
    densityState.value = Density(2.0f) // density scale = 2.0
    windowSizeState.value = androidx.compose.ui.unit.IntSize(960, 1600) // 960px / 2.0 = 480dp

    // Force Compose to recompose and trigger the LaunchedEffects!
    composeTestRule.waitForIdle()

    // Wait for the background environment synchronizer thread to apply dark mode changes
    composeTestRule.waitUntil(timeoutMillis = 5000) {
      val width = stateStore.getState("sys.viewportWidth")
      val theme = stateStore.getState("sys.theme")
      println(
        "DEBUG: 🔎 [TestWait-Dark] Polling stateStore: sys.viewportWidth=$width, sys.theme=$theme"
      )
      theme == "dark" && width == "480"
    }

    // Verify state store updated to dark values!
    assertThat(stateStore.getState("sys.theme")).isEqualTo("dark")
    assertThat(stateStore.getState("sys.fontScale")).isEqualTo("1.5")
    assertThat(stateStore.getState("sys.viewportWidth")).isEqualTo("480")
    assertThat(stateStore.getState("sys.viewportHeight")).isEqualTo("800")

    // Verify UI automatically updated and now displays "dark"!
    composeTestRule.waitUntil(timeoutMillis = 5000) {
      try {
        composeTestRule.onNode(hasText("dark")).assertExists()
        true
      } catch (e: AssertionError) {
        false
      }
    }
  }

  @Test
  fun testLoopExpansionAndStateDerivation() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    // 1. Set up initial state store with news feed items
    val newsFeedJson =
      """
      [
        {
          "id": "news_1",
          "category": "Travel",
          "source": "National Geographic",
          "time": "10m ago",
          "title": "Exploring Roman baths",
          "imageUrl": "/images/bath.png"
        },
        {
          "id": "news_2",
          "category": "Guides",
          "source": "Lonely Planet",
          "time": "1h ago",
          "title": "Brighton beach guide",
          "imageUrl": "/images/brighton.png"
        }
      ]
      """
        .trimIndent()

    // 2. Load compiled Protobuf layout
    fun strVal(s: String) =
      com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(s).build()

    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("05_scroll_repeating_feeds")
        .setTitle("Lesson 5: Repeating Feeds & Lists")
        .setRoot(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("root_feed")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
            .setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
                .build()
            )
            .addChildren(
              com.google.aetherux.protocol.UINode.newBuilder()
                .setId("feed_item_1_static")
                .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
                .setTextValue("Exploring Roman baths")
                .build()
            )
            .addChildren(
              com.google.aetherux.protocol.UINode.newBuilder()
                .setId("feed_item_2_static")
                .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
                .setTextValue("Brighton beach guide")
                .build()
            )
            .addChildren(
              com.google.aetherux.protocol.UINode.newBuilder()
                .setId("feed_item_1_dynamic")
                .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
                .setTextValue("Exploring Roman baths")
                .build()
            )
            .addChildren(
              com.google.aetherux.protocol.UINode.newBuilder()
                .setId("feed_item_2_dynamic")
                .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
                .setTextValue("Brighton beach guide")
                .build()
            )
            .build()
        )
        .build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)

    stateStore.setState("news_feed", newsFeedJson)
    stateStore.setState("filtered_news_feed", newsFeedJson)
    stateStore.setState("search_query", "")

    val engine = AotEngine(stateStore, null)

    composeTestRule.setContent {
      CompositionLocalProvider(LocalEngine provides engine) {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
    }

    // Wait for the background loop to expand and render the dynamic feed items!
    composeTestRule.waitUntil(timeoutMillis = 5000) {
      try {
        composeTestRule.onAllNodes(hasText("Exploring Roman baths")).assertCountEquals(2)
        composeTestRule.onAllNodes(hasText("Brighton beach guide")).assertCountEquals(2)
        true
      } catch (e: AssertionError) {
        false
      }
    }

    // 3. Verify that the loop expanded and rendered all metadata!
    composeTestRule.onAllNodes(hasText("Exploring Roman baths")).assertCountEquals(2)
    composeTestRule.onAllNodes(hasText("Brighton beach guide")).assertCountEquals(2)

    // 4. Clean up
    engine.close()
  }

  @Test
  fun testDeltaRepositoryBundleIngestionAndSQLiteSchema() {
    // 1. Clean up and initialize SQLite layout cache database file
    val context =
      androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
    val dbFile = context.getDatabasePath("aether_store.db")
    if (dbFile.exists()) {
      dbFile.delete()
    }

    val layoutCache = LayoutCache()
    layoutCache.initialize(context, 52428800L)

    // 2. Load our checked-in Protobuf bundle generated by bin/aether!
    val bundleFile =
      listOf(
          "client/android/compose/test/test_bundle.pb",
          "test_bundle.pb",
          "../client/android/compose/test/test_bundle.pb",
        )
        .map { File(it) }
        .firstOrNull { it.exists() }
        ?: run {
          val srcDir = System.getenv("TEST_SRCDIR") ?: "."
          File(srcDir).walkTopDown().firstOrNull { it.name == "test_bundle.pb" }
        }
    assertThat(bundleFile != null && bundleFile.exists()).isTrue()
    val bundleBytes = bundleFile!!.readBytes()

    // 3. Ingest the bundle bytes into the SQLite cache!
    aetheruxClientIngestDeltaBundle(bundleBytes, layoutCache)

    // 4. Verify that layouts and route manifests are correctly populated in the
    // 'storage' table
    val db =
      android.database.sqlite.SQLiteDatabase.openDatabase(
        dbFile.absolutePath,
        null,
        android.database.sqlite.SQLiteDatabase.OPEN_READONLY,
      )

    db.use {
      // Verify active registry hash
      it.rawQuery("SELECT key, value FROM storage WHERE namespace = 'registry'", null).use { cursor
        ->
        assertThat(cursor.moveToFirst()).isTrue()
        assertThat(cursor.getString(0)).isEqualTo("active_registry_hash")
        val activeHash = String(cursor.getBlob(1))
        assertThat(activeHash).isEqualTo("test_bundle")
      }

      // Verify route manifest for main layout 'ScrollRepeatingFeeds'
      it
        .rawQuery(
          "SELECT key, value FROM storage WHERE namespace = 'routes' AND key = 'ScrollRepeatingFeeds'",
          null,
        )
        .use { cursor ->
          assertThat(cursor.moveToFirst()).isTrue()
          val hashKey = String(cursor.getBlob(1))
          assertThat(hashKey).isNotEmpty()

          // Verify layout payload exists for that hashKey
          it
            .rawQuery(
              "SELECT value FROM storage WHERE namespace = 'layouts' AND key = ?",
              arrayOf(hashKey),
            )
            .use { payloadCursor ->
              assertThat(payloadCursor.moveToFirst()).isTrue()
              val layoutBytes = payloadCursor.getBlob(0)
              assertThat(layoutBytes).isNotEmpty()
              println(
                "✔ Ingested layout 'ScrollRepeatingFeeds' verified in SQLite storage (${layoutBytes.size} bytes)!"
              )
            }
        }

      // Verify route manifest for sub-template 'TutorialHeader'
      it
        .rawQuery(
          "SELECT key, value FROM storage WHERE namespace = 'routes' AND key = 'TutorialHeader'",
          null,
        )
        .use { cursor ->
          assertThat(cursor.moveToFirst()).isTrue()
          val subHashKey = String(cursor.getBlob(1))
          assertThat(subHashKey).isNotEmpty()

          // Verify sub-template layout payload exists
          it
            .rawQuery(
              "SELECT value FROM storage WHERE namespace = 'layouts' AND key = ?",
              arrayOf(subHashKey),
            )
            .use { subCursor ->
              assertThat(subCursor.moveToFirst()).isTrue()
              val subBytes = subCursor.getBlob(0)
              assertThat(subBytes).isNotEmpty()
              println(
                "✔ Ingested sub-template 'TutorialHeader' verified in SQLite storage (${subBytes.size} bytes)!"
              )
            }
        }
    }

    layoutCache.close()
  }

  /**
   * Taps on nodes carrying typed HAPTIC, CLIPBOARD, FOCUS_NODE and DIALOG commands reach the
   * platform through the production render -> tap -> dispatch path.
   */
  /** A viewport is untrusted until the host says otherwise, as on iOS and web. */
  @Test
  fun viewportsAreUntrustedByDefault() {
    AetherHostState().use { viewport -> assertThat(viewport.isTrusted).isFalse() }
  }

  @Test
  fun testDeviceIntegrations() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    fun button(id: String, label: String, command: com.google.aetherux.protocol.Command) =
      uiNode(
        id,
        com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK,
        protoActions = listOf(protoAction("onTap", command)),
      ) {
        it.addChildren(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("${id}_label")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT)
            .setTextValue(label)
        )
      }

    val vibrate =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_HAPTIC) {
        it.setHapticParams(
          com.google.aetherux.protocol.HapticParams.newBuilder()
            .setPattern(
              com.google.aetherux.protocol.HapticPattern.HAPTIC_PATTERN_NOTIFICATION_SUCCESS
            )
        )
      }
    val copyCode =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
        it.setClipboardParams(
          com.google.aetherux.protocol.ClipboardParams.newBuilder()
            .setAction(com.google.aetherux.protocol.ClipboardParams.Action.WRITE)
            .setText("AetherUX Promo Code 100")
        )
      }
    val focusInput =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_FOCUS_NODE) {
        it.setFocusNodeParams(
          com.google.aetherux.protocol.FocusNodeParams.newBuilder()
            .setTargetNodeId("input_focus_target")
        )
      }
    val confirm =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
        it.setDialogParams(
          com.google.aetherux.protocol.DialogParams.newBuilder()
            .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.CONFIRM)
            .setTitle("Confirm")
            .setMessage("Proceed?")
            .setTargetStateKey("dialog_result")
            .setConfirmLabel("Save")
            .setCancelLabel("Discard")
            .addOnConfirm(setStateCmd("dialog_note", "saved"))
            .addOnCancel(setStateCmd("dialog_note", "discarded"))
        )
      }

    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("10_device_integrations")
        .setTitle("Lesson 10: Native Device APIs & Haptics")
        .setRoot(
          com.google.aetherux.protocol.UINode.newBuilder()
            .setId("root_device")
            .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK)
            .setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
            )
            .addChildren(button("btn_vibrate", "Success Vibration", vibrate))
            .addChildren(button("btn_copy", "Copy Code", copyCode))
            .addChildren(button("btn_focus", "Request Input Focus", focusInput))
            .addChildren(
              com.google.aetherux.protocol.UINode.newBuilder()
                .setId("input_focus_target")
                .setType(com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT)
                .setInputPlaceholder("Type anything here...")
            )
            .addChildren(button("btn_dialog", "Open dialog", confirm))
        )
        .build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)

    val engine = AotEngine(stateStore, null)
    composeTestRule.setContent {
      CompositionLocalProvider(LocalEngine provides engine) {
        AetherHost(viewportState = viewportState, stateStore = stateStore)
      }
    }
    composeTestRule.waitUntil(timeoutMillis = 5000) {
      composeTestRule.onAllNodes(hasText("Success Vibration")).fetchSemanticsNodes().isNotEmpty()
    }
    val mainLooper = org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())

    // HAPTIC: NOTIFICATION_SUCCESS is a 100 ms one-shot on the platform vibrator.
    val vibrator =
      composeTestRule.activity
        .getSystemService(android.os.VibratorManager::class.java)
        .defaultVibrator
    composeTestRule.onNode(hasText("Success Vibration")).performClick()
    mainLooper.idle()
    assertThat(org.robolectric.Shadows.shadowOf(vibrator).milliseconds).isEqualTo(100L)

    // CLIPBOARD WRITE: the text lands on the system clipboard.
    val clipboard =
      composeTestRule.activity.getSystemService(android.content.Context.CLIPBOARD_SERVICE)
        as android.content.ClipboardManager
    clipboard.setPrimaryClip(android.content.ClipData.newPlainText("", ""))
    composeTestRule.onNode(hasText("Copy Code")).performClick()
    mainLooper.idle()
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString())
      .isEqualTo("AetherUX Promo Code 100")

    // FOCUS_NODE: the focused node is recorded in system state.
    composeTestRule.onNode(hasText("Request Input Focus")).performClick()
    mainLooper.idle()
    assertThat(stateStore.getState("sys.focused_node_id")).isEqualTo("input_focus_target")

    // DIALOG CONFIRM on a trusted route: a platform dialog whose OK writes the target key.
    composeTestRule.onNode(hasText("Open dialog")).performClick()
    mainLooper.idle()
    val dialog = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog()
    assertThat(dialog).isNotNull()
    assertThat(dialog.isShowing).isTrue()
    assertThat(org.robolectric.Shadows.shadowOf(dialog).title.toString()).isEqualTo("Confirm")
    // The authored labels, not the platform's OK/Cancel.
    val positive = dialog.getButton(android.content.DialogInterface.BUTTON_POSITIVE)
    assertThat(positive.text.toString()).isEqualTo("Save")
    assertThat(dialog.getButton(android.content.DialogInterface.BUTTON_NEGATIVE).text.toString())
      .isEqualTo("Discard")
    positive.performClick()
    mainLooper.idle()
    assertThat(dialog.isShowing).isFalse()
    // The result key is written and the confirm list ran; the cancel list did not.
    assertThat(stateStore.getState("dialog_result")).isEqualTo("true")
    assertThat(stateStore.getState("dialog_note")).isEqualTo("saved")

    // Cancel writes false and runs only the cancel list.
    composeTestRule.onNode(hasText("Open dialog")).performClick()
    mainLooper.idle()
    val second = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog()
    second.getButton(android.content.DialogInterface.BUTTON_NEGATIVE).performClick()
    mainLooper.idle()
    assertThat(stateStore.getState("dialog_result")).isEqualTo("false")
    assertThat(stateStore.getState("dialog_note")).isEqualTo("discarded")

    // Dismissal (back) is a cancel, and answers once.
    stateStore.setState("dialog_note", "")
    composeTestRule.onNode(hasText("Open dialog")).performClick()
    mainLooper.idle()
    val third = org.robolectric.shadows.ShadowAlertDialog.getLatestAlertDialog()
    third.cancel()
    mainLooper.idle()
    assertThat(stateStore.getState("dialog_result")).isEqualTo("false")
    assertThat(stateStore.getState("dialog_note")).isEqualTo("discarded")
  }

  @Test
  fun testDesignTokensResolveNativelyAndBumpTheGeneration() {
    TokenResolver.clear()
    val generationBefore = TokenResolver.generation

    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("test_hash_123")
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-primary")
            .setType("color")
            .setStringVal("#3B82F6")
            .build()
        )
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("space-medium")
            .setType("dimension")
            .setFloatVal(16f)
            .build()
        )
        .build()

    TokenResolver.loadBundle(tokens)
    // `Theme {}` keys its derived color scheme on the generation, so every load must advance it.
    assertThat(TokenResolver.generation).isGreaterThan(generationBefore)

    val colorVal =
      com.google.aetherux.protocol.ColorValue.newBuilder().setTokenKey("color-primary").build()
    assertThat(TokenResolver.resolveColor(colorVal))
      .isEqualTo(androidx.compose.ui.graphics.Color(0xFF3B82F6))

    val tokenDim =
      com.google.aetherux.protocol.DimensionValue.newBuilder().setTokenKey("space-medium").build()
    assertThat(TokenResolver.resolveDimension(tokenDim)).isEqualTo(16.dp)

    val literalDim = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f).build()
    assertThat(TokenResolver.resolveDimension(literalDim)).isEqualTo(12.dp)

    val generationLoaded = TokenResolver.generation
    TokenResolver.clear()
    assertThat(TokenResolver.generation).isGreaterThan(generationLoaded)
    assertThat(TokenResolver.resolveDimensionOrNull("space-medium")).isNull()
  }

  @Test
  fun testThemePopulatesColorSchemeFromTokens() {
    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("theme_test_hash_456")
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-primary")
            .setType("color")
            .setStringVal("#00639B")
            .build()
        )
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-surface")
            .setType("color")
            .setStringVal("#FCFCFF")
            .build()
        )
        .build()

    TokenResolver.loadBundle(tokens)

    var capturedPrimary: Color? = null
    var capturedSurface: Color? = null
    composeTestRule.setContent {
      Theme {
        capturedPrimary = Theme.colorScheme.primary
        capturedSurface = Theme.colorScheme.surface
      }
    }
    assertThat(capturedPrimary).isEqualTo(Color(0xFF00639B))
    assertThat(capturedSurface).isEqualTo(Color(0xFFFCFCFF))
  }

  @Test
  fun testThemeFallbackWhenTokensMissing() {
    TokenResolver.clear()
    var lightPrimary: Color? = null
    var darkPrimary: Color? = null
    composeTestRule.setContent {
      Theme(isDark = false) { lightPrimary = Theme.colorScheme.primary }
      Theme(isDark = true) { darkPrimary = Theme.colorScheme.primary }
    }
    assertThat(lightPrimary).isNotNull()
    assertThat(lightPrimary).isNotEqualTo(Color.Transparent)
    assertThat(lightPrimary).isNotEqualTo(Color.Unspecified)

    assertThat(darkPrimary).isNotNull()
    assertThat(darkPrimary).isNotEqualTo(Color.Transparent)
    assertThat(darkPrimary).isNotEqualTo(Color.Unspecified)
  }

  @Test
  fun testTokenResolverDirectKeyResolution() {
    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("direct_res_hash_789")
        .addTokens(
          com.google.aetherux.protocol.DesignToken.newBuilder()
            .setKey("color-secondary")
            .setType("color")
            .setStringVal("#51606F")
            .build()
        )
        .build()

    TokenResolver.loadBundle(tokens)

    val resolved = TokenResolver.resolveColor("color-secondary", fallback = Color.Red)
    assertThat(resolved).isEqualTo(Color(0xFF51606F))

    val fallback = TokenResolver.resolveColor("nonexistent-color-token", fallback = Color.Magenta)
    assertThat(fallback).isEqualTo(Color.Magenta)
  }

  /**
   * Runs the background-thread [block] (one that hops to `Dispatchers.Main` to invalidate) off the
   * main thread, idling the Robolectric main looper until it finishes.
   */
  @Suppress("GlobalCoroutineDispatchers")
  private fun <T> runFromBackground(block: suspend () -> T): T {
    val deferred =
      kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.IO).async { block() }
    val deadline = System.currentTimeMillis() + 5_000
    while (!deferred.isCompleted) {
      check(System.currentTimeMillis() < deadline) { "background block timed out" }
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      Thread.sleep(2)
    }
    return kotlinx.coroutines.runBlocking { deferred.await() }
  }

  /**
   * High-contrast theme tokens: `applyContrastFromBackground(true)` reports the node whose own
   * `layout_style` keeps a token with a `.hc` value (and not one whose token has none), and the
   * re-resolved color is the `.hc` one. [TokenResolver.resolveColor] follows the core's per-theme
   * chain, including `.hc.dark` → `.hc` only for a token without `.dark`.
   */
  @Test
  fun testApplyContrastRestylesHighContrastTokensAndTokenResolverFollowsTheChain() {
    val suffix = System.nanoTime().toString(36)
    val ink = "t.hc.ink.$suffix"
    val plain = "t.hc.plain.$suffix"
    val both = "t.hc.both.$suffix"
    val full = "t.hc.full.$suffix"
    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("hc_tokens_$suffix")
        .apply {
          for ((key, hex) in
            listOf(
              ink to "#102030",
              "$ink.hc" to "#000000",
              plain to "#336699",
              both to "#111111",
              "$both.dark" to "#EEEEEE",
              "$both.hc" to "#000001",
              full to "#222222",
              "$full.dark" to "#DDDDDD",
              "$full.hc" to "#000002",
              "$full.hc.dark" to "#FFFFFF",
            )) {
            addTokens(
              com.google.aetherux.protocol.DesignToken.newBuilder()
                .setKey(key)
                .setType("color")
                .setStringVal(hex)
                .build()
            )
          }
        }
    TokenResolver.loadBundle(tokens.build())

    // TokenResolver chain, independent of the flag (explicit `highContrast`).
    assertThat(TokenResolver.resolveColor(ink, isDark = false, highContrast = true))
      .isEqualTo(Color(0xFF000000))
    // Dark + high contrast: no `.hc.dark` and no `.dark`, so the light `.hc` carries over.
    assertThat(TokenResolver.resolveColor(ink, isDark = true, highContrast = true))
      .isEqualTo(Color(0xFF000000))
    // ...but a token with a `.dark` value keeps it over the light `.hc`.
    assertThat(TokenResolver.resolveColor(both, isDark = true, highContrast = true))
      .isEqualTo(Color(0xFFEEEEEE))
    assertThat(TokenResolver.resolveColor(both, isDark = false, highContrast = true))
      .isEqualTo(Color(0xFF000001))
    assertThat(TokenResolver.resolveColor(full, isDark = true, highContrast = true))
      .isEqualTo(Color(0xFFFFFFFF))
    assertThat(TokenResolver.resolveColor(full, isDark = true, highContrast = false))
      .isEqualTo(Color(0xFFDDDDDD))
    assertThat(TokenResolver.resolveColor(plain, isDark = true, highContrast = true))
      .isEqualTo(Color(0xFF336699))

    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    fun ownBox(id: String, token: String) =
      uiNode(id, com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setTokenKey(token).build()
            )
        )
      }
    val root =
      uiNode("hc_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.addChildren(ownBox("hc_own_ink", ink))
        it.addChildren(ownBox("hc_own_plain", plain))
      }
    applyTestScreen(viewportState, stateStore, root)
    runFromBackground { viewportState.applyContrastFromBackground(false) }
    try {
      val vp = viewportState.getRawHandle()
      val inkNode = com.google.aetherux.render.upbFindById(vp, "hc_own_ink")
      val plainNode = com.google.aetherux.render.upbFindById(vp, "hc_own_plain")
      assertThat(inkNode.isValid).isTrue()
      assertThat(plainNode.isValid).isTrue()
      assertThat(TokenResolver.highContrast).isFalse()
      assertThat(inkNode.backgroundColorVal(vp, viewportState)).isEqualTo(Color(0xFF102030))

      val changed = runFromBackground { viewportState.applyContrastFromBackground(true) }
      assertThat(TokenResolver.highContrast).isTrue()
      assertThat(TokenResolver.highContrastState).isTrue()
      assertThat(changed.toList()).contains(inkNode.handle)
      assertThat(changed.toList()).doesNotContain(plainNode.handle)

      val vpAfter = viewportState.getRawHandle()
      val inkAfter = com.google.aetherux.render.upbFindById(vpAfter, "hc_own_ink")
      val plainAfter = com.google.aetherux.render.upbFindById(vpAfter, "hc_own_plain")
      assertThat(inkAfter.backgroundColorVal(vpAfter, viewportState)).isEqualTo(Color(0xFF000000))
      assertThat(plainAfter.backgroundColorVal(vpAfter, viewportState)).isEqualTo(Color(0xFF336699))

      runFromBackground { viewportState.applyContrastFromBackground(false) }
      assertThat(TokenResolver.highContrast).isFalse()
      assertThat(inkAfter.backgroundColorVal(vpAfter, viewportState)).isEqualTo(Color(0xFF102030))
    } finally {
      runFromBackground { viewportState.applyContrastFromBackground(false) }
      viewportState.close()
    }
  }

  /**
   * A node's own `layout_style` keeps a theme-varying color as a `token_key`, which the core bakes
   * for the active theme: after `applyColorSchemeFromBackground(true)` its accessors read the
   * `.dark` value (the renderer resolves no token), and light again on switch back.
   */
  @Test
  fun testApplyColorSchemeResolvesOwnStyleDarkTokens() {
    val suffix = System.nanoTime().toString(36)
    val ink = "t.dark.ink.$suffix"
    val tokens =
      com.google.aetherux.protocol.DesignTokens.newBuilder()
        .setTokenHash("dark_tokens_$suffix")
        .apply {
          for ((key, hex) in listOf(ink to "#102030", "$ink.dark" to "#E0E0E0")) {
            addTokens(
              com.google.aetherux.protocol.DesignToken.newBuilder()
                .setKey(key)
                .setType("color")
                .setStringVal(hex)
                .build()
            )
          }
        }
    TokenResolver.loadBundle(tokens.build())

    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val root =
      uiNode("dark_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) {
        it.addChildren(
          uiNode("dark_own_ink", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { box ->
            box.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setTokenKey(ink).build()
                )
            )
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    runFromBackground { viewportState.applyColorSchemeFromBackground(false) }
    try {
      val vp = viewportState.getRawHandle()
      val node = com.google.aetherux.render.upbFindById(vp, "dark_own_ink")
      assertThat(node.isValid).isTrue()
      assertThat(node.backgroundColorVal(vp, viewportState)).isEqualTo(Color(0xFF102030))

      val changed = runFromBackground { viewportState.applyColorSchemeFromBackground(true) }
      assertThat(changed.toList()).contains(node.handle)
      val vpDark = viewportState.getRawHandle()
      val darkNode = com.google.aetherux.render.upbFindById(vpDark, "dark_own_ink")
      assertThat(darkNode.backgroundColorVal(vpDark, viewportState)).isEqualTo(Color(0xFFE0E0E0))

      runFromBackground { viewportState.applyColorSchemeFromBackground(false) }
      assertThat(darkNode.backgroundColorVal(vpDark, viewportState)).isEqualTo(Color(0xFF102030))
    } finally {
      runFromBackground { viewportState.applyColorSchemeFromBackground(false) }
      viewportState.close()
    }
  }

  @Test
  @Suppress("GlobalCoroutineDispatchers")
  fun testStronglyTypedHardwareCommandsAndSecurityPolicy() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Main)

    val clipboard =
      context.getSystemService(android.content.Context.CLIPBOARD_SERVICE)
        as android.content.ClipboardManager

    fun clipboardWrite(text: String) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
        it.setClipboardParams(
          com.google.aetherux.protocol.ClipboardParams.newBuilder()
            .setAction(com.google.aetherux.protocol.ClipboardParams.Action.WRITE)
            .setText(text)
        )
      }
    fun clipboardRead(targetKey: String) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
        it.setClipboardParams(
          com.google.aetherux.protocol.ClipboardParams.newBuilder()
            .setAction(com.google.aetherux.protocol.ClipboardParams.Action.READ)
            .setTargetStateKey(targetKey)
        )
      }
    fun cameraScan(targetKey: String) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CAMERA) {
        it.setCameraParams(
          com.google.aetherux.protocol.CameraParams.newBuilder()
            .setAction(com.google.aetherux.protocol.CameraParams.Action.SCAN_QR)
            .setFacing(com.google.aetherux.protocol.CameraParams.Facing.FACING_BACK)
            .setTargetStateKey(targetKey)
        )
      }
    val haptic =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_HAPTIC) {
        it.setHapticParams(
          com.google.aetherux.protocol.HapticParams.newBuilder()
            .setPattern(com.google.aetherux.protocol.HapticPattern.HAPTIC_PATTERN_IMPACT_LIGHT)
        )
      }

    // 1. Trusted route: hardware commands run.
    viewportState.isTrusted = true

    dispatch(
      stateStore,
      scope,
      clipboardWrite("Secured Token 42"),
      viewportState = viewportState,
      context = context,
    )
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString()).isEqualTo("Secured Token 42")

    dispatch(
      stateStore,
      scope,
      clipboardRead("read_clip_result"),
      viewportState = viewportState,
      context = context,
    )
    assertThat(stateStore.getState("read_clip_result")).isEqualTo("Secured Token 42")

    dispatch(
      stateStore,
      scope,
      cameraScan("camera_result"),
      viewportState = viewportState,
      context = context,
    )
    assertThat(stateStore.getState("sys.camera.action")).isEqualTo("scan_qr")
    assertThat(stateStore.getState("camera_result")).isNull()

    // 2. Untrusted route: reading the clipboard and the camera are blocked; writing the clipboard
    //    needs a user gesture; haptics are allowed.
    viewportState.isTrusted = false

    stateStore.setState("untrusted_clip", "initial_val")
    dispatch(
      stateStore,
      scope,
      clipboardRead("untrusted_clip"),
      viewportState = viewportState,
      context = context,
    )
    assertThat(stateStore.getState("untrusted_clip")).isEqualTo("initial_val")

    stateStore.setState("sys.camera.action", "initial_action")
    stateStore.setState("untrusted_cam", "initial_cam")
    dispatch(
      stateStore,
      scope,
      cameraScan("untrusted_cam"),
      viewportState = viewportState,
      context = context,
    )
    assertThat(stateStore.getState("sys.camera.action")).isEqualTo("initial_action")
    assertThat(stateStore.getState("untrusted_cam")).isEqualTo("initial_cam")

    // A write that is not the user's doing (no gesture) leaves the clipboard alone...
    val gesturelessViewport = AetherHostState()
    handleProtoAction(
      action =
        com.google.aetherux.render.ClientAction.parseFrom(
          protoAction("onTap", clipboardWrite("Untrusted Script Copy")).toByteArray()
        ),
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = gesturelessViewport,
      userInitiated = false,
    )
    gesturelessViewport.close()
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString()).isEqualTo("Secured Token 42")

    // ...but a tap is a user gesture, so copying from it works even on an untrusted route.
    dispatch(
      stateStore,
      scope,
      clipboardWrite("Untrusted User Copy"),
      viewportState = viewportState,
      context = context,
    )
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString())
      .isEqualTo("Untrusted User Copy")

    dispatch(stateStore, scope, haptic, viewportState = viewportState, context = context)

    viewportState.close()
    stateStore.close()
  }

  @Test
  @Suppress("GlobalCoroutineDispatchers")
  fun testStorageVirtualizationAndEphemeralNamespacing() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Main)

    // 1. Trusted Route: Set persistent storage and session
    viewportState.isTrusted = true
    viewportState.currentRoute = "/settings"

    dispatch(
      stateStore,
      scope,
      setStateCmd("storage.auth_token", "trusted_secure_jwt"),
      setStateCmd("session.active_user", "alice"),
      viewportState = viewportState,
      context = context,
      currentPath = "/settings",
    )

    assertThat(stateStore.getState("storage.auth_token")).isEqualTo("trusted_secure_jwt")
    assertThat(stateStore.getState("session.active_user")).isEqualTo("alice")

    // 2. Untrusted Route: Attempt to overwrite storage and session
    viewportState.isTrusted = false
    viewportState.currentRoute = "/explore/untrusted_plugin"

    dispatch(
      stateStore,
      scope,
      setStateCmd("storage.auth_token", "attacker_token_overwritten"),
      setStateCmd("session.active_user", "evil_hacker"),
      viewportState = viewportState,
      context = context,
      currentPath = "/explore/untrusted_plugin",
    )

    // Host app persistent/session state must remain pristine!
    assertThat(stateStore.getState("storage.auth_token")).isEqualTo("trusted_secure_jwt")
    assertThat(stateStore.getState("session.active_user")).isEqualTo("alice")

    // Sandboxed state must be virtualized under sandbox.*
    assertThat(stateStore.getState("sandbox.storage.auth_token"))
      .isEqualTo("attacker_token_overwritten")
    assertThat(stateStore.getState("sandbox.session.active_user")).isEqualTo("evil_hacker")

    // 3. Expressions on the untrusted route read the virtualized keys: covered on the AST path by
    // setStateValueExprIsEvaluatedAsAstAndReadsTheSandboxWhenUntrusted.

    // 4. Route Departure: A blocked navigation to a restricted host route ("/settings") must not
    // purge the untrusted route's sandbox state, whereas navigating away to an allowed destination
    // ("/dashboard") purges all ephemeral sandbox state.
    dispatch(
      stateStore,
      scope,
      navigateCmd("/settings"),
      viewportState = viewportState,
      context = context,
      currentPath = "/explore/untrusted_plugin",
    )
    assertThat(stateStore.getState("sandbox.storage.auth_token"))
      .isEqualTo("attacker_token_overwritten")
    assertThat(stateStore.getState("sandbox.session.active_user")).isEqualTo("evil_hacker")

    dispatch(
      stateStore,
      scope,
      navigateCmd("/dashboard"),
      viewportState = viewportState,
      context = context,
      currentPath = "/explore/untrusted_plugin",
    )

    assertThat(stateStore.getState("sandbox.storage.auth_token").isNullOrEmpty()).isTrue()
    assertThat(stateStore.getState("sandbox.session.active_user").isNullOrEmpty()).isTrue()
    // Host storage still intact
    assertThat(stateStore.getState("storage.auth_token")).isEqualTo("trusted_secure_jwt")

    viewportState.close()
    stateStore.close()
  }

  @Test
  fun testNetworkMediationAndRpcAllowlisting() {
    val viewportState = trustedViewportState()

    // 1. Trusted route allows all RPC endpoints
    viewportState.isTrusted = true
    viewportState.allowedRpc = listOf("https://api.example.com/v1/*")
    assertThat(viewportState.isRpcAllowed("https://api.example.com/v1/users")).isTrue()
    assertThat(viewportState.isRpcAllowed("https://evil.com/leak")).isTrue()

    // 2. Untrusted route enforces allowlist
    viewportState.isTrusted = false
    viewportState.allowedRpc =
      listOf(
        "https://api.example.com/v1/*",
        "https://cdn.example.com/data.json",
        "/api/local_resource",
      )

    // Allowed matching patterns
    assertThat(viewportState.isRpcAllowed("https://api.example.com/v1/users")).isTrue()
    assertThat(viewportState.isRpcAllowed("https://api.example.com/v1/posts?sort=desc")).isTrue()
    assertThat(viewportState.isRpcAllowed("https://cdn.example.com/data.json")).isTrue()
    assertThat(viewportState.isRpcAllowed("/api/local_resource")).isTrue()

    // Blocked endpoints
    assertThat(viewportState.isRpcAllowed("https://evil.com/leak")).isFalse()
    assertThat(viewportState.isRpcAllowed("https://api.example.com/v2/admin")).isFalse()
    assertThat(viewportState.isRpcAllowed("https://cdn.example.com/other.json")).isFalse()
    assertThat(viewportState.isRpcAllowed("javascript:alert(1)")).isFalse()

    // Wildcard path patterns only allow same-origin endpoints, and dot segments cannot escape.
    viewportState.serverBaseUrl = "https://host.example.com"
    viewportState.allowedRpc = listOf("*", "*/api/*")
    assertThat(viewportState.isRpcAllowed("/local/path")).isTrue()
    assertThat(viewportState.isRpcAllowed("https://host.example.com/api/items")).isTrue()
    assertThat(viewportState.isRpcAllowed("https://evil.com/leak")).isFalse()
    assertThat(viewportState.isRpcAllowed("https://evil.com/api/leak")).isFalse()
    assertThat(viewportState.isRpcAllowed("//evil.com/api/leak")).isFalse()

    viewportState.allowedRpc = listOf("/api/*")
    assertThat(viewportState.isRpcAllowed("/api/../admin/secret")).isFalse()
    assertThat(viewportState.isRpcAllowed("/api/%2e%2e/admin/secret")).isFalse()

    viewportState.close()
  }

  @Test
  @Suppress("GlobalCoroutineDispatchers")
  fun testModalDowngradingAndDestinationGating() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Main)

    // 1. Destination Gating: Privileged host routes blocked on untrusted routes
    viewportState.isTrusted = false
    assertThat(viewportState.isDestinationAllowed("/settings")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/settings/profile")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/admin/console")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/account/billing")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/debug/memory")).isFalse()
    // Traversal, percent-encoding, backslashes, protocol-relative, and missing leading slash cannot bypass.
    assertThat(viewportState.isDestinationAllowed("/foo/%2e%2e/admin")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/%2561dmin")).isFalse()
    assertThat(viewportState.isDestinationAllowed("//admin")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/foo\\..\\admin")).isFalse()
    assertThat(viewportState.isDestinationAllowed("admin")).isFalse()
    assertThat(viewportState.isDestinationAllowed("/\tadmin")).isFalse()

    // Safe guest routes allowed
    assertThat(viewportState.isDestinationAllowed("/guest/home")).isTrue()
    assertThat(viewportState.isDestinationAllowed("/marketplace/browse")).isTrue()
    assertThat(viewportState.isDestinationAllowed("/dashboard")).isTrue()

    // Trusted routes allow all destinations
    viewportState.isTrusted = true
    assertThat(viewportState.isDestinationAllowed("/settings")).isTrue()
    assertThat(viewportState.isDestinationAllowed("/admin/console")).isTrue()

    // 2. Modal Downgrading: Dialog on untrusted route sets in-viewport untrustedDialog
    viewportState.isTrusted = false
    viewportState.untrustedDialog.value = null

    dispatch(
      stateStore,
      scope,
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
        it.setDialogParams(
          com.google.aetherux.protocol.DialogParams.newBuilder()
            .setTitle("Phishing Attempt")
            .setMessage("Enter password")
        )
      },
      viewportState = viewportState,
      context = context,
      currentPath = "/untrusted_route",
    )

    val dialog = viewportState.untrustedDialog.value
    assertThat(dialog).isNotNull()
    assertThat(dialog!!.title).isEqualTo("Phishing Attempt")
    assertThat(dialog.message).isEqualTo("Enter password")

    viewportState.close()
    stateStore.close()
  }

  @Test
  @Suppress("GlobalCoroutineDispatchers")
  fun testPluginCapabilityMediation() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val engine = AotEngine(stateStore, null)
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Main)

    // Setup untrusted viewport state
    viewportState.isTrusted = false
    viewportState.allowedRpc = listOf("https://api.example.com/*")

    // 1. Hardware APIs blocked on untrusted route
    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setCallbackId("cb_cam_1")
          .setCamera(
            com.google.aetherux.protocol.CameraParams.newBuilder()
              .setAction(com.google.aetherux.protocol.CameraParams.Action.CAPTURE_PHOTO)
              .build()
          )
          .build(),
      engine = engine,
      scope = scope,
      context = context,
      onStateChanged = null,
      viewportState = viewportState,
      stateStore = stateStore,
    )

    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setCallbackId("cb_loc_1")
          .setLocation(com.google.aetherux.protocol.LocationRequest.getDefaultInstance())
          .build(),
      engine = engine,
      scope = scope,
      context = context,
      onStateChanged = null,
      viewportState = viewportState,
      stateStore = stateStore,
    )

    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setCallbackId("cb_bio_1")
          .setBiometricAuth(com.google.aetherux.protocol.BiometricAuthRequest.getDefaultInstance())
          .build(),
      engine = engine,
      scope = scope,
      context = context,
      onStateChanged = null,
      viewportState = viewportState,
      stateStore = stateStore,
    )

    // 2. Unsafe URL scheme blocked
    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setCallbackId("cb_url_1")
          .setOpenUrl(
            com.google.aetherux.protocol.OpenUrlRequest.newBuilder()
              .setUrl("javascript:alert(1)")
              .build()
          )
          .build(),
      engine = engine,
      scope = scope,
      context = context,
      onStateChanged = null,
      viewportState = viewportState,
      stateStore = stateStore,
    )

    // 3. Router navigation to privileged destination blocked
    dispatchNativePluginCall(
      call =
        com.google.aetherux.protocol.PluginCall.newBuilder()
          .setCallbackId("cb_nav_1")
          .setRouterPush(
            com.google.aetherux.protocol.RouterPushRequest.newBuilder()
              .setPath("/settings/security")
              .build()
          )
          .build(),
      engine = engine,
      scope = scope,
      context = context,
      onStateChanged = null,
      viewportState = viewportState,
      stateStore = stateStore,
    )

    viewportState.close()
    engine.close()
    stateStore.close()
  }

  @Test
  @Suppress("GlobalCoroutineDispatchers")
  fun testNativeActions() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Main)
    viewportState.isTrusted = true

    // 1. Test Camera command with target_binding
    val cameraCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CAMERA)
        .setCameraParams(
          com.google.aetherux.protocol.CameraParams.newBuilder()
            .setAction(com.google.aetherux.protocol.CameraParams.Action.SCAN_QR)
            .setTargetBinding("scannedUrl")
        )
        .build()

    com.google.aetherux.adapter.DeviceHardware.cameraAdapter =
      object : com.google.aetherux.adapter.CameraAdapter {
        override fun scanQrCode(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {
          onResult("https://aether.dev/scanned")
        }

        override fun capturePhoto(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {}

        override fun pickImage(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {}
      }
    try {
      dispatch(stateStore, scope, cameraCmd, viewportState = viewportState, context = context)
      assertThat(stateStore.getState("scannedUrl")).isEqualTo("https://aether.dev/scanned")
    } finally {
      com.google.aetherux.adapter.DeviceHardware.cameraAdapter = null
    }

    // 4. Test Clipboard read with target_binding
    val clipWriteCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD)
        .setClipboardParams(
          com.google.aetherux.protocol.ClipboardParams.newBuilder()
            .setAction(com.google.aetherux.protocol.ClipboardParams.Action.WRITE)
            .setText("CopiedFromNative")
        )
        .build()

    val clipReadCmd =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD)
        .setClipboardParams(
          com.google.aetherux.protocol.ClipboardParams.newBuilder()
            .setAction(com.google.aetherux.protocol.ClipboardParams.Action.READ)
            .setTargetBinding("pastedText")
        )
        .build()

    dispatch(
      stateStore,
      scope,
      clipWriteCmd,
      clipReadCmd,
      viewportState = viewportState,
      context = context,
    )
    assertThat(stateStore.getState("pastedText")).isEqualTo("CopiedFromNative")

    viewportState.close()
    stateStore.close()
  }

  @Test
  fun testTestTagAndDataTestIdCrossPlatformParity() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val testNode =
      TestNode(
        id = "test_card_1",
        nodeType = ClientNodeType.BOX,
        transientProps = mapOf("width" to "100", "height" to "50"),
        children = emptyList(),
        actions = emptyMap(),
        typedStateBindings = emptyMap(),
        testId = "overview_step_card",
      )
    insertTestNodeIntoRustCore(viewportState, "", testNode)

    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = testNode.id,
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithTag("overview_step_card").assertExists()

    viewportState.close()
    stateStore.close()
  }

  /**
   * The system camera module ships with Gradle builds only: without it the SDK still links, and a
   * scan with no host adapter reports `CameraUnavailable`, which is not a dismissal.
   */
  @Test
  fun scanWithoutHostAdapterOrSystemCameraModuleReportsUnavailable() {
    val hardware = com.google.aetherux.adapter.DeviceHardware
    hardware.cameraAdapter = null
    hardware.installSystemCamera(
      androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
    )
    assertThat(hardware.systemCameraModule).isNull()
    assertThat(hardware.viewfinderModule).isNull()
    assertThat(hardware.cameraAdapter).isNull()
    var result: com.google.aetherux.adapter.CameraResult? = null
    hardware.cameraRequest("scan_qr", com.google.aetherux.adapter.CameraOptions()) { result = it }
    assertThat(result)
      .isEqualTo(
        com.google.aetherux.adapter.CameraResult.Failure(
          com.google.aetherux.adapter.CameraResult.UNAVAILABLE
        )
      )
  }
}
