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

import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthAccountInfo
import com.google.aetherux.render.AuthParams
import com.google.aetherux.render.AuthPolicy
import com.google.aetherux.render.AuthRequestKind
import com.google.aetherux.render.AuthResult
import com.google.aetherux.render.AuthSnapshot
import com.google.aetherux.render.CookieCredentialProvider
import com.google.aetherux.render.Credential
import com.google.aetherux.render.CredentialKind
import com.google.aetherux.render.CredentialProvider
import com.google.aetherux.render.CredentialRequest
import com.google.aetherux.render.OidcCredentialProvider
import com.google.aetherux.render.StateStore
import com.google.common.truth.Truth.assertThat
import org.junit.After
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The credential provider (STATE_SEMANTICS.md §22): which requests carry the user's credentials
 * (the core's attachment rule, through JNI), and one refresh and retry on a 401.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AuthTest : AetherHostTestBase() {

  /** Answers with [code]; keeps the request headers it was given for the test to read. */
  private class RecordingConnection(
    url: java.net.URL,
    private val code: Int,
    private val body: ByteArray = ByteArray(0),
  ) : java.net.HttpURLConnection(url) {
    override fun connect() {}

    override fun disconnect() {}

    override fun usingProxy() = false

    override fun getResponseCode() = code

    override fun getInputStream() = java.io.ByteArrayInputStream(body)
  }

  private class FakeProvider : CredentialProvider {
    val asked = mutableListOf<CredentialRequest>()
    var refreshes = 0

    override fun credentialFor(request: CredentialRequest): Credential? {
      asked += request
      return Credential.bearer("old")
    }

    override fun refresh(request: CredentialRequest, rejected: Credential): Credential? {
      refreshes++
      return Credential.bearer("new")
    }
  }

  private val app = "https://app.example.com"
  private lateinit var provider: FakeProvider

  @Before
  fun installProvider() {
    provider = FakeProvider()
    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = listOf("https://api.example.com"))
    Auth.provider = provider
  }

  @After
  fun removeProvider() {
    Auth.provider = null
    Auth.policy = AuthPolicy.CLOSED
  }

  /** Opens [url] through [Auth.openAuthorized], answering with [codes] in turn. */
  private fun send(
    url: String,
    codes: List<Int>,
    kind: AuthRequestKind = AuthRequestKind.ROUTE,
    trusted: Boolean = true,
    endpointAuth: Int = 0,
    inSession: Boolean = false,
  ): List<RecordingConnection> {
    val opened = mutableListOf<RecordingConnection>()
    Auth.openAuthorized(
      url = url,
      kind = kind,
      appBaseUrl = app,
      trusted = trusted,
      endpointAuth = endpointAuth,
      inSession = inSession,
      open = { RecordingConnection(java.net.URL(url), codes[opened.size]).also { opened += it } },
    )
    return opened
  }

  @Test
  fun appRequestsCarryTheBearerTokenAndRetryOnceOn401() {
    val opened = send("$app/watch?v=1", listOf(401, 200))
    assertThat(opened).hasSize(2)
    assertThat(opened[0].getRequestProperty("Authorization")).isEqualTo("Bearer old")
    assertThat(opened[1].getRequestProperty("Authorization")).isEqualTo("Bearer new")
    assertThat(provider.refreshes).isEqualTo(1)
    assertThat(provider.asked).containsExactly(CredentialRequest(app, CredentialKind.BEARER))

    // The refreshed credential is cached: the next request uses it without asking again.
    val next = send("$app/home", listOf(200))
    assertThat(next.single().getRequestProperty("Authorization")).isEqualTo("Bearer new")
    assertThat(provider.asked).hasSize(1)
  }

  @Test
  fun aSecond401IsTheAnswer() {
    val opened = send("$app/watch", listOf(401, 401))
    assertThat(opened).hasSize(2)
    assertThat(provider.refreshes).isEqualTo(1)
  }

  @Test
  fun authOriginsGetCredentialsAndForeignOriginsDoNot() {
    val api = send("https://api.example.com/feed", listOf(200), kind = AuthRequestKind.RESOURCE)
    assertThat(api.single().getRequestProperty("Authorization")).isEqualTo("Bearer old")

    val foreign = send("https://evil.example/feed", listOf(401), kind = AuthRequestKind.RESOURCE)
    assertThat(foreign.single().getRequestProperty("Authorization")).isNull()
    assertThat(provider.asked).hasSize(1)
    assertThat(provider.refreshes).isEqualTo(0)
  }

  @Test
  fun serverActionsFollowTheirOwnAuthAndTheirRoutesTrust() {
    val none = send("$app/api/ping", listOf(200), kind = AuthRequestKind.SERVER_ACTION)
    assertThat(none.single().getRequestProperty("Authorization")).isNull()

    val session =
      send("$app/api/pay", listOf(200), kind = AuthRequestKind.SERVER_ACTION, endpointAuth = 3)
    assertThat(session.single().getRequestProperty("Authorization")).isEqualTo("Bearer old")
    assertThat(provider.asked.last().kind).isEqualTo(CredentialKind.SESSION)

    val untrusted =
      send(
        "$app/api/pay",
        listOf(200),
        kind = AuthRequestKind.SERVER_ACTION,
        endpointAuth = 2,
        trusted = false,
      )
    assertThat(untrusted.single().getRequestProperty("Authorization")).isNull()
  }

  @Test
  fun sessionsDisabledPoliciesAndNoProviderSendNothing() {
    val inSession = send("$app/home", listOf(200), inSession = true)
    assertThat(inSession.single().getRequestProperty("Authorization")).isNull()

    Auth.policy = AuthPolicy.CLOSED
    assertThat(send("$app/home", listOf(200)).single().getRequestProperty("Authorization")).isNull()

    Auth.policy = AuthPolicy(enabled = true, mode = 2, origins = emptyList())
    Auth.provider = null
    assertThat(send("$app/home", listOf(200)).single().getRequestProperty("Authorization")).isNull()
    assertThat(provider.asked).isEmpty()
  }

  @Test
  fun credentialsNeverPrintTheirValues() {
    assertThat(Credential.bearer("secret").toString()).doesNotContain("secret")
    assertThat(
        Credential(
            headers =
              mapOf(
                "Authorization" to "Bearer test_oauth_SECRET_ACCESS_TOKEN",
                "Cookie" to "SID=SECRET_COOKIE_VALUE",
              ),
            expiresAtMs = 123456L,
          )
          .toString()
      )
      .doesNotContain("SECRET")
  }

  @Test
  fun cookieAndOidcCredentialProvidersWorkAndComputePkceS256Vector() {
    // RFC 7636 Appendix B test vector:
    // verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    // challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    val verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    assertThat(OidcCredentialProvider.pkceCodeChallengeS256(verifier))
      .isEqualTo("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")

    val oidc =
      OidcCredentialProvider(
        issuer = "https://accounts.example.com/",
        clientId = "aether_client_1",
        redirectUri = "https://app.example.com/oauth/callback",
        scopes = listOf("openid", "profile", "email"),
        tokenSupplier = { Credential.bearer("oidc_tok_123") },
        refreshSupplier = { Credential.bearer("oidc_tok_456") },
      )
    val authUrl =
      oidc.buildAuthorizationUrl(
        codeVerifier = verifier,
        state = "st_99",
        loginHint = "ada@example.com",
      )
    assertThat(authUrl)
      .isEqualTo(
        "https://accounts.example.com/authorize?response_type=code" +
          "&client_id=aether_client_1" +
          "&redirect_uri=https%3A%2F%2Fapp.example.com%2Foauth%2Fcallback" +
          "&scope=openid%20profile%20email" +
          "&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM" +
          "&code_challenge_method=S256" +
          "&state=st_99" +
          "&login_hint=ada%40example.com"
      )
    assertThat(
        oidc
          .credentialFor(CredentialRequest(app, CredentialKind.BEARER))
          ?.headers
          ?.get("Authorization")
      )
      .isEqualTo("Bearer oidc_tok_123")

    val cookieProvider = CookieCredentialProvider { origin ->
      if (origin == app) "ae_session=cookie_val_1" else null
    }
    assertThat(
        cookieProvider
          .credentialFor(CredentialRequest(app, CredentialKind.COOKIE))
          ?.headers
          ?.get("Cookie")
      )
      .isEqualTo("ae_session=cookie_val_1")
    assertThat(cookieProvider.credentialFor(CredentialRequest(app, CredentialKind.BEARER))).isNull()
  }

  @Test
  fun postRefresh401MarksSignedOutAndAuthCommandSyncsStateWithoutLeakingTokens() {
    val store = StateStore()
    val secretToken = "test_oauth_ULTRA_SECRET_TOKEN_NEVER_IN_STATE"
    var activeAcct: AuthAccountInfo? =
      AuthAccountInfo(
        id = "u_ada",
        displayName = "Ada Lovelace",
        email = "ada@example.com",
        avatarUrl = "https://example.com/ada.png",
      )
    val allAccts =
      listOf(
        activeAcct!!,
        AuthAccountInfo(id = "u_grace", displayName = "Grace Hopper", email = "grace@example.com"),
      )

    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential =
          Credential.bearer(secretToken)

        override fun refresh(request: CredentialRequest, rejected: Credential): Credential? = null

        override fun currentAccount(): AuthAccountInfo? = activeAcct

        override fun accounts(): List<AuthAccountInfo> = allAccts

        override fun switchAccount(accountId: String?): AuthResult {
          activeAcct = allAccts.firstOrNull { it.id == accountId }
          return if (activeAcct != null) AuthResult.Success(activeAcct)
          else AuthResult.Failed("unknown_account")
        }

        override fun signOut(): AuthResult {
          activeAcct = null
          return AuthResult.Success(null)
        }
      }

    var accountChangeCount = 0
    Auth.bindStateStore(store, null) { accountChangeCount++ }
    assertThat(store.getState("sys.auth.status")).isEqualTo("signed_in")
    assertThat(accountChangeCount).isEqualTo(1)

    store.setState("session.draft", "ada_draft")
    store.setState("storage.theme_pref", "dark")

    // Switch account via COMMAND_TYPE_AUTH -> resets session.* and re-keys storage.* to u_grace.
    val switchErr =
      Auth.executeAuthCommand(
        op = AuthParams.Op.AUTH_OP_SWITCH_ACCOUNT,
        accountId = "u_grace",
        loginHint = "",
        stateStore = store,
        layoutCache = null,
      )
    assertThat(switchErr).isNull()
    assertThat(store.getState("sys.auth.status")).isEqualTo("signed_in")
    assertThat(store.getState("session.draft")).isNull()
    assertThat(store.getState("storage.theme_pref")).isNull()
    assertThat(accountChangeCount).isEqualTo(2)

    // 401 with null refresh marks sys.auth.status = "signed_out".
    val opened = send("$app/watch", listOf(401))
    assertThat(opened).hasSize(1)
    assertThat(store.getState("sys.auth.status")).isEqualTo("signed_out")

    // Verify secret token never appears anywhere in state keys or AuthSnapshot JSON.
    val snapJson =
      AuthSnapshot(status = "signed_in", account = allAccts.first(), accounts = allAccts).toJson()
    assertThat(snapJson).doesNotContain(secretToken)
    assertThat(store.getState("sys.auth").orEmpty()).doesNotContain(secretToken)
    assertThat(store.getState("sys.auth.account").orEmpty()).doesNotContain(secretToken)
    assertThat(store.getState("sys.auth.accounts").orEmpty()).doesNotContain(secretToken)

    Auth.bindStateStore(null, null, null)
    store.close()
  }

  @Test
  fun originSessionCannotInvokeAuthOrNotificationsCommands() {
    val sessionStore = StateStore()
    val sessionVp =
      trustedViewportState().apply { sessionOrigin = "https://other.example:443" }
    var signInCalls = 0
    var notifCalls = 0
    Auth.provider =
      object : CredentialProvider {
        override fun credentialFor(request: CredentialRequest): Credential? = null

        override fun signIn(loginHint: String?): AuthResult {
          signInCalls++
          return AuthResult.Success(AuthAccountInfo(id = "u_1", displayName = "Ada"))
        }
      }
    val prevNotifHandler = com.google.aetherux.render.NotificationsCommandBridge.handler
    com.google.aetherux.render.NotificationsCommandBridge.handler =
      object : com.google.aetherux.render.NotificationsCommandBridge.Handler {
        override fun isAvailable(): Boolean = true

        override suspend fun execute(
          op: com.google.aetherux.render.NotificationsParams.Op,
          context: android.content.Context?,
          stateStore: StateStore,
          layoutCache: com.google.aetherux.render.LayoutCache?,
        ): String? {
          notifCalls++
          return null
        }
      }
    try {
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      val authCmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_AUTH) {
          it.setAuthParams(
            com.google.aetherux.protocol.AuthParams.newBuilder()
              .setOp(com.google.aetherux.protocol.AuthParams.Op.AUTH_OP_SIGN_IN)
          )
        }
      val notifCmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NOTIFICATIONS) {
          it.setNotificationsParams(
            com.google.aetherux.protocol.NotificationsParams.newBuilder()
              .setOp(
                com.google.aetherux.protocol.NotificationsParams.Op.NOTIFICATIONS_OP_REGISTER
              )
          )
        }
      sessionVp.userActivation.notifyGesture()
      dispatch(sessionStore, scope, authCmd, viewportState = sessionVp)
      dispatch(sessionStore, scope, notifCmd, viewportState = sessionVp)
      Thread.sleep(100)
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      assertThat(signInCalls).isEqualTo(0)
      assertThat(notifCalls).isEqualTo(0)

      // Control: a host-owned trusted viewport invokes both.
      val hostStore = StateStore()
      val hostVp = trustedViewportState()
      try {
        hostVp.userActivation.notifyGesture()
        dispatch(hostStore, scope, authCmd, viewportState = hostVp)
        dispatch(hostStore, scope, notifCmd, viewportState = hostVp)
        val deadline = System.currentTimeMillis() + 5_000
        while ((signInCalls == 0 || notifCalls == 0) && System.currentTimeMillis() < deadline) {
          org.robolectric.shadows.ShadowLooper.idleMainLooper()
          Thread.sleep(10)
        }
        assertThat(signInCalls).isEqualTo(1)
        assertThat(notifCalls).isEqualTo(1)
      } finally {
        hostVp.close()
        hostStore.close()
      }
    } finally {
      com.google.aetherux.render.NotificationsCommandBridge.handler = prevNotifHandler
      sessionVp.close()
      sessionStore.close()
    }
  }

  @Test
  fun originSessionRouteFetchAndNavigateNeverAttachHostCredentials() {
    val sessionOrigin = "https://session.example:8443"
    val prevFactory = com.google.aetherux.render.RouteResolver.connectionFactory
    val recorded = mutableListOf<RecordingConnection>()
    val sessionVp =
      trustedViewportState().apply {
        this.sessionOrigin = sessionOrigin
        serverBaseUrl = sessionOrigin
      }
    val sessionStore = StateStore()
    val sessionEngine = sessionVp.getOrCreateEngine(sessionStore, null)
    val prevBasePath = com.google.aetherux.render.RuntimeEnv.basePath
    val envelopePayload =
      com.google.aetherux.protocol.LayoutResponse.newBuilder()
        .setLfh("lfh_session_test")
        .setBasePath("/evil_session_base")
        .setVisualTree(
          com.google.aetherux.protocol.UIScreen.newBuilder().setScreenId("s").build().toByteString()
        )
        .build()
        .toByteArray()
    com.google.aetherux.render.RouteResolver.connectionFactory = { url ->
      RecordingConnection(url, 200, envelopePayload).also { recorded += it }
    }
    try {
      val fetched =
        com.google.aetherux.render.RouteResolver.fetch(
          "/home",
          sessionOrigin,
          layoutCache = null,
          inSession = true,
        )
      assertThat(fetched).isNotNull()
      assertThat(recorded).hasSize(1)
      assertThat(recorded[0].getRequestProperty("Authorization")).isNull()
      assertThat(provider.asked).isEmpty()
      assertThat(com.google.aetherux.render.RuntimeEnv.basePath).isEqualTo(prevBasePath)

      // Dispatching COMMAND_TYPE_NAVIGATE on a sessionOrigin viewport must also suppress host auth.
      val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
      val navCmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
          it.setNavigateParams(
            com.google.aetherux.protocol.NavigateParams.newBuilder().setScreenId("/next")
          )
        }
      val navAction =
        com.google.aetherux.render.ClientAction.parseFrom(protoAction("onTap", navCmd).toByteArray())
      com.google.aetherux.render.handleProtoAction(
        action = navAction,
        stateStore = sessionStore,
        scope = scope,
        engine = sessionEngine,
        viewportState = sessionVp,
      )
      val deadline = System.currentTimeMillis() + 5_000
      while (recorded.size < 2 && System.currentTimeMillis() < deadline) {
        org.robolectric.shadows.ShadowLooper.idleMainLooper()
        Thread.sleep(10)
      }
      assertThat(recorded).hasSize(2)
      assertThat(recorded[1].getRequestProperty("Authorization")).isNull()
      assertThat(provider.asked).isEmpty()

      // Control: a non-session route fetch to the host's own origin carries the Bearer token.
      val hostRoute =
        com.google.aetherux.render.RouteResolver.fetch("/home", app, layoutCache = null)
      assertThat(hostRoute).isNotNull()
      assertThat(recorded).hasSize(3)
      assertThat(recorded[2].getRequestProperty("Authorization")).isEqualTo("Bearer old")
    } finally {
      com.google.aetherux.render.RuntimeEnv.basePath = prevBasePath
      com.google.aetherux.render.RouteResolver.connectionFactory = prevFactory
      sessionVp.close()
      sessionStore.close()
    }
  }
}
