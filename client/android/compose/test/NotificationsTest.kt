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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux

import android.app.Activity
import android.app.NotificationManager
import android.content.Intent
import android.os.Bundle
import android.os.Looper
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.protocol.Action
import com.google.aetherux.protocol.Command
import com.google.aetherux.protocol.CommandType
import com.google.aetherux.protocol.LiteralValue
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.NotificationsParams as ProtoNotificationsParams
import com.google.aetherux.protocol.SetStateParams
import com.google.aetherux.protocol.UINode
import com.google.aetherux.push.fcm.FcmMessagingService
import com.google.aetherux.push.fcm.PushFcm
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthAccountInfo
import com.google.aetherux.render.AuthParams
import com.google.aetherux.render.AuthPolicy
import com.google.aetherux.render.AuthResult
import com.google.aetherux.render.Credential
import com.google.aetherux.render.CredentialProvider
import com.google.aetherux.render.CredentialRequest
import com.google.aetherux.render.Intents
import com.google.aetherux.render.Json
import com.google.aetherux.render.JsonNumber
import com.google.aetherux.render.NotificationPermissionRequester
import com.google.aetherux.render.Notifications
import com.google.aetherux.render.NotificationsChannelConfig
import com.google.aetherux.render.NotificationsPolicy
import com.google.aetherux.render.RuntimeEnv
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.findProtoAction
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.urlConnectionFactory
import com.google.api.expr.v1alpha1.Constant
import com.google.api.expr.v1alpha1.Expr
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.json.JSONObject
import org.junit.After
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * Push notifications unit & conformance tests (`STATE_SEMANTICS.md` §25):
 * - Cross-platform tap-routing corpus
 *   (`conformance/testdata/notifications_tap_routing_corpus.json`)
 * - `NotificationsPolicy.fromBundle` wire decoding (convention defaults & custom
 *   channels/endpoints)
 * - API 26+ `NotificationChannel` creation (`min`, `low`, `default`, `high`)
 * - `REQUEST_PERMISSION` gesture gating, untrusted refusal, and Android 13+ state transitions
 * - Authenticated `REGISTER` & `UNREGISTER`, FCM token rotation, and account switch (`A -> B`)
 * - Foreground `"action"` (`onNotification` `$event`) vs `"banner"` (`PushFcm` OS banner +
 *   `PendingIntent` tap routing)
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class NotificationsTest {

  private data class CapturedHttpRequest(
    val url: String,
    val method: String,
    val authorization: String?,
    val contentType: String?,
    val body: String,
  )

  private class RecordingHttpConnection(
    url: URL,
    private val statusCode: Int,
    private val sink: MutableList<CapturedHttpRequest>,
  ) : HttpURLConnection(url) {
    private val out = ByteArrayOutputStream()
    private var recorded = false

    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy(): Boolean = false

    override fun getOutputStream(): OutputStream = out

    override fun getInputStream(): InputStream =
      ByteArrayInputStream("{\"ok\":true}".toByteArray(Charsets.UTF_8))

    override fun getErrorStream(): InputStream =
      ByteArrayInputStream("{\"error\":\"denied\"}".toByteArray(Charsets.UTF_8))

    override fun getResponseCode(): Int {
      if (!recorded) {
        recorded = true
        sink.add(
          CapturedHttpRequest(
            url = url.toString(),
            method = requestMethod,
            authorization = getRequestProperty("Authorization"),
            contentType = getRequestProperty("Content-Type"),
            body = out.toString(Charsets.UTF_8.name()),
          )
        )
      }
      return statusCode
    }
  }

  private lateinit var originalConnectionFactory: (URL) -> HttpURLConnection
  private var originalBaseUrl: String? = null

  @Before
  fun setUp() {
    System.loadLibrary("aether_client_core_shared")
    originalConnectionFactory = urlConnectionFactory
    originalBaseUrl = RuntimeEnv.baseUrl
    val app = RuntimeEnvironment.getApplication()
    PushFcm.uninstall()
    PushFcm.isAppInForegroundOverrideForTest = null
    Notifications.resetForTest(app)
    Auth.provider = null
    Auth.policy = AuthPolicy.CLOSED
    Auth.bindStateStore(null, null, null)
  }

  @After
  fun tearDown() {
    val app = RuntimeEnvironment.getApplication()
    PushFcm.uninstall()
    PushFcm.isAppInForegroundOverrideForTest = null
    Notifications.resetForTest(app)
    Auth.provider = null
    Auth.policy = AuthPolicy.CLOSED
    Auth.bindStateStore(null, null, null)
    urlConnectionFactory = originalConnectionFactory
    RuntimeEnv.baseUrl = originalBaseUrl
  }

  @Test
  fun tapRoutingCorpusMatchesCoreAndAetherIntents() {
    val corpusFile = findRunfile("conformance/testdata/notifications_tap_routing_corpus.json")
    val root = JSONObject(corpusFile.readText())
    val allowedRoutesArr = root.getJSONArray("allowed_routes")
    val allowedRoutes = (0 until allowedRoutesArr.length()).map { allowedRoutesArr.getString(it) }
    val cases = root.getJSONArray("cases")
    assertThat(cases.length()).isAtLeast(8)

    // 1. Replay sequence through StateStore.evaluateNotificationTap directly (shared dedup state).
    var store = StateStore()
    try {
      for (i in 0 until cases.length()) {
        val tc = cases.getJSONObject(i)
        if (tc.optBoolean("reset_deduper", false)) {
          store.close()
          store = StateStore()
        }
        val id = tc.getString("id")
        val coldStart = tc.getBoolean("cold_start")
        val payloadRaw = tc.get("payload")
        val payloadJson =
          when (payloadRaw) {
            is JSONObject -> payloadRaw.toString()
            is String -> payloadRaw
            else -> payloadRaw.toString()
          }
        val expect = tc.getJSONObject("expect")
        val outcome = store.evaluateNotificationTap(payloadJson, allowedRoutes, coldStart)
        assertWithMessage("[$id] decision")
          .that(outcome.decision)
          .isEqualTo(expect.getString("decision"))
        assertWithMessage("[$id] route").that(outcome.route).isEqualTo(expect.getString("route"))
        assertWithMessage("[$id] full_route")
          .that(outcome.fullRoute)
          .isEqualTo(expect.getString("full_route"))
        if (expect.has("title")) {
          assertWithMessage("[$id] title").that(outcome.title).isEqualTo(expect.getString("title"))
        }
        if (expect.has("body")) {
          assertWithMessage("[$id] body").that(outcome.body).isEqualTo(expect.getString("body"))
        }
        if (expect.has("channel")) {
          assertWithMessage("[$id] channel")
            .that(outcome.channel)
            .isEqualTo(expect.getString("channel"))
        }
        if (expect.has("params")) {
          val expectedParams = expect.getJSONObject("params")
          val actualParams = JSONObject(outcome.paramsJson)
          assertWithMessage("[$id] params keys")
            .that(actualParams.keys().asSequence().toSet())
            .isEqualTo(expectedParams.keys().asSequence().toSet())
          for (key in expectedParams.keys()) {
            assertWithMessage("[$id] params.$key")
              .that(actualParams.getString(key))
              .isEqualTo(expectedParams.getString(key))
          }
        }
      }
    } finally {
      store.close()
    }

    // 2. Replay sequence through Intents (extractInitialRoute & handleIntent).
    val policy = NotificationsPolicy(enabled = true, appRoutes = allowedRoutes)
    var intentStore = StateStore()
    try {
      for (i in 0 until cases.length()) {
        val tc = cases.getJSONObject(i)
        if (tc.optBoolean("reset_deduper", false)) {
          intentStore.close()
          intentStore = StateStore()
        }
        val id = tc.getString("id")
        val coldStart = tc.getBoolean("cold_start")
        val payloadRaw = tc.get("payload")
        val payloadJson =
          when (payloadRaw) {
            is JSONObject -> payloadRaw.toString()
            is String -> payloadRaw
            else -> payloadRaw.toString()
          }
        val intent = Intent().putExtra(Intents.EXTRA_AETHER_PAYLOAD, payloadJson)
        val expect = tc.getJSONObject("expect")
        val expectedDecision = expect.getString("decision")
        val expectedFullRoute = expect.getString("full_route")

        if (coldStart) {
          val initial = Intents.extractInitialRoute(intent, intentStore, policy)
          if (expectedDecision == "cold_start") {
            assertWithMessage("[$id] extractInitialRoute")
              .that(initial)
              .isEqualTo(expectedFullRoute)
          } else {
            assertWithMessage("[$id] extractInitialRoute ignored").that(initial).isNull()
          }
        } else {
          val navigated = mutableListOf<String>()
          val handled =
            Intents.handleIntent(
              activity = null,
              intent = intent,
              stateStore = intentStore,
              navigationListener =
                object : NavigationListener {
                  override fun onNavigate(url: String, replace: Boolean) {
                    navigated.add(url)
                  }
                },
              policy = policy,
            )
          if (expectedDecision == "warm_navigate") {
            assertWithMessage("[$id] handleIntent").that(handled).isTrue()
            assertWithMessage("[$id] navigated target")
              .that(navigated)
              .containsExactly(expectedFullRoute)
          } else {
            assertWithMessage("[$id] handleIntent ignored").that(handled).isFalse()
            assertWithMessage("[$id] navigated empty").that(navigated).isEmpty()
          }
        }
      }
    } finally {
      intentStore.close()
    }
  }

  @Test
  fun bundlePolicyDecodingAndAndroidChannelCreation() {
    val app = RuntimeEnvironment.getApplication()
    assertThat(NotificationsPolicy.fromBundle(ByteArray(0))).isEqualTo(NotificationsPolicy.CLOSED)

    val bundleBytes =
      encodeRepositoryBundleWithNotifications(
        enabled = true,
        registerEndpoint = "",
        unregisterEndpoint = "",
        foreground = "action",
        androidTransport = "fcm",
        webVapidPublicKey = "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFg",
        channels =
          listOf(
            NotificationsChannelConfig(
              id = "uploads",
              name = "New uploads",
              importance = "high",
              description = "Channel alerts for new uploads",
            ),
            NotificationsChannelConfig(
              id = "quiet",
              name = "Quiet digest",
              importance = "min",
              description = "",
            ),
          ),
        appRoutes = listOf("/", "/watch"),
      )

    val decoded = NotificationsPolicy.fromBundle(bundleBytes)
    assertThat(decoded.enabled).isTrue()
    assertThat(decoded.registerEndpoint).isEqualTo("/_aether/api/v1/push/register")
    assertThat(decoded.unregisterEndpoint).isEqualTo("/_aether/api/v1/push/unregister")
    assertThat(decoded.foreground).isEqualTo("action")
    assertThat(decoded.androidTransport).isEqualTo("fcm")
    assertThat(decoded.channels).hasSize(2)
    assertThat(decoded.appRoutes).containsExactly("/", "/watch").inOrder()

    StateStore().use { store ->
      Notifications.configure(context = app, policy = decoded, stateStore = store)
      val nm = app.getSystemService(NotificationManager::class.java)
      val createdById = nm.notificationChannels.associateBy { it.id }
      assertThat(createdById.keys)
        .containsAtLeast("uploads", "quiet", Notifications.DEFAULT_CHANNEL_ID)
      assertThat(createdById["uploads"]?.name?.toString()).isEqualTo("New uploads")
      assertThat(createdById["uploads"]?.importance).isEqualTo(NotificationManager.IMPORTANCE_HIGH)
      assertThat(createdById["uploads"]?.description).isEqualTo("Channel alerts for new uploads")
      assertThat(createdById["quiet"]?.importance).isEqualTo(NotificationManager.IMPORTANCE_MIN)
      assertThat(store.getState("sys.notifications.permission")).isEqualTo("default")
      assertThat(store.getState("sys.notifications.registered")).isEqualTo("false")
    }
  }

  @Test
  fun bundleExtrasIntentExtractionSupportsFcmFlatExtras() {
    val innerBundle =
      Bundle().apply {
        putString("id", "n_bundle_1")
        putString("route", "/watch")
        putBundle("params", Bundle().apply { putString("v", "vid99") })
      }
    val intent =
      Intent().apply {
        putExtra(Intents.EXTRA_AETHER_PAYLOAD, innerBundle)
        putExtra("title", "Bundle title")
      }
    val policy = NotificationsPolicy(enabled = true, appRoutes = listOf("/watch"))
    StateStore().use { store ->
      val route = Intents.extractInitialRoute(intent, store, policy)
      assertThat(route).isEqualTo("/watch?v=vid99")
    }
  }

  @Test
  fun sdkJsonCodecIsStrictAndRoundTripsIntentPayloads() {
    // Strict RFC 8259: one value, no trailing content, no lenient syntax.
    for (bad in
      listOf("", "{", "{\"a\":1} x", "{'a':1}", "{a:1}", "[1,]", "01", "1.", "\"\\x\"", "nul")) {
      assertWithMessage(bad).that(Json.parse(bad).isSuccess).isFalse()
    }
    val parsed =
      Json.parseObject(
        " {\"s\":\"a\\\"b\\u00e9\\n\",\"n\":-1.50e3,\"t\":true,\"z\":null,\"l\":[1,{}]} "
      )!!
    assertThat(parsed["s"]).isEqualTo("a\"b\u00e9\n")
    assertThat(parsed["n"]).isEqualTo(JsonNumber("-1.50e3"))
    assertThat(parsed.containsKey("z")).isTrue()
    assertThat(Json.stringify(parsed))
      .isEqualTo("{\"s\":\"a\\\"b\u00e9\\n\",\"n\":-1.50e3,\"t\":true,\"z\":null,\"l\":[1,{}]}")
    assertThat(Json.parseObject("[1]")).isNull()
    assertThat(Json.stringify(listOf(1, 2.5, 3.0, Double.NaN, "\u0001")))
      .isEqualTo("[1,2.5,3,null,\"\\u0001\"]")
    // Notification params flatten to display strings; nulls drop.
    assertThat(Notifications.parseFlatJsonMap("{\"v\":\"x\",\"n\":7,\"b\":false,\"z\":null}"))
      .containsExactly("v", "x", "n", "7", "b", "false")
    assertThat(Notifications.parseFlatJsonMap("not json")).isEmpty()

    // A full envelope passes through untouched; an inner payload is wrapped with title/body.
    val envelope = "{\"aether\":{\"route\":\"/watch\"},\"title\":\"T\"}"
    assertThat(
        Intents.extractPayloadJson(Intent().putExtra(Intents.EXTRA_AETHER_PAYLOAD, envelope))
      )
      .isEqualTo(envelope)
    val wrapped =
      Intents.extractPayloadJson(
        Intent()
          .putExtra(Intents.EXTRA_AETHER_PAYLOAD, "{\"route\":\"/a\\\"b\"}")
          .putExtra("title", "Hi \"you\"")
          .putExtra("body", "")
      )
    assertThat(wrapped)
      .isEqualTo("{\"aether\":{\"route\":\"/a\\\"b\"},\"title\":\"Hi \\\"you\\\"\"}")
    assertThat(Intents.extractPayloadJson(Intent().putExtra(Intents.EXTRA_AETHER_PAYLOAD, "[1]")))
      .isNull()
    val bundled =
      Intents.extractPayloadJson(
        Intent()
          .putExtra(
            Intents.EXTRA_AETHER_PAYLOAD,
            Bundle().apply {
              putString("id", "n1")
              putInt("count", 3)
              putBoolean("silent", true)
            },
          )
      )!!
    val inner = Json.parseObject(bundled)!!["aether"] as Map<*, *>
    assertThat(inner["id"]).isEqualTo("n1")
    assertThat(inner["count"]).isEqualTo(JsonNumber("3"))
    assertThat(inner["silent"]).isEqualTo(true)
  }

  @Test
  fun permissionFlowEnforcesTrustGestureAndUpdatesReadOnlyState() {
    val app = RuntimeEnvironment.getApplication()
    val policy = NotificationsPolicy(enabled = true, appRoutes = listOf("/"))
    var nextGrantResult: Boolean? = false
    Notifications.permissionRequester = NotificationPermissionRequester { nextGrantResult }

    val viewportState = AetherHostState()
    val stateStore = StateStore()
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    try {
      Notifications.configure(
        context = app,
        policy = policy,
        stateStore = stateStore,
        viewportState = viewportState,
      )
      assertThat(stateStore.getState("sys.notifications.permission")).isEqualTo("default")

      val screenBytes = buildNotificationsCommandScreen()
      applySerializedLayout(screenBytes, viewportState, stateStore)
      val vp = viewportState.getRawHandle()
      val btnNode = upbFindById(vp, "req_perm_btn")
      val tapAction = btnNode.findProtoAction(vp, "onTap", viewportState = viewportState)!!

      // 1. Untrusted route: refused silently without running on_success or on_error.
      viewportState.isTrusted = false
      stateStore.setRouteTrusted(false)
      handleProtoAction(
        action = tapAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
        userInitiated = true,
      )
      shadowOf(Looper.getMainLooper()).idle()
      assertThat(stateStore.getState("perm_outcome")).isNull()
      // Drain transient gesture activation recorded by step 1 before testing non-gesture dispatch.
      viewportState.userActivation.consume()

      // 2. Trusted route without user activation: fails immediately with user_activation_required.
      viewportState.isTrusted = true
      stateStore.setRouteTrusted(true)
      handleProtoAction(
        action = tapAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
        userInitiated = false,
      )
      shadowOf(Looper.getMainLooper()).idle()
      assertThat(stateStore.getState("perm_outcome")).isEqualTo("err:user_activation_required")

      // 3. Trusted route WITH gesture, user denies -> permission becomes "denied",
      // on_error("denied").
      nextGrantResult = false
      handleProtoAction(
        action = tapAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
        userInitiated = true,
      )
      shadowOf(Looper.getMainLooper()).idle()
      assertThat(stateStore.getState("sys.notifications.permission")).isEqualTo("denied")
      assertThat(stateStore.getState("perm_outcome")).isEqualTo("err:denied")
      assertThat(Notifications.resolvePermission(app)).isEqualTo("denied")

      // 4. Trusted route WITH gesture, user grants -> permission becomes "granted", on_success.
      nextGrantResult = true
      handleProtoAction(
        action = tapAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
        userInitiated = true,
      )
      shadowOf(Looper.getMainLooper()).idle()
      assertThat(stateStore.getState("sys.notifications.permission")).isEqualTo("granted")
      assertThat(stateStore.getState("perm_outcome")).isEqualTo("ok")
    } finally {
      scope.cancel()
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun authenticatedRegistrationTokenRotationAndAccountSwitchLifecycle() {
    val app = RuntimeEnvironment.getApplication()
    val baseOrigin = "https://app.example.com"
    RuntimeEnv.baseUrl = baseOrigin
    val requests = CopyOnWriteArrayList<CapturedHttpRequest>()
    urlConnectionFactory = { url -> RecordingHttpConnection(url, 200, requests) }

    var activeAccount: AuthAccountInfo? =
      AuthAccountInfo(id = "acct_a", displayName = "Alice", email = "alice@example.com")
    val bobAccount = AuthAccountInfo(id = "acct_b", displayName = "Bob", email = "bob@example.com")
    val allAccounts = listOf(activeAccount!!, bobAccount)

    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = emptyList())
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential? =
          when (activeAccount?.id) {
            "acct_a" -> Credential.bearer("token_for_alice")
            "acct_b" -> Credential.bearer("token_for_bob")
            else -> null
          }

        override fun currentAccount(): AuthAccountInfo? = activeAccount

        override fun accounts(): List<AuthAccountInfo> = allAccounts

        override fun switchAccount(accountId: String?): AuthResult {
          activeAccount = allAccounts.firstOrNull { it.id == accountId }
          return if (activeAccount != null) {
            AuthResult.Success(activeAccount)
          } else {
            AuthResult.Failed("not_found")
          }
        }

        override fun signOut(): AuthResult {
          activeAccount = null
          return AuthResult.Success(null)
        }
      }

    var currentFcmToken = "fcm_token_v1"
    PushFcm.install { currentFcmToken }

    val policy = NotificationsPolicy(enabled = true, appRoutes = listOf("/", "/watch"))
    val viewportState = AetherHostState().apply { serverBaseUrl = baseOrigin }
    val stateStore = StateStore()
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    try {
      viewportState.isTrusted = true
      stateStore.setRouteTrusted(true)
      Notifications.permissionOverrideForTest = { "granted" }
      Notifications.configure(
        context = app,
        policy = policy,
        stateStore = stateStore,
        viewportState = viewportState,
        appVersion = "2.4.0",
      )

      // Before signing in to stateStore, REGISTER fails with "unauthenticated".
      val screenBytes = buildNotificationsCommandScreen()
      applySerializedLayout(screenBytes, viewportState, stateStore)
      val vp = viewportState.getRawHandle()
      val regAction =
        upbFindById(vp, "reg_btn").findProtoAction(vp, "onTap", viewportState = viewportState)!!
      val unregAction =
        upbFindById(vp, "unreg_btn").findProtoAction(vp, "onTap", viewportState = viewportState)!!

      handleProtoAction(
        action = regAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
      )
      shadowOf(Looper.getMainLooper()).idle()
      Notifications.flushForTest()
      shadowOf(Looper.getMainLooper()).idle()
      assertThat(stateStore.getState("reg_outcome")).isEqualTo("err:unauthenticated")
      assertThat(requests).isEmpty()

      // Bind signed-in Alice -> REGISTER posts v1 push endpoint with Alice's bearer token.
      Auth.bindStateStore(stateStore, null)
      assertThat(stateStore.getState("sys.auth.status")).isEqualTo("signed_in")

      handleProtoAction(
        action = regAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
      )
      shadowOf(Looper.getMainLooper()).idle()
      Notifications.flushForTest()
      shadowOf(Looper.getMainLooper()).idle()

      assertThat(stateStore.getState("reg_outcome")).isEqualTo("ok")
      assertThat(stateStore.getState("sys.notifications.registered")).isEqualTo("true")
      assertThat(requests).hasSize(1)
      val initialReg = requests[0]
      assertThat(initialReg.url).isEqualTo("https://app.example.com/_aether/api/v1/push/register")
      assertThat(initialReg.method).isEqualTo("POST")
      assertThat(initialReg.authorization).isEqualTo("Bearer token_for_alice")
      val initialBody = JSONObject(initialReg.body)
      assertThat(initialBody.getString("token")).isEqualTo("fcm_token_v1")
      assertThat(initialBody.getString("platform")).isEqualTo("android")
      assertThat(initialBody.getString("transport")).isEqualTo("fcm")
      assertThat(initialBody.getString("appVersion")).isEqualTo("2.4.0")
      assertThat(initialBody.getString("locale")).isNotEmpty()

      // FCM token rotation -> automatically re-registers fcm_token_v2 under Alice.
      currentFcmToken = "fcm_token_v2"
      PushFcm.onNewToken("fcm_token_v2")
      Notifications.flushForTest()
      shadowOf(Looper.getMainLooper()).idle()

      assertThat(requests).hasSize(2)
      assertThat(requests[1].url).isEqualTo("https://app.example.com/_aether/api/v1/push/register")
      assertThat(requests[1].authorization).isEqualTo("Bearer token_for_alice")
      assertThat(JSONObject(requests[1].body).getString("token")).isEqualTo("fcm_token_v2")
      assertThat(stateStore.getState("sys.notifications.registered")).isEqualTo("true")

      // Account switch Alice -> Bob: MUST unregister under Alice's token FIRST, then register Bob!
      val switchErr =
        Auth.executeAuthCommand(
          op = AuthParams.Op.AUTH_OP_SWITCH_ACCOUNT,
          accountId = "acct_b",
          loginHint = "",
          stateStore = stateStore,
          layoutCache = null,
        )
      assertThat(switchErr).isNull()
      Notifications.flushForTest()
      shadowOf(Looper.getMainLooper()).idle()

      assertThat(requests).hasSize(4)
      val aliceUnreg = requests[2]
      val bobReg = requests[3]
      assertThat(aliceUnreg.url).isEqualTo("https://app.example.com/_aether/api/v1/push/unregister")
      assertThat(aliceUnreg.authorization).isEqualTo("Bearer token_for_alice")
      assertThat(JSONObject(aliceUnreg.body).getString("token")).isEqualTo("fcm_token_v2")

      assertThat(bobReg.url).isEqualTo("https://app.example.com/_aether/api/v1/push/register")
      assertThat(bobReg.authorization).isEqualTo("Bearer token_for_bob")
      assertThat(JSONObject(bobReg.body).getString("token")).isEqualTo("fcm_token_v2")
      assertThat(stateStore.getState("sys.notifications.registered")).isEqualTo("true")

      // Activity recreation: unbind old store, close it, bind a fresh StateStore under Bob ->
      // active registration re-attaches without extra HTTP round-trip and never touches closed
      // store.
      Notifications.unbind(stateStore)
      StateStore().use { recreatedStore ->
        Auth.bindStateStore(recreatedStore, null)
        Notifications.configure(
          context = app,
          policy = policy,
          stateStore = recreatedStore,
          viewportState = viewportState,
          appVersion = "2.4.0",
        )
        assertThat(recreatedStore.getState("sys.notifications.registered")).isEqualTo("true")
        assertThat(requests).hasSize(4)
        Notifications.unbind(recreatedStore)
      }
      // Re-attach original store for the explicit UNREGISTER check below.
      Auth.bindStateStore(stateStore, null)
      Notifications.configure(
        context = app,
        policy = policy,
        stateStore = stateStore,
        viewportState = viewportState,
        appVersion = "2.4.0",
      )
      assertThat(requests).hasSize(4)

      // Explicit UNREGISTER command -> posts unregister under Bob and sets registered = false.
      handleProtoAction(
        action = unregAction,
        stateStore = stateStore,
        scope = scope,
        context = app,
        viewportState = viewportState,
      )
      shadowOf(Looper.getMainLooper()).idle()
      Notifications.flushForTest()
      shadowOf(Looper.getMainLooper()).idle()

      assertThat(requests).hasSize(5)
      assertThat(requests[4].url)
        .isEqualTo("https://app.example.com/_aether/api/v1/push/unregister")
      assertThat(requests[4].authorization).isEqualTo("Bearer token_for_bob")
      assertThat(stateStore.getState("sys.notifications.registered")).isEqualTo("false")
      assertThat(stateStore.getState("unreg_outcome")).isEqualTo("ok")
    } finally {
      scope.cancel()
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun fcmForegroundActionSuppressesBannerAndBannerModePostsNotificationWithTapPendingIntent() {
    val app = RuntimeEnvironment.getApplication()
    val nm = app.getSystemService(NotificationManager::class.java)
    nm.cancelAll()

    val viewportState = AetherHostState()
    val stateStore = StateStore()
    try {
      viewportState.isTrusted = true
      stateStore.setRouteTrusted(true)

      val screenBytes = buildOnNotificationRootScreen()
      applySerializedLayout(screenBytes, viewportState, stateStore)

      // 1. Foreground "action" mode: suppresses OS banner and runs root `onNotification` action.
      val actionPolicy =
        NotificationsPolicy(
          enabled = true,
          foreground = "action",
          channels = listOf(NotificationsChannelConfig(id = "uploads", name = "Uploads")),
          appRoutes = listOf("/", "/watch"),
        )
      Notifications.configure(
        context = app,
        policy = actionPolicy,
        stateStore = stateStore,
        viewportState = viewportState,
      )
      PushFcm.isAppInForegroundOverrideForTest = { true }

      val validPosted =
        PushFcm.onMessageReceived(
          context = app,
          data =
            mapOf(
              "aether" to
                "{\"id\":\"n_fg_1\",\"route\":\"/watch\",\"params\":{\"v\":\"abc123\"},\"channel\":\"uploads\"}"
            ),
          notificationTitle = "Creator uploaded",
          notificationBody = "Watch now",
          hostActivityClass = Activity::class.java,
        )
      shadowOf(Looper.getMainLooper()).idle()

      assertThat(validPosted).isFalse()
      assertThat(shadowOf(nm).allNotifications).isEmpty()
      assertThat(stateStore.getState("notif.id")).isEqualTo("n_fg_1")
      assertThat(stateStore.getState("notif.route")).isEqualTo("/watch")
      assertThat(stateStore.getState("notif.param_v")).isEqualTo("abc123")
      assertThat(stateStore.getState("notif.title")).isEqualTo("Creator uploaded")
      assertThat(stateStore.getState("notif.body")).isEqualTo("Watch now")

      // Foreign route in foreground "action" mode: route cleared to "" and params to {}.
      val foreignPosted =
        PushFcm.onMessageReceived(
          context = app,
          data =
            mapOf(
              "aether" to
                "{\"id\":\"n_fg_2\",\"route\":\"/admin/secret\",\"params\":{\"v\":\"stolen\"}}"
            ),
          notificationTitle = "Alert",
          notificationBody = "Check",
          hostActivityClass = Activity::class.java,
        )
      shadowOf(Looper.getMainLooper()).idle()

      assertThat(foreignPosted).isFalse()
      assertThat(stateStore.getState("notif.id")).isEqualTo("n_fg_2")
      assertThat(stateStore.getState("notif.route")).isEqualTo("")
      assertThat(stateStore.getState("notif.param_v")).isEqualTo("null")

      // 2. Foreground "banner" mode (and FcmMessagingService intent handling): posts OS
      // banner with PendingIntent carrying EXTRA_AETHER_PAYLOAD that routes to `/watch?v=xyz789`.
      val bannerPolicy = actionPolicy.copy(foreground = "banner")
      Notifications.configure(
        context = app,
        policy = bannerPolicy,
        stateStore = stateStore,
        viewportState = viewportState,
      )

      val fcmServiceIntent =
        Intent().apply {
          putExtra(
            "aether",
            "{\"id\":\"n_banner_1\",\"route\":\"/watch\",\"params\":{\"v\":\"xyz789\"},\"channel\":\"uploads\"}",
          )
          putExtra("gcm.notification.title", "Live stream starting")
          putExtra("gcm.notification.body", "Tap to tune in")
        }
      FcmMessagingService.handleMessagingIntent(app, fcmServiceIntent)

      val postedNotifications = shadowOf(nm).allNotifications
      assertThat(postedNotifications).hasSize(1)
      val posted = postedNotifications.single()
      assertThat(posted.channelId).isEqualTo("uploads")
      assertThat(posted.extras.getCharSequence("android.title")?.toString())
        .isEqualTo("Live stream starting")
      assertThat(posted.extras.getCharSequence("android.text")?.toString())
        .isEqualTo("Tap to tune in")

      val tapIntent = shadowOf(posted.contentIntent).savedIntent
      val coldRoute = Intents.extractInitialRoute(tapIntent, stateStore, bannerPolicy)
      assertThat(coldRoute).isEqualTo("/watch?v=xyz789")
      // Second tap on same notification id `n_banner_1` is suppressed by deduplication.
      assertThat(Intents.extractInitialRoute(tapIntent, stateStore, bannerPolicy)).isNull()
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  private fun buildNotificationsCommandScreen(): ByteArray {
    val eventIdent =
      Expr.newBuilder().setIdentExpr(Expr.Ident.newBuilder().setName("\$event")).build()
    val errorExpr =
      Expr.newBuilder()
        .setSelectExpr(Expr.Select.newBuilder().setOperand(eventIdent).setField("error"))
        .build()

    fun setLiteral(key: String, value: String): Command =
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_SET_STATE)
        .setSetStateParams(
          SetStateParams.newBuilder()
            .setKey(key)
            .setValue(LiteralValue.newBuilder().setStringValue(value))
        )
        .build()

    fun setErrorPrefixed(key: String): Command =
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_SET_STATE)
        .setSetStateParams(
          SetStateParams.newBuilder()
            .setKey(key)
            .setValueExpr(
              Expr.newBuilder()
                .setCallExpr(
                  Expr.Call.newBuilder()
                    .setFunction("_+_")
                    .addArgs(
                      Expr.newBuilder().setConstExpr(Constant.newBuilder().setStringValue("err:"))
                    )
                    .addArgs(errorExpr)
                )
            )
        )
        .build()

    fun notifButton(id: String, op: ProtoNotificationsParams.Op, outcomeKey: String): UINode =
      UINode.newBuilder()
        .setId(id)
        .setType(NodeType.NODE_TYPE_BUTTON)
        .addActions(
          Action.newBuilder()
            .setTrigger("onTap")
            .addCommands(
              Command.newBuilder()
                .setType(CommandType.COMMAND_TYPE_NOTIFICATIONS)
                .setNotificationsParams(
                  ProtoNotificationsParams.newBuilder()
                    .setOp(op)
                    .addOnSuccess(setLiteral(outcomeKey, "ok"))
                    .addOnError(setErrorPrefixed(outcomeKey))
                )
            )
        )
        .build()

    val root =
      UINode.newBuilder()
        .setId("root")
        .setType(NodeType.NODE_TYPE_STACK)
        .addChildren(
          notifButton(
            "req_perm_btn",
            ProtoNotificationsParams.Op.NOTIFICATIONS_OP_REQUEST_PERMISSION,
            "perm_outcome",
          )
        )
        .addChildren(
          notifButton(
            "reg_btn",
            ProtoNotificationsParams.Op.NOTIFICATIONS_OP_REGISTER,
            "reg_outcome",
          )
        )
        .addChildren(
          notifButton(
            "unreg_btn",
            ProtoNotificationsParams.Op.NOTIFICATIONS_OP_UNREGISTER,
            "unreg_outcome",
          )
        )
        .build()

    return TestLinker.linkedRoot(root)
  }

  private fun buildOnNotificationRootScreen(): ByteArray {
    val eventIdent =
      Expr.newBuilder().setIdentExpr(Expr.Ident.newBuilder().setName("\$event")).build()

    fun eventField(field: String): Expr =
      Expr.newBuilder()
        .setSelectExpr(Expr.Select.newBuilder().setOperand(eventIdent).setField(field))
        .build()

    val paramVExpr =
      Expr.newBuilder()
        .setSelectExpr(Expr.Select.newBuilder().setOperand(eventField("params")).setField("v"))
        .build()

    fun captureCmd(stateKey: String, expr: Expr): Command =
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_SET_STATE)
        .setSetStateParams(SetStateParams.newBuilder().setKey(stateKey).setValueExpr(expr))
        .build()

    val root =
      UINode.newBuilder()
        .setId("screen_root")
        .setType(NodeType.NODE_TYPE_STACK)
        .addActions(
          Action.newBuilder()
            .setTrigger("onNotification")
            .addCommands(captureCmd("notif.id", eventField("id")))
            .addCommands(captureCmd("notif.route", eventField("route")))
            .addCommands(captureCmd("notif.param_v", paramVExpr))
            .addCommands(captureCmd("notif.title", eventField("title")))
            .addCommands(captureCmd("notif.body", eventField("body")))
        )
        .build()

    return TestLinker.linkedRoot(root)
  }

  private fun encodeRepositoryBundleWithNotifications(
    enabled: Boolean,
    registerEndpoint: String,
    unregisterEndpoint: String,
    foreground: String,
    androidTransport: String,
    webVapidPublicKey: String,
    channels: List<NotificationsChannelConfig>,
    appRoutes: List<String>,
  ): ByteArray {
    fun writeVarint(out: ByteArrayOutputStream, value: Int) {
      var v = value
      while ((v and 0x7F.inv()) != 0) {
        out.write((v and 0x7F) or 0x80)
        v = v ushr 7
      }
      out.write(v)
    }

    fun writeLenField(out: ByteArrayOutputStream, fieldNumber: Int, bytes: ByteArray) {
      writeVarint(out, (fieldNumber shl 3) or 2)
      writeVarint(out, bytes.size)
      out.write(bytes)
    }

    fun writeStringField(out: ByteArrayOutputStream, fieldNumber: Int, s: String) {
      if (s.isEmpty()) return
      writeLenField(out, fieldNumber, s.toByteArray(Charsets.UTF_8))
    }

    val notifOut = ByteArrayOutputStream()
    if (enabled) {
      writeVarint(notifOut, (1 shl 3) or 0)
      writeVarint(notifOut, 1)
    }
    writeStringField(notifOut, 2, registerEndpoint)
    writeStringField(notifOut, 3, unregisterEndpoint)
    writeStringField(notifOut, 4, foreground)
    writeStringField(notifOut, 5, androidTransport)
    for (ch in channels) {
      val chOut = ByteArrayOutputStream()
      writeStringField(chOut, 1, ch.id)
      writeStringField(chOut, 2, ch.name)
      writeStringField(chOut, 3, ch.importance)
      writeStringField(chOut, 4, ch.description)
      writeLenField(notifOut, 6, chOut.toByteArray())
    }
    writeStringField(notifOut, 7, webVapidPublicKey)
    for (route in appRoutes) {
      writeStringField(notifOut, 8, route)
    }

    val appPolicyOut = ByteArrayOutputStream()
    writeLenField(appPolicyOut, 7, notifOut.toByteArray())

    val bundleOut = ByteArrayOutputStream()
    writeLenField(bundleOut, 12, appPolicyOut.toByteArray())
    return bundleOut.toByteArray()
  }

  private fun findRunfile(suffix: String): File {
    val candidates =
      listOfNotNull(
        System.getenv("TEST_SRCDIR")?.let { srcdir ->
          val ws = System.getenv("TEST_WORKSPACE") ?: "__main__"
          File(srcdir, "$ws/$suffix")
        },
        System.getenv("TEST_SRCDIR")?.let { srcdir ->
          File(srcdir).walkTopDown().maxDepth(8).firstOrNull {
            it.path.replace('\\', '/').endsWith(suffix)
          }
        },
        File(suffix),
      )
    return candidates.firstOrNull { it.isFile }
      ?: error("Runfile '$suffix' not found in TEST_SRCDIR=${System.getenv("TEST_SRCDIR")}")
  }
}
