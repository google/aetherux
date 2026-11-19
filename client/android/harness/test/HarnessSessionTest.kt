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

package com.google.aetherux.app

import android.content.Context
import android.os.Looper
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import com.google.aetherux.TestLinker
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.UINode
import com.google.aetherux.render.AppPolicy
import com.google.aetherux.render.CapabilityConsent
import com.google.aetherux.render.HostFunctionCall
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.RouteMode
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.SseClient
import com.google.common.truth.Truth.assertThat
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowToast

/**
 * Harness UI tests for developer-host sessions (`OriginSession`), the "Open <host:port>?"
 * confirmation dialog, remembered answers (`OriginChoices`), capability consent prompts,
 * `aether.devHost.resetOrigins`, and per-session SSE hot reload.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class HarnessSessionTest {

  @get:Rule val composeTestRule = createEmptyComposeRule()

  private lateinit var prevRouteConnectionFactory: (URL) -> HttpURLConnection
  private lateinit var prevSseConnectionFactory: (URL) -> HttpURLConnection
  private lateinit var prevMode: RouteMode
  private lateinit var prevPolicy: AppPolicy

  private val routes = ConcurrentHashMap<String, Pair<ByteArray, String?>>()
  private val routeTokens = ConcurrentHashMap<String, String>()

  /** Routes served without `X-Aether-Token`, the way a deployed (non-`aether dev`) server does. */
  private val productionRoutes = ConcurrentHashMap.newKeySet<String>()
  private val requestedLayouts = Collections.synchronizedList(mutableListOf<String>())
  private val sseStreams = ConcurrentHashMap<String, ScriptedSseStream>()

  @Before
  fun setUp() {
    prevRouteConnectionFactory = RouteResolver.connectionFactory
    prevSseConnectionFactory = SseClient.defaultConnectionFactory
    prevMode = RouteResolver.mode
    prevPolicy = RouteResolver.appPolicy

    val context = ApplicationProvider.getApplicationContext<Context>()
    OriginChoices(context).clear()
    routes.clear()
    routeTokens.clear()
    productionRoutes.clear()
    requestedLayouts.clear()
    sseStreams.clear()

    val hostScreen = textScreen("Host Home")
    MainActivity.bundleBytesForTest = { devHostBundle(mapOf("index" to hostScreen)) }
    routes["http://10.0.2.2:8080/index"] = hostScreen to "1"

    RouteResolver.connectionFactory = { url ->
      // Routes are fetched as their explicit `.pb` page (`RuntimeEnv.resolveRoute`); the fake
      // server keys them by route, as `aether_server` does.
      val key = url.toString().replace(Regex("""\.pb(?=$|[?#])"""), "")
      requestedLayouts.add(key)
      val entry = routes[key]
      if (entry != null) {
        // Every dev server sends its identity; a deployed one sends none.
        val token = if (key in productionRoutes) null else routeTokens[key] ?: DEV_SERVER_TOKEN
        FakeLayoutHttpConnection(url, 200, entry.first, entry.second, token)
      } else {
        FakeLayoutHttpConnection(url, 404, ByteArray(0), null, null)
      }
    }

    SseClient.defaultConnectionFactory = { url ->
      val origin = originOf(url.toString()) ?: url.toString()
      val stream = sseStreams.computeIfAbsent(origin) { ScriptedSseStream() }
      stream.openConnection(url)
    }
  }

  @After
  fun tearDown() {
    for (stream in sseStreams.values) {
      stream.closeAll()
    }
    MainActivity.bundleBytesForTest = null
    RouteResolver.connectionFactory = prevRouteConnectionFactory
    SseClient.defaultConnectionFactory = prevSseConnectionFactory
    RouteResolver.mode = prevMode
    RouteResolver.appPolicy = prevPolicy
  }

  private fun idleUntil(timeoutMs: Long = 5_000, condition: () -> Boolean) {
    composeTestRule.waitUntil(timeoutMs) {
      Shadows.shadowOf(Looper.getMainLooper()).idle()
      condition()
    }
    composeTestRule.waitForIdle()
  }

  private fun textPresent(text: String): Boolean =
    composeTestRule.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

  /**
   * Non-loopback origins ask "Open <host:port>?" with Open trusted / Open untrusted / Cancel.
   * Cancel leaves the host up and remembers nothing; Open trusted opens the session, shows the
   * session bar, and remembers the choice so the next open skips the prompt; Close returns to the
   * host.
   */
  @Test
  fun nonLoopbackOriginConfirmationCancelRememberedTrustAndClose() {
    val foreignUrl = "http://192.168.1.20:3000/app"
    val foreignOrigin = "http://192.168.1.20:3000"
    routes[foreignUrl] = textScreen("Foreign App v1") to "1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }

      // 1. First request shows the confirmation dialog; Cancel opens nothing and remembers nothing.
      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil { textPresent("Open 192.168.1.20:3000?") }
      composeTestRule.onNodeWithText("Open trusted").assertIsDisplayed()
      composeTestRule.onNodeWithText("Open untrusted").assertIsDisplayed()
      composeTestRule.onNodeWithText("Cancel").performClick()
      idleUntil { !textPresent("Open 192.168.1.20:3000?") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession).isNull()
        assertThat(activity.choices.trust(foreignOrigin)).isNull()
      }

      // 2. Request again and choose "Open trusted": opens the session and remembers the choice.
      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil { textPresent("Open 192.168.1.20:3000?") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil {
        textPresent("192.168.1.20:3000 · trusted dev app") && textPresent("Foreign App v1")
      }
      scenario.onActivity { activity ->
        val session = activity.currentSession
        assertThat(session).isNotNull()
        assertThat(session!!.origin).isEqualTo(foreignOrigin)
        assertThat(session.trusted).isTrue()
        assertThat(session.viewportState.isTrusted).isTrue()
        assertThat(activity.choices.trust(foreignOrigin)).isEqualTo(true)
      }

      // 3. Tapping Close in the session bar tears down the session and returns to the host.
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("192.168.1.20:3000 · trusted dev app") }
      scenario.onActivity { assertThat(it.currentSession).isNull() }
      composeTestRule.onNodeWithText("Host Home").assertIsDisplayed()

      // 4. Re-opening the same origin reuses the remembered choice without asking again.
      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil {
        textPresent("192.168.1.20:3000 · trusted dev app") && textPresent("Foreign App v1")
      }
      assertThat(textPresent("Open 192.168.1.20:3000?")).isFalse()
    }
  }

  /**
   * Choosing "Open untrusted" caps the session's routes to untrusted even when the foreign server
   * sends `X-Aether-Trust: 1`, and `aether.devHost.resetOrigins` forgets every remembered answer
   * and closes any open session.
   */
  @Test
  fun openUntrustedCapsRouteTrustAndResetOriginsClearsChoicesAndClosesSession() {
    val foreignUrl = "http://192.168.1.21:3000/app"
    val foreignOrigin = "http://192.168.1.21:3000"
    routes[foreignUrl] = textScreen("Untrusted Foreign App") to "1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }

      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil { textPresent("Open 192.168.1.21:3000?") }
      composeTestRule.onNodeWithText("Open untrusted").performClick()
      idleUntil {
        textPresent("192.168.1.21:3000 · untrusted") && textPresent("Untrusted Foreign App")
      }
      scenario.onActivity { activity ->
        val session = activity.currentSession
        assertThat(session).isNotNull()
        assertThat(session!!.trusted).isFalse()
        assertThat(session.viewportState.isTrusted).isFalse()
        assertThat(activity.choices.trust(foreignOrigin)).isEqualTo(false)
      }

      // Invoking `aether.devHost.resetOrigins` clears remembered choices and closes the session.
      assertThat(HostFunctionRegistry.isRegistered("aether.devHost.resetOrigins")).isTrue()
      HostFunctionRegistry.invoke(
        HostFunctionCall("aether.devHost.resetOrigins", "", emptyMap(), ByteArray(0), ""),
        isTrusted = true,
      )
      idleUntil { !textPresent("192.168.1.21:3000 · untrusted") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession).isNull()
        assertThat(activity.choices.trust(foreignOrigin)).isNull()
      }

      // Opening the same origin again now prompts again.
      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil { textPresent("Open 192.168.1.21:3000?") }
    }
  }

  /** Loopback origins open trusted immediately without showing the confirmation dialog. */
  @Test
  fun loopbackOriginOpensTrustedWithoutConfirmation() {
    val loopbackUrl = "http://127.0.0.1:4000/app"
    routes[loopbackUrl] = textScreen("Loopback App") to "1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }

      scenario.onActivity { assertThat(it.openOriginForTest(loopbackUrl)).isTrue() }
      idleUntil { textPresent("127.0.0.1:4000 · trusted dev app") && textPresent("Loopback App") }
      assertThat(textPresent("Open 127.0.0.1:4000?")).isFalse()
      scenario.onActivity { activity ->
        assertThat(activity.currentSession?.trusted).isTrue()
        assertThat(activity.currentSession?.viewportState?.isTrusted).isTrue()
      }
    }
  }

  /**
   * Capability consent prompts ("Allow <host:port> to <capability>?") remember answers per origin
   * and capability, refuse requests for other origins, and deny pending prompts if the session
   * closes before the developer answers.
   */
  @Test
  fun capabilityConsentPromptsRemembersPerCapabilityAndDeniesOnSessionClose() {
    val foreignUrl = "http://192.168.1.20:3000/app"
    val foreignOrigin = "http://192.168.1.20:3000"
    routes[foreignUrl] = textScreen("Consent App") to "1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }
      scenario.onActivity {
        it.choices.setTrust(foreignOrigin, true)
        assertThat(it.openOriginForTest(foreignUrl)).isTrue()
      }
      idleUntil { textPresent("Consent App") }

      // 1. Camera consent prompt -> Allow -> remembered for a second camera request.
      val cameraResults = Collections.synchronizedList(mutableListOf<Boolean>())
      scenario.onActivity { activity ->
        activity.currentSession!!.viewportState.capabilityConsent?.request(
          foreignOrigin,
          CapabilityConsent.CAPABILITY_CAMERA,
        ) { allowed ->
          cameraResults.add(allowed)
        }
      }
      idleUntil { textPresent("Allow 192.168.1.20:3000 to use the camera?") }
      composeTestRule.onNodeWithText("Allow").performClick()
      idleUntil { cameraResults.size == 1 }
      assertThat(cameraResults).containsExactly(true)

      scenario.onActivity { activity ->
        activity.currentSession!!.viewportState.capabilityConsent?.request(
          foreignOrigin,
          CapabilityConsent.CAPABILITY_CAMERA,
        ) { allowed ->
          cameraResults.add(allowed)
        }
      }
      idleUntil { cameraResults.size == 2 }
      assertThat(cameraResults).containsExactly(true, true)
      assertThat(textPresent("Allow 192.168.1.20:3000 to use the camera?")).isFalse()

      // 2. Clipboard read prompt -> Don't allow -> remembered denial.
      val clipboardResults = Collections.synchronizedList(mutableListOf<Boolean>())
      scenario.onActivity { activity ->
        activity.currentSession!!.viewportState.capabilityConsent?.request(
          foreignOrigin,
          CapabilityConsent.CAPABILITY_CLIPBOARD_READ,
        ) { allowed ->
          clipboardResults.add(allowed)
        }
      }
      idleUntil { textPresent("Allow 192.168.1.20:3000 to read the clipboard?") }
      composeTestRule.onNodeWithText("Don't allow").performClick()
      idleUntil { clipboardResults.size == 1 }
      assertThat(clipboardResults).containsExactly(false)
      scenario.onActivity { activity ->
        assertThat(
            activity.choices.consent(foreignOrigin, CapabilityConsent.CAPABILITY_CLIPBOARD_READ)
          )
          .isEqualTo(false)
      }

      // 3. A request naming another origin is denied outright without prompting.
      val mismatchedOriginResults = Collections.synchronizedList(mutableListOf<Boolean>())
      scenario.onActivity { activity ->
        activity.currentSession!!.viewportState.capabilityConsent?.request(
          "http://evil.example:3000",
          CapabilityConsent.CAPABILITY_LOCATION,
        ) { allowed ->
          mismatchedOriginResults.add(allowed)
        }
      }
      assertThat(mismatchedOriginResults).containsExactly(false)

      // 4. Closing the session while a prompt is up denies the pending request.
      val locationResults = Collections.synchronizedList(mutableListOf<Boolean>())
      scenario.onActivity { activity ->
        activity.currentSession!!.viewportState.capabilityConsent?.request(
          foreignOrigin,
          CapabilityConsent.CAPABILITY_LOCATION,
        ) { allowed ->
          locationResults.add(allowed)
        }
      }
      idleUntil { textPresent("Allow 192.168.1.20:3000 to use your location?") }
      scenario.onActivity { it.closeSession() }
      idleUntil { locationResults.size == 1 }
      assertThat(locationResults).containsExactly(false)
    }
  }

  /**
   * An open session subscribes to its own origin's `/_aether/api/v1/subscribe` SSE stream,
   * refetches its active route on reload events, applies SSE state pushes to the session's state
   * store (not the host's), and disconnects the stream when the session closes.
   */
  @Test
  fun sessionLiveStreamHotReloadsSessionLayoutAndStopsOnClose() {
    val sessionOrigin = "http://127.0.0.1:4000"
    val sessionUrl = "$sessionOrigin/app"
    routes[sessionUrl] = textScreen("Session Hot v1") to "1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }

      scenario.onActivity { assertThat(it.openOriginForTest(sessionUrl)).isTrue() }
      idleUntil { textPresent("Session Hot v1") }

      val sessionStream = sseStreams[sessionOrigin]
      assertThat(sessionStream).isNotNull()
      idleUntil { sessionStream!!.connectCount >= 1 }
      assertThat(sessionStream!!.lastUrl.toString())
        .startsWith("$sessionOrigin/_aether/api/v1/subscribe?")

      // Update the layout on the session server and emit a `file_changed`: the session refetches
      // its route. The reloaded route's state replaces the session's, so the state push comes
      // after.
      routes[sessionUrl] = textScreen("Session Hot v2") to "1"
      sessionStream.sendEvent("file_changed", """{"event":"file_changed","route":"/app"}""")
      idleUntil { textPresent("Session Hot v2") }

      // A `dynamic_state` push lands in the session's store, never the host's.
      sessionStream.sendEvent("message", """{"dynamic_state":{"session_key":"from_session_sse"}}""")
      idleUntil {
        var applied = false
        scenario.onActivity {
          applied = it.currentSession?.stateStore?.getState("session_key") == "from_session_sse"
        }
        applied
      }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession?.stateStore?.getState("session_key"))
          .isEqualTo("from_session_sse")
        assertThat(activity.hostStateStore.getState("session_key")).isNull()
      }

      // Closing the session disconnects its SSE stream.
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("Session Hot v2") && sessionStream.disconnected.get() }
      composeTestRule.onNodeWithText("Host Home").assertIsDisplayed()
    }
  }

  /**
   * `storage.*` values written inside a session persist in SQLite under `origin:<origin>` across
   * closing and reopening that origin's session, stay isolated from the host's `"default"` storage
   * and other origins, and are wiped when `aether.devHost.resetOrigins` runs. Ephemeral `session.*`
   * keys stay in memory only.
   */
  @Test
  fun perOriginPersistentStorageSurvivesReopenStaysIsolatedAndIsClearedByReset() {
    val originA = "http://192.168.1.30:3000"
    val urlA = "$originA/app"
    val originB = "http://192.168.1.31:3000"
    val urlB = "$originB/app"
    routes[urlA] = textScreen("Storage App A") to "1"
    routes[urlB] = textScreen("Storage App B") to "1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }

      scenario.onActivity { activity ->
        activity.hostStateStore.setState("storage.theme", "host_dark")
        assertThat(activity.openOriginForTest(urlA)).isTrue()
      }
      idleUntil { textPresent("Open 192.168.1.30:3000?") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("Storage App A") }

      scenario.onActivity { activity ->
        val storeA = activity.currentSession!!.stateStore
        assertThat(storeA.getState("storage.theme")).isNull()
        storeA.setState("storage.theme", "origin_a_light")
        storeA.setState("session.temp", "ephemeral_a")
      }

      // Close and reopen Origin A: `storage.theme` survives, `session.temp` does not.
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("Storage App A") }
      scenario.onActivity { assertThat(it.openOriginForTest(urlA)).isTrue() }
      idleUntil { textPresent("Storage App A") }
      scenario.onActivity { activity ->
        val storeA2 = activity.currentSession!!.stateStore
        assertThat(storeA2.getState("storage.theme")).isEqualTo("origin_a_light")
        assertThat(storeA2.getState("session.temp")).isNull()
        assertThat(activity.hostStateStore.getState("storage.theme")).isEqualTo("host_dark")
      }

      // Open Origin B: isolated from both Origin A and the host.
      scenario.onActivity {
        it.choices.setTrust(originB, true)
        assertThat(it.openOriginForTest(urlB)).isTrue()
      }
      idleUntil { textPresent("Storage App B") }
      scenario.onActivity { activity ->
        val storeB = activity.currentSession!!.stateStore
        assertThat(storeB.getState("storage.theme")).isNull()
        storeB.setState("storage.theme", "origin_b_solarized")
      }

      // `aether.devHost.resetOrigins` wipes all `origin:*` namespaces while keeping host storage.
      HostFunctionRegistry.invoke(
        HostFunctionCall("aether.devHost.resetOrigins", "", emptyMap(), ByteArray(0), ""),
        isTrusted = true,
      )
      idleUntil { !textPresent("Storage App B") }

      scenario.onActivity { activity ->
        assertThat(activity.hostStateStore.getState("storage.theme")).isEqualTo("host_dark")
        activity.choices.setTrust(originA, true)
        assertThat(activity.openOriginForTest(urlA)).isTrue()
      }
      idleUntil { textPresent("Storage App A") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession!!.stateStore.getState("storage.theme")).isNull()
      }
    }
  }

  /**
   * A QR code's `?_aether_token=<token>` never skips the first "Open <host>?" question; it strips
   * the parameter and binds the origin to the server it names. That server's identity is stable, so
   * a rescan or a restart of the same server opens without asking. Another server at the same
   * address (a different `X-Aether-Token`) is asked about again, and nothing remembered for the old
   * one carries over: not its trust, nor its persisted `storage.*`. A QR code naming another server
   * than the remembered one forgets the same way.
   */
  @Test
  fun qrPairingBindsTheServerAndAnotherServerStartsOver() {
    val foreignOrigin = "http://192.168.1.40:3000"
    val foreignUrl = "$foreignOrigin/app"
    routes[foreignUrl] = textScreen("Paired App A") to "1"
    routeTokens[foreignUrl] = "server-a"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }
      requestedLayouts.clear()

      // 1. First contact through a QR code still asks; the token is bound and stripped.
      scenario.onActivity {
        assertThat(it.openOriginForTest("$foreignUrl?_aether_token=server-a")).isTrue()
      }
      idleUntil { textPresent("Open 192.168.1.40:3000?") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession).isNull()
        assertThat(activity.choices.token(foreignOrigin)).isEqualTo("server-a")
      }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil {
        textPresent("192.168.1.40:3000 · trusted dev app") && textPresent("Paired App A")
      }
      assertThat(requestedLayouts).contains(foreignUrl)
      assertThat(requestedLayouts.any { it.contains("_aether_token") }).isFalse()
      scenario.onActivity { it.currentSession!!.stateStore.setState("storage.note", "from A") }

      // 2. A rescan, then a plain reopen after the same server restarted: no question.
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("Paired App A") }
      scenario.onActivity {
        assertThat(it.openOriginForTest("$foreignUrl?_aether_token=server-a")).isTrue()
      }
      idleUntil { textPresent("Paired App A") }
      assertThat(textPresent("Open 192.168.1.40:3000?")).isFalse()
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("Paired App A") }
      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil { textPresent("Paired App A") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession!!.stateStore.getState("storage.note"))
          .isEqualTo("from A")
      }

      // 3. Another server answers at the same address: asked again, and A's storage is gone.
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("Paired App A") }
      routes[foreignUrl] = textScreen("Other App B") to "1"
      routeTokens[foreignUrl] = "server-b"
      scenario.onActivity { assertThat(it.openOriginForTest(foreignUrl)).isTrue() }
      idleUntil { textPresent("Open 192.168.1.40:3000?") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession).isNull()
        assertThat(activity.choices.trust(foreignOrigin)).isNull()
        assertThat(activity.choices.token(foreignOrigin)).isNull()
      }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("Other App B") }
      scenario.onActivity { activity ->
        assertThat(activity.choices.token(foreignOrigin)).isEqualTo("server-b")
        assertThat(activity.currentSession!!.stateStore.getState("storage.note")).isNull()
      }

      // 4. A QR code naming yet another server forgets B before asking.
      composeTestRule.onNodeWithText("Close").performClick()
      idleUntil { !textPresent("Other App B") }
      scenario.onActivity {
        assertThat(it.openOriginForTest("$foreignUrl?_aether_token=server-c")).isTrue()
      }
      idleUntil { textPresent("Open 192.168.1.40:3000?") }
      scenario.onActivity { activity ->
        assertThat(activity.choices.trust(foreignOrigin)).isNull()
        assertThat(activity.choices.token(foreignOrigin)).isEqualTo("server-c")
      }
    }
  }

  /**
   * A token change noticed by a hot reload of a route the session navigated to (a bare path, not
   * the URL it opened at) still asks again, about that route's absolute URL.
   */
  @Test
  fun tokenChangeOnReloadOfANavigatedRouteAsksAboutItsAbsoluteUrl() {
    val foreignOrigin = "http://192.168.1.41:3000"
    routes["$foreignOrigin/app"] = textScreen("Start Run 1") to "1"
    routeTokens["$foreignOrigin/app"] = "token-run-1"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }
      scenario.onActivity {
        assertThat(it.openOriginForTest("$foreignOrigin/app?_aether_token=token-run-1")).isTrue()
      }
      idleUntil { textPresent("Open 192.168.1.41:3000?") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("Start Run 1") }
      val stream = sseStreams[foreignOrigin]
      assertThat(stream).isNotNull()
      idleUntil { stream!!.connectCount >= 1 }

      // The session's app moved to `/details`; then its server restarts and the source changes.
      routes["$foreignOrigin/details"] = textScreen("Details Run 2") to "1"
      routeTokens["$foreignOrigin/details"] = "token-run-2"
      scenario.onActivity { it.currentSession!!.activePath.value = "/details" }
      stream!!.sendEvent("file_changed", """{"event":"file_changed","route":"/details"}""")

      idleUntil { textPresent("Open 192.168.1.41:3000?") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("Details Run 2") }
      scenario.onActivity { activity ->
        assertThat(activity.currentSession?.url).isEqualTo("$foreignOrigin/details")
        assertThat(activity.choices.token(foreignOrigin)).isEqualTo("token-run-2")
      }
    }
  }

  /**
   * While a session is open, every connection uses a cookie jar of the session's own: none of the
   * host's cookies (even for the host's backend) are sent, and the session's are dropped when it
   * closes and the host's jar comes back.
   */
  @Test
  fun sessionUsesItsOwnCookieJarAndTheHostsComesBack() {
    val hostBackend = java.net.URI("https://api.host.example/")
    val hostJar = java.net.CookieManager()
    hostJar.cookieStore.add(hostBackend, java.net.HttpCookie("host_session", "secret"))
    val previous = java.net.CookieHandler.getDefault()
    java.net.CookieHandler.setDefault(hostJar)
    val sessionUrl = "http://127.0.0.1:4500/app"
    routes[sessionUrl] = textScreen("Cookie App") to "1"
    try {
      ActivityScenario.launch(MainActivity::class.java).use { scenario ->
        idleUntil { textPresent("Host Home") }
        scenario.onActivity { assertThat(it.openOriginForTest(sessionUrl)).isTrue() }
        idleUntil { textPresent("Cookie App") }

        val sessionJar = java.net.CookieHandler.getDefault() as java.net.CookieManager
        assertThat(sessionJar).isNotSameInstanceAs(hostJar)
        assertThat(sessionJar.cookieStore.get(hostBackend)).isEmpty()
        sessionJar.cookieStore.add(hostBackend, java.net.HttpCookie("session_cookie", "x"))

        composeTestRule.onNodeWithText("Close").performClick()
        idleUntil { !textPresent("Cookie App") }
        assertThat(java.net.CookieHandler.getDefault()).isSameInstanceAs(hostJar)
        assertThat(hostJar.cookieStore.get(hostBackend).map { it.name })
          .containsExactly("host_session")
      }
    } finally {
      java.net.CookieHandler.setDefault(previous)
    }
  }

  /**
   * The in-app scanner's `https://aetherux.dev/open#url=…&t=…` (what `AETHER_QR_FORMAT=app` prints)
   * is unwrapped on the device: no request to aetherux.dev, the server it names is bound, and the
   * first contact still asks.
   */
  @Test
  fun inAppOpenLinkIsUnwrappedLocallyAndStillAsks() {
    val origin = "http://192.168.1.44:3000"
    routes["$origin/app"] = textScreen("Linked App") to "1"
    routeTokens["$origin/app"] = "server-l"
    val link = "https://aetherux.dev/open#url=http%3A%2F%2F192.168.1.44%3A3000%2Fapp&t=server-l"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }
      requestedLayouts.clear()
      scenario.onActivity { assertThat(it.openOriginForTest(link)).isTrue() }
      idleUntil { textPresent("Open 192.168.1.44:3000?") }
      scenario.onActivity { assertThat(it.choices.token(origin)).isEqualTo("server-l") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("Linked App") }
      assertThat(requestedLayouts.any { it.contains("aetherux.dev") }).isFalse()
      assertThat(requestedLayouts.any { it.contains("_aether_token") }).isFalse()
    }
  }

  /**
   * An open link the system delivers (a QR code scanned with the phone's camera) opens through the
   * same prompt, which it never skips, even for a loopback origin. Any other URL sent to the app is
   * ignored.
   */
  @Test
  fun systemDeliveredOpenLinkAsksEvenForLoopbackAndOtherUrlsAreIgnored() {
    val context = ApplicationProvider.getApplicationContext<Context>()
    fun viewIntent(uri: String) =
      android.content
        .Intent(context, MainActivity::class.java)
        .setAction(android.content.Intent.ACTION_VIEW)
        .setData(android.net.Uri.parse(uri))
    routes["http://127.0.0.1:4600/app"] = textScreen("Local Linked App") to "1"

    ActivityScenario.launch<MainActivity>(viewIntent("http://192.168.1.45:3000/app")).use {
      idleUntil { textPresent("Host Home") }
      assertThat(textPresent("Open 192.168.1.45:3000?")).isFalse()
      it.onActivity { activity -> assertThat(activity.currentSession).isNull() }
    }

    val link = "aetherux://open?url=http%3A%2F%2F127.0.0.1%3A4600%2Fapp"
    ActivityScenario.launch<MainActivity>(viewIntent(link)).use { scenario ->
      idleUntil { textPresent("Open 127.0.0.1:4600?") }
      scenario.onActivity { assertThat(it.currentSession).isNull() }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("Local Linked App") }
    }
  }

  @Test
  fun openLinksUnwrapToTheDevServerTheyCarry() {
    val lan = "http://192.168.1.46:3000/app"
    val enc = java.net.URLEncoder.encode(lan, "UTF-8")
    assertThat(unwrapOpenLink("https://aetherux.dev/open#url=$enc&t=abc"))
      .isEqualTo("$lan?_aether_token=abc")
    assertThat(unwrapOpenLink("https://AETHERUX.dev/open/?url=$enc")).isEqualTo(lan)
    assertThat(unwrapOpenLink("aetherux://open?url=$enc&t=a%20b"))
      .isEqualTo("$lan?_aether_token=a+b")
    assertThat(unwrapOpenLink(" $lan ")).isEqualTo(lan)
    assertThat(isOpenLink(lan)).isFalse()
    assertThat(isOpenLink("https://aetherux.dev/opener#url=$enc")).isFalse()
    assertThat(isOpenLink("https://aetherux.dev.evil.test/open#url=$enc")).isFalse()
    // An open link without a usable dev server URL is dropped.
    assertThat(unwrapOpenLink("https://aetherux.dev/open")).isNull()
    assertThat(unwrapOpenLink("aetherux://open?url=javascript%3Aalert(1)")).isNull()
    assertThat(unwrapOpenLink("aetherux://open?url=http%3A%2F%2F")).isNull()
  }

  @Test
  fun absoluteSessionUrlJoinsBarePathsToTheSessionOrigin() {
    val origin = "http://192.168.1.42:3000"
    assertThat(absoluteSessionUrl(origin, "/a?b=1")).isEqualTo("$origin/a?b=1")
    assertThat(absoluteSessionUrl(origin, "a")).isEqualTo("$origin/a")
    assertThat(absoluteSessionUrl("$origin/", "/a")).isEqualTo("$origin/a")
    assertThat(absoluteSessionUrl(origin, "https://x.test/y")).isEqualTo("https://x.test/y")
  }

  @Test
  fun productionRouteResolverServesInstalledCopyFirstAndFallsBackToRemoteServerForSdui() {
    val serverOrigin = "http://10.0.2.2:8080"
    val context = ApplicationProvider.getApplicationContext<Context>()
    val cache = com.google.aetherux.render.LayoutCache().apply { initialize(context) }
    com.google.aetherux.render.aetheruxClientIngestDeltaBundle(
      devHostBundle(
        mapOf("index" to textScreen("Bundled Home"), "es/index" to textScreen("Inicio Empaquetado"))
      ),
      cache,
    )
    routes["$serverOrigin/sdui/live"] = textScreen("Remote SDUI Screen") to "1"
    routes["$serverOrigin/index"] = textScreen("Remote Home") to "1"
    requestedLayouts.clear()

    // 1. Installed route is served locally without touching the remote server.
    val localHit = RouteResolver.resolve("/index", cache, serverOrigin)
    assertThat(localHit).isNotNull()
    assertThat(localHit!!.source).isEqualTo(com.google.aetherux.render.ResolvedRoute.Source.LOCAL)
    assertThat(requestedLayouts).isEmpty()

    // 2. Unbundled SDUI route falls back to the remote server.
    val remoteHit = RouteResolver.resolve("/sdui/live", cache, serverOrigin)
    assertThat(remoteHit).isNotNull()
    assertThat(remoteHit!!.source).isEqualTo(com.google.aetherux.render.ResolvedRoute.Source.SERVER)
    assertThat(requestedLayouts).contains("$serverOrigin/sdui/live")

    // 3. With a locale override whose prefixed route is in the bundle (es/index), the local copy
    //    is served immediately without a blocking network call.
    requestedLayouts.clear()
    com.google.aetherux.render.setAppCompatApplicationLocales(
      androidx.core.os.LocaleListCompat.forLanguageTags("es")
    )
    try {
      val esHit = RouteResolver.resolve("/index", cache, serverOrigin)
      assertThat(esHit).isNotNull()
      assertThat(esHit!!.source).isEqualTo(com.google.aetherux.render.ResolvedRoute.Source.LOCAL)
      assertThat(esHit.routeKey).isEqualTo("es/index")
      assertThat(requestedLayouts).isEmpty()

      // 4. With a locale override not in the bundle (fr), the remote server is queried first.
      com.google.aetherux.render.setAppCompatApplicationLocales(
        androidx.core.os.LocaleListCompat.forLanguageTags("fr")
      )
      val frHit = RouteResolver.resolve("/index", cache, serverOrigin)
      assertThat(frHit).isNotNull()
      assertThat(frHit!!.source).isEqualTo(com.google.aetherux.render.ResolvedRoute.Source.SERVER)
      assertThat(requestedLayouts).contains("$serverOrigin/index")
    } finally {
      com.google.aetherux.render.setAppCompatApplicationLocales(
        androidx.core.os.LocaleListCompat.getEmptyLocaleList()
      )
    }
  }

  /**
   * A developer host opens apps under development only: a LAN origin the policy admits through
   * `"*"` that answers without `X-Aether-Token` (a deployed server) is refused after the prompt,
   * the session closes, nothing is remembered for it, and the developer is told why.
   */
  @Test
  fun developerHostRefusesAServerThatIsNotAnAetherDevServer() {
    val origin = "http://192.168.1.50:3000"
    routes["$origin/app"] = textScreen("Deployed App") to "1"
    productionRoutes += "$origin/app"

    ActivityScenario.launch(MainActivity::class.java).use { scenario ->
      idleUntil { textPresent("Host Home") }
      scenario.onActivity { assertThat(it.openOriginForTest("$origin/app")).isTrue() }
      idleUntil { textPresent("Open 192.168.1.50:3000?") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { ShadowToast.getTextOfLatestToast()?.contains("not an Aether dev server") == true }
      assertThat(textPresent("Deployed App")).isFalse()
      scenario.onActivity { activity ->
        assertThat(activity.currentSession).isNull()
        assertThat(activity.choices.trust(origin)).isNull()
      }
      assertThat(requestedLayouts).contains("$origin/app")
    }
  }

  /**
   * A system-delivered open link cannot widen the policy: with `allow: ["local_network"]`, a link
   * to a public origin is ignored, while one to a LAN dev server still asks.
   */
  @Test
  fun systemDeliveredOpenLinkOutsideTheAllowListIsIgnored() {
    MainActivity.bundleBytesForTest = {
      devHostBundle(mapOf("index" to textScreen("Host Home")), allow = listOf("local_network"))
    }
    val context = ApplicationProvider.getApplicationContext<Context>()
    fun viewIntent(uri: String) =
      android.content
        .Intent(context, MainActivity::class.java)
        .setAction(android.content.Intent.ACTION_VIEW)
        .setData(android.net.Uri.parse(uri))
    routes["https://apps.example/app"] = textScreen("Public App") to "1"
    routes["http://192.168.1.51:3000/app"] = textScreen("LAN App") to "1"

    val publicLink = "aetherux://open?url=https%3A%2F%2Fapps.example%2Fapp&t=abc"
    ActivityScenario.launch<MainActivity>(viewIntent(publicLink)).use { scenario ->
      idleUntil { textPresent("Host Home") }
      assertThat(textPresent("Open apps.example:443?")).isFalse()
      scenario.onActivity { activity -> assertThat(activity.currentSession).isNull() }
    }
    assertThat(requestedLayouts.any { it.contains("apps.example") }).isFalse()

    val lanLink = "aetherux://open?url=http%3A%2F%2F192.168.1.51%3A3000%2Fapp"
    ActivityScenario.launch<MainActivity>(viewIntent(lanLink)).use { scenario ->
      idleUntil { textPresent("Open 192.168.1.51:3000?") }
      composeTestRule.onNodeWithText("Open trusted").performClick()
      idleUntil { textPresent("LAN App") }
    }
  }

  private fun textScreen(label: String): ByteArray =
    TestLinker.linkedRoot(
      UINode.newBuilder()
        .setId("root_$label")
        .setType(NodeType.NODE_TYPE_TEXT)
        .setTextValue(label)
        .build()
    )

  /**
   * Serializes a `ProtoRepositoryBundle` for a `dev_host` with `external_routes.allow: [allow]`
   * (`["*"]` by default) and `trust: "per_origin"`, plus [layouts] as trusted installed routes.
   */
  private fun devHostBundle(
    layouts: Map<String, ByteArray>,
    allow: List<String> = listOf("*"),
  ): ByteArray {
    val out = ByteArrayOutputStream()
    fun varint(v: Long) {
      var x = v
      while (x and 0x7FL.inv() != 0L) {
        out.write(((x and 0x7F) or 0x80).toInt())
        x = x ushr 7
      }
      out.write(x.toInt())
    }
    fun bytesField(field: Int, bytes: ByteArray) {
      varint(((field shl 3) or 2).toLong())
      varint(bytes.size.toLong())
      out.write(bytes)
    }
    fun varintField(field: Int, value: Long) {
      varint((field shl 3).toLong())
      varint(value)
    }
    fun nested(build: () -> Unit): ByteArray {
      val saved = out.toByteArray()
      out.reset()
      build()
      val inner = out.toByteArray()
      out.reset()
      out.write(saved)
      return inner
    }
    bytesField(1, "dev_host_test".toByteArray())
    for ((route, tree) in layouts) {
      val template = nested {
        bytesField(1, "lfh_${route.replace('/', '_')}".toByteArray())
        bytesField(3, tree)
        varintField(8, 1)
      }
      val entry = nested {
        bytesField(1, route.toByteArray())
        bytesField(2, template)
      }
      bytesField(4, entry)
    }
    val policy = nested {
      varintField(1, 1) // APP_KIND_DEV_HOST
      for (origin in allow) bytesField(2, origin.toByteArray())
      varintField(3, 1) // EXTERNAL_TRUST_PER_ORIGIN
    }
    bytesField(12, policy)
    return out.toByteArray()
  }

  private class FakeLayoutHttpConnection(
    url: URL,
    private val code: Int,
    private val body: ByteArray,
    private val trustHeader: String?,
    private val tokenHeader: String? = null,
  ) : HttpURLConnection(url) {
    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getResponseCode(): Int = code

    override fun getHeaderField(name: String?): String? =
      when {
        name.equals(RouteResolver.HEADER_TRUST, ignoreCase = true) -> trustHeader
        name.equals(RouteResolver.HEADER_TOKEN, ignoreCase = true) -> tokenHeader
        else -> null
      }

    override fun getInputStream(): InputStream = ByteArrayInputStream(body)
  }

  /**
   * Blocking SSE stream per origin so tests can push `event:` / `data:` frames on demand and verify
   * when the stream is disconnected.
   */
  private class ScriptedSseStream {
    private val queue = LinkedBlockingQueue<String>()
    private val closed = AtomicBoolean(false)
    val disconnected = AtomicBoolean(false)
    @Volatile var connectCount: Int = 0
    @Volatile var lastUrl: URL? = null

    fun sendEvent(event: String, data: String) {
      queue.offer("event: $event\n")
      for (line in data.split('\n')) {
        queue.offer("data: $line\n")
      }
      queue.offer("\n")
    }

    fun closeAll() {
      closed.set(true)
      queue.offer(EOF_MARKER)
    }

    fun openConnection(url: URL): HttpURLConnection {
      connectCount += 1
      lastUrl = url
      disconnected.set(false)
      return object : HttpURLConnection(url) {
        private val connClosed = AtomicBoolean(false)

        override fun connect() {}

        override fun disconnect() {
          if (connClosed.compareAndSet(false, true)) {
            disconnected.set(true)
            queue.offer(EOF_MARKER)
          }
        }

        override fun usingProxy(): Boolean = false

        override fun getResponseCode(): Int = 200

        override fun getInputStream(): InputStream =
          object : InputStream() {
            private var current: ByteArray = ByteArray(0)
            private var pos: Int = 0

            override fun read(): Int {
              val buf = ByteArray(1)
              val n = read(buf, 0, 1)
              return if (n == -1) -1 else buf[0].toInt() and 0xFF
            }

            override fun read(b: ByteArray, off: Int, len: Int): Int {
              while (pos >= current.size) {
                if (closed.get() || connClosed.get()) return -1
                val next = queue.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (next === EOF_MARKER || closed.get() || connClosed.get()) return -1
                current = next.toByteArray(Charsets.UTF_8)
                pos = 0
              }
              val toCopy = minOf(len, current.size - pos)
              System.arraycopy(current, pos, b, off, toCopy)
              pos += toCopy
              return toCopy
            }
          }
      }
    }

    companion object {
      private const val EOF_MARKER = "__EOF__"
    }
  }

  private companion object {
    /** The identity every scripted dev server sends unless a test gives a route its own. */
    const val DEV_SERVER_TOKEN = "test-dev-server"
  }
}
