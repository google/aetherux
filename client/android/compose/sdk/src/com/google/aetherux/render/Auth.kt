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

package com.google.aetherux.render

import java.net.HttpURLConnection
import java.util.concurrent.ConcurrentHashMap

/**
 * The kind of credentials a request carries (`EndpointAuth` in `layout.proto`, `auth` in
 * `aether_app_config.json`).
 */
enum class CredentialKind(internal val proto: Int) {
  /** The platform cookie jar, or a `Cookie` header the provider returns. */
  COOKIE(1),
  /** `Authorization: Bearer <token>` ([Credential.bearer]). */
  BEARER(2),
  /** A header map the provider defines. */
  SESSION(3);

  internal companion object {
    fun fromProto(n: Int): CredentialKind? = entries.firstOrNull { it.proto == n }
  }
}

/** What a [CredentialProvider] is asked for: credentials of [kind] for a request to [origin]. */
data class CredentialRequest(val origin: String, val kind: CredentialKind)

/**
 * Request headers that authenticate the user, valid until [expiresAtMs] (epoch milliseconds; null
 * means until the server rejects them). Never logged: [toString] redacts the headers.
 */
class Credential(val headers: Map<String, String>, val expiresAtMs: Long? = null) {
  override fun toString(): String = "Credential(${headers.keys}, expiresAtMs=$expiresAtMs)"

  companion object {
    /** `Authorization: Bearer <token>`. */
    @JvmStatic
    @JvmOverloads
    fun bearer(token: String, expiresAtMs: Long? = null): Credential =
      Credential(mapOf("Authorization" to "Bearer $token"), expiresAtMs)
  }
}

private fun jsonQuote(value: String?): String {
  if (value == null) return "null"
  val sb = StringBuilder(value.length + 2).append('"')
  for (ch in value) {
    when (ch) {
      '"' -> sb.append("\\\"")
      '\\' -> sb.append("\\\\")
      '\b' -> sb.append("\\b")
      '\u000C' -> sb.append("\\f")
      '\n' -> sb.append("\\n")
      '\r' -> sb.append("\\r")
      '\t' -> sb.append("\\t")
      else ->
        if (ch < ' ') {
          sb.append("\\u").append(ch.code.toString(16).padStart(4, '0'))
        } else {
          sb.append(ch)
        }
    }
  }
  return sb.append('"').toString()
}

/**
 * Display-only account metadata published under `sys.auth.account` and `sys.auth.accounts`
 * (`STATE_SEMANTICS.md` §22). Never carries tokens or secrets.
 */
data class AuthAccountInfo(
  val id: String,
  val displayName: String,
  val email: String? = null,
  val avatarUrl: String? = null,
) {
  internal fun toJson(): String =
    "{\"id\":${jsonQuote(id)},\"displayName\":${jsonQuote(displayName)}," +
      "\"email\":${jsonQuote(email)},\"avatarUrl\":${jsonQuote(avatarUrl)}}"
}

/**
 * Snapshot of the user's authentication status (`status`: `"signed_in"` | `"signed_out"` |
 * `"unknown"`), current signed-in [account], and known [accounts] (`STATE_SEMANTICS.md` §22).
 */
data class AuthSnapshot(
  val status: String,
  val account: AuthAccountInfo? = null,
  val accounts: List<AuthAccountInfo> = emptyList(),
) {
  fun toJson(): String {
    val accountStr = account?.toJson() ?: "null"
    val accountsStr = accounts.joinToString(",", prefix = "[", postfix = "]") { it.toJson() }
    return "{\"status\":${jsonQuote(status)},\"account\":$accountStr,\"accounts\":$accountsStr}"
  }
}

/**
 * Result of an interactive or programmatic auth operation (`signIn`, `signOut`, `switchAccount`).
 */
sealed class AuthResult {
  data class Success(val account: AuthAccountInfo? = null) : AuthResult()

  data object Cancelled : AuthResult()

  data class Failed(val reason: String = "failed") : AuthResult()

  data object Unavailable : AuthResult()
}

/**
 * The app's source of user credentials (STATE_SEMANTICS.md §22). Aether asks it only for requests
 * the attachment rule allows -- Aether requests from trusted routes to the app's own origin or an
 * `auth_origins` entry -- and never hands its tokens to state, scripts, logs or `$event`.
 *
 * Methods may be called on a background thread and may block (a token refresh or sign-in flow).
 */
interface CredentialProvider {
  /** The credentials for [request], or null to send it without any. */
  fun credentialFor(request: CredentialRequest): Credential?

  /**
   * Called once after the server answered 401 to a request that carried [rejected]: fresh
   * credentials for a single retry, or null to give up (the request then fails with its 401).
   */
  fun refresh(request: CredentialRequest, rejected: Credential): Credential? = null

  /**
   * Initiates sign-in (with optional [loginHint]); requires user activation when triggered by UI.
   */
  fun signIn(loginHint: String? = null): AuthResult = AuthResult.Success(currentAccount())

  /** Signs out the current user. */
  fun signOut(): AuthResult = AuthResult.Success(null)

  /** Switches the active account to [accountId] (or shows the platform chooser when null/empty). */
  fun switchAccount(accountId: String?): AuthResult = AuthResult.Success(currentAccount())

  /** Display metadata for the accounts known to the provider. */
  fun accounts(): List<AuthAccountInfo> = emptyList()

  /** Display metadata for the currently signed-in account, or null when signed out. */
  fun currentAccount(): AuthAccountInfo? = null

  /**
   * Subscribes [listener] to auth snapshot changes; returns a [java.io.Closeable] to unsubscribe.
   */
  fun observe(listener: (AuthSnapshot) -> Unit): java.io.Closeable = java.io.Closeable {}
}

/**
 * Built-in cookie credential provider (`STATE_SEMANTICS.md` §22 rule 2): attaches cookies from the
 * platform cookie jar (or custom [cookieSupplier]) for `COOKIE` requests.
 */
class CookieCredentialProvider(
  private val cookieSupplier: (String) -> String? = { origin ->
    runCatching { android.webkit.CookieManager.getInstance()?.getCookie(origin) }.getOrNull()
  }
) : CredentialProvider {
  override fun credentialFor(request: CredentialRequest): Credential? {
    if (request.kind != CredentialKind.COOKIE) return null
    val cookie = cookieSupplier(request.origin)?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    return Credential(mapOf("Cookie" to cookie))
  }
}

/**
 * Built-in OAuth 2.0 / OIDC + PKCE (`S256`) credential provider (`STATE_SEMANTICS.md` §22 B.2).
 * Supplies bearer tokens from [tokenSupplier] and refreshes on 401 via [refreshSupplier], and
 * builds RFC 7636 `S256` authorization URLs for Custom Tabs / system browser sign-in flows.
 */
class OidcCredentialProvider(
  val issuer: String,
  val clientId: String,
  val redirectUri: String,
  val scopes: List<String> = listOf("openid", "profile", "email"),
  private val tokenSupplier: (() -> Credential?)? = null,
  private val refreshSupplier: ((Credential) -> Credential?)? = null,
  private val signInHandler: ((String?) -> AuthResult)? = null,
  private val signOutHandler: (() -> AuthResult)? = null,
) : CredentialProvider {
  override fun credentialFor(request: CredentialRequest): Credential? =
    if (request.kind == CredentialKind.BEARER) tokenSupplier?.invoke() else null

  override fun refresh(request: CredentialRequest, rejected: Credential): Credential? =
    if (request.kind == CredentialKind.BEARER) refreshSupplier?.invoke(rejected) else null

  override fun signIn(loginHint: String?): AuthResult =
    signInHandler?.invoke(loginHint) ?: AuthResult.Success(currentAccount())

  override fun signOut(): AuthResult = signOutHandler?.invoke() ?: AuthResult.Success(null)

  /** Builds the OIDC + PKCE (`S256`) authorization request URL for [codeVerifier] and [state]. */
  fun buildAuthorizationUrl(
    codeVerifier: String,
    state: String,
    loginHint: String? = null,
  ): String {
    val challenge = pkceCodeChallengeS256(codeVerifier)
    val enc = { s: String -> java.net.URLEncoder.encode(s, "UTF-8").replace("+", "%20") }
    val base = issuer.trimEnd('/')
    val scopeStr = scopes.joinToString(" ")
    val sb =
      StringBuilder("$base/authorize?response_type=code")
        .append("&client_id=")
        .append(enc(clientId))
        .append("&redirect_uri=")
        .append(enc(redirectUri))
        .append("&scope=")
        .append(enc(scopeStr))
        .append("&code_challenge=")
        .append(enc(challenge))
        .append("&code_challenge_method=S256")
        .append("&state=")
        .append(enc(state))
    if (!loginHint.isNullOrBlank()) {
      sb.append("&login_hint=").append(enc(loginHint.trim()))
    }
    return sb.toString()
  }

  companion object {
    /** RFC 7636 PKCE `S256` code challenge (`BASE64URL-ENCODE(SHA256(ASCII(codeVerifier)))`). */
    @JvmStatic
    fun pkceCodeChallengeS256(codeVerifier: String): String {
      val digest =
        java.security.MessageDigest.getInstance("SHA-256")
          .digest(codeVerifier.toByteArray(Charsets.US_ASCII))
      return java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(digest)
    }
  }
}

/**
 * The app's credential policy (`AppPolicy.auth` / `auth_origins`), as the bundler stamped it into
 * the bundle the app ships ([fromBundle]). Like [AppPolicy], never read from a server response.
 */
class AuthPolicy(
  /** False without a bundled policy and always for a developer host: no credentials anywhere. */
  val enabled: Boolean,
  /**
   * The app default (`EndpointAuth` number) for its route, layout, lazy-view and resource requests.
   */
  val mode: Int,
  /** Origins besides the app's own that may receive credentials. */
  val origins: List<String>,
) {
  companion object {
    /** No credentials anywhere. */
    @JvmField val CLOSED = AuthPolicy(enabled = false, mode = 0, origins = emptyList())

    /** The policy stamped into [bundleBytes], a bundle the app ships; [CLOSED] without one. */
    @JvmStatic
    fun fromBundle(bundleBytes: ByteArray): AuthPolicy {
      val flat = LayoutCache.authPolicyOf(bundleBytes) ?: return CLOSED
      if (flat.size < 2) return CLOSED
      return AuthPolicy(
        enabled = flat[0] == "1",
        mode = flat[1]?.toIntOrNull() ?: 0,
        origins = flat.drop(2).filterNotNull(),
      )
    }
  }
}

/** What a request is for, as far as credentials are concerned (`aether_common::auth`). */
enum class AuthRequestKind(internal val code: Int) {
  SERVER_ACTION(0),
  ROUTE(1),
  LAYOUT(2),
  LAZY_VIEW(3),
  RESOURCE(4),
  NOTIFICATIONS(7),
}

/**
 * Attaches the user's credentials to Aether's own requests (STATE_SEMANTICS.md §22).
 *
 * The host sets [policy] from the bundle it ships and registers a [provider]. Every Aether request
 * site opens its connection through [openAuthorized], which asks the core whether the request may
 * carry credentials ([kindFor]), adds the provider's headers when it may, and on a 401 asks the
 * provider to [CredentialProvider.refresh] once and retries once. Script `http.fetch`, images and
 * media never come through here, so they never carry credentials.
 */
object Auth {
  /** The app's credential policy, from the bundle it ships. Closed until the host sets it. */
  @Volatile var policy: AuthPolicy = AuthPolicy.CLOSED

  /**
   * Optional route map (`{"401": "/signin", "default": "/error"}`) from `aether_app_config.json`.
   */
  @Volatile var errorRoutes: Map<String, String> = emptyMap()

  const val DEFAULT_LOGIN_ROUTE = "/login"

  /**
   * The app's sign-in screen (`auth.login_route`; by convention `/login`, from `src/login.tsx`). A
   * 401 route shows `errors.401`, else this route, else `errors.default`.
   */
  @Volatile var loginRoute: String = DEFAULT_LOGIN_ROUTE

  /** The routes a 401 route request tries, in order (`STATE_SEMANTICS.md` §22 rule 3). */
  fun unauthenticatedRouteCandidates(): List<String> =
    listOfNotNull(errorRoutes["401"], loginRoute, errorRoutes["default"], "/error")
      .filter { it.isNotBlank() }
      .distinct()

  @Volatile private var boundStateStore: StateStore? = null
  @Volatile private var boundLayoutCache: LayoutCache? = null
  @Volatile private var onAccountChanged: (() -> Unit)? = null
  @Volatile private var observerUnsubscribe: java.io.Closeable? = null

  /** The app's credential source; without one, requests go out without credentials. */
  @Volatile
  var provider: CredentialProvider? = null
    set(value) {
      runCatching { observerUnsubscribe?.close() }
      observerUnsubscribe = null
      field = value
      clearCachedCredentials()
      if (value != null) {
        observerUnsubscribe =
          runCatching {
              value.observe { snapshot ->
                syncToStateStore(snapshot, boundStateStore, boundLayoutCache)
              }
            }
            .getOrNull()
      }
    }

  /** Whether a credential provider is currently registered. */
  @JvmStatic fun hasProvider(): Boolean = provider != null

  /**
   * Binds [stateStore] and [layoutCache] so credential-provider state transitions and 401
   * post-refresh sign-outs update `sys.auth.*` and reset user-scoped caches on account changes.
   */
  fun bindStateStore(
    stateStore: StateStore?,
    layoutCache: LayoutCache? = null,
    onAccountChanged: (() -> Unit)? = null,
  ) {
    this.boundStateStore = stateStore
    this.boundLayoutCache = layoutCache
    this.onAccountChanged = onAccountChanged
    val p = provider ?: return
    if (stateStore == null) return
    val current = runCatching { p.currentAccount() }.getOrNull()
    val accounts = runCatching { p.accounts() }.getOrDefault(emptyList())
    syncToStateStore(
      AuthSnapshot(
        status = if (current != null) "signed_in" else "signed_out",
        account = current,
        accounts = accounts,
      ),
      stateStore,
      layoutCache,
    )
  }

  /** Detaches [stateStore] when its owning Activity/session is destroyed. */
  fun unbind(stateStore: StateStore) {
    if (this.boundStateStore === stateStore) {
      this.boundStateStore = null
      this.boundLayoutCache = null
      this.onAccountChanged = null
    }
  }

  /**
   * Applies [snapshot] to [stateStore] (`STATE_SEMANTICS.md` §22 Rule 4). Returns `true` when the
   * signed-in `account.id` changed and user-scoped caches were reset.
   */
  fun syncToStateStore(
    snapshot: AuthSnapshot,
    stateStore: StateStore? = boundStateStore,
    layoutCache: LayoutCache? = boundLayoutCache,
  ): Boolean {
    val store = stateStore ?: return false
    Notifications.onBeforeAuthSnapshot(snapshot, store)
    clearCachedCredentials()
    val changed = store.applyAuthSnapshotJson(snapshot.toJson(), layoutCache ?: boundLayoutCache)
    // A queued request is never sent under another account (STATE_SEMANTICS.md §6a).
    OfflineQueue.onAuthSnapshot(snapshot.status, snapshot.account?.id)
    if (changed) {
      ResourceCacheManager.clear()
      onAccountChanged?.invoke()
    }
    Notifications.onAfterAuthSnapshot(snapshot, store, changed)
    return changed
  }

  private val cached = ConcurrentHashMap<CredentialRequest, Credential>()
  private val refreshLock = Any()

  /**
   * The credentials a request carries, or null for none: the core's attachment rule over [policy]
   * ([LayoutCache.authAttachment]). [url] is the resolved URL as sent; [appBaseUrl] the app's
   * server; [endpointAuth] the `ServerActionParams.auth` number (server actions only). A request in
   * a foreign origin's session ([inSession]) never carries the host's credentials.
   */
  fun kindFor(
    kind: AuthRequestKind,
    url: String,
    appBaseUrl: String?,
    endpointAuth: Int = 0,
    trusted: Boolean,
    inSession: Boolean = false,
  ): CredentialKind? {
    val p = policy
    if (!p.enabled || inSession || provider == null) return null
    val attached =
      LayoutCache.authAttachment(p, kind.code, url, appBaseUrl.orEmpty(), endpointAuth, trusted)
    return CredentialKind.fromProto(attached)
  }

  /**
   * Opens [url] with [open], adds the credentials [kindFor] allows, writes the request with [send]
   * and reads the status. On a 401 to a request that carried credentials, asks the provider to
   * refresh once and, given fresh ones, opens, sends and reads again. Returns the connection whose
   * status ([HttpURLConnection.getResponseCode]) has been read.
   */
  fun openAuthorized(
    url: String,
    kind: AuthRequestKind,
    appBaseUrl: String?,
    trusted: Boolean,
    endpointAuth: Int = 0,
    inSession: Boolean = false,
    open: () -> HttpURLConnection,
    send: (HttpURLConnection) -> Unit = {},
  ): HttpURLConnection {
    val attached = attach(url, kind, appBaseUrl, trusted, endpointAuth, inSession)
    val conn = exchange(open(), attached?.credential, send)
    if (conn.responseCode != HttpURLConnection.HTTP_UNAUTHORIZED || attached == null) {
      return conn
    }
    val fresh = refresh(attached)
    if (fresh == null) {
      Notifications.onForcedSignOut(boundStateStore)
      boundStateStore?.markAuthSignedOut()
      return conn
    }
    conn.disconnect()
    val retried = exchange(open(), fresh, send)
    if (retried.responseCode == HttpURLConnection.HTTP_UNAUTHORIZED) {
      Notifications.onForcedSignOut(boundStateStore)
      boundStateStore?.markAuthSignedOut()
    }
    return retried
  }

  /**
   * Executes a `COMMAND_TYPE_AUTH` operation against [provider], syncs the resulting snapshot to
   * [stateStore], and returns `null` on success or a stable error code (`"cancelled"`,
   * `"unavailable"`, `"failed"`) on failure (`STATE_SEMANTICS.md` §22 Rule 5).
   */
  internal fun executeAuthCommand(
    op: AuthParams.Op,
    accountId: String,
    loginHint: String,
    stateStore: StateStore?,
    layoutCache: LayoutCache?,
  ): String? =
    finishAuthCommand(op, runProviderAuthOp(op, accountId, loginHint), stateStore, layoutCache)

  /**
   * Runs [op] against [provider]. May block (an interactive sign-in or a token refresh), so the
   * dispatcher calls it off the main thread; null when no provider is registered.
   */
  internal fun runProviderAuthOp(
    op: AuthParams.Op,
    accountId: String,
    loginHint: String,
  ): AuthResult? {
    val p = provider ?: return null
    return try {
      when (op) {
        AuthParams.Op.AUTH_OP_SIGN_IN -> p.signIn(loginHint.takeIf { it.isNotEmpty() })
        AuthParams.Op.AUTH_OP_SIGN_OUT -> {
          Notifications.captureOutgoingCredentialIfNeeded()
          p.signOut()
        }
        AuthParams.Op.AUTH_OP_SWITCH_ACCOUNT -> {
          Notifications.captureOutgoingCredentialIfNeeded()
          p.switchAccount(accountId.takeIf { it.isNotEmpty() })
        }
        AuthParams.Op.AUTH_OP_REFRESH -> {
          clearCachedCredentials()
          AuthResult.Success(p.currentAccount())
        }
        else -> AuthResult.Unavailable
      }
    } catch (e: Exception) {
      Log.w("CredentialProvider.$op failed: ${e.javaClass.simpleName}")
      AuthResult.Failed("failed")
    }
  }

  /**
   * Publishes the outcome of [runProviderAuthOp] ([result], null without a provider) to
   * [stateStore] and returns `null` on success or the `$event.error` code.
   */
  internal fun finishAuthCommand(
    op: AuthParams.Op,
    result: AuthResult?,
    stateStore: StateStore?,
    layoutCache: LayoutCache?,
  ): String? {
    val p = provider ?: return "unavailable"
    if (result == null) return "unavailable"
    clearCachedCredentials()
    return when (result) {
      is AuthResult.Success -> {
        val current = result.account ?: runCatching { p.currentAccount() }.getOrNull()
        // A sign-in or switch that ends with no account (the user dismissed the chooser) changes
        // nothing and reports `cancelled`, on every platform.
        if (
          current == null &&
            (op == AuthParams.Op.AUTH_OP_SIGN_IN || op == AuthParams.Op.AUTH_OP_SWITCH_ACCOUNT)
        ) {
          return "cancelled"
        }
        val accounts = runCatching { p.accounts() }.getOrDefault(emptyList())
        syncToStateStore(
          AuthSnapshot(
            status = if (current != null) "signed_in" else "signed_out",
            account = current,
            accounts = accounts,
          ),
          stateStore ?: boundStateStore,
          layoutCache ?: boundLayoutCache,
        )
        null
      }
      is AuthResult.Cancelled -> "cancelled"
      is AuthResult.Unavailable -> "unavailable"
      is AuthResult.Failed -> "failed"
    }
  }

  /**
   * Adds [credential] to [conn], sends and reads the status. A failure releases the connection (its
   * socket would otherwise stay in the keep-alive pool) before it propagates.
   */
  private fun exchange(
    conn: HttpURLConnection,
    credential: Credential?,
    send: (HttpURLConnection) -> Unit,
  ): HttpURLConnection {
    try {
      credential?.let { apply(conn, it) }
      send(conn)
      conn.responseCode
      return conn
    } catch (e: Exception) {
      conn.disconnect()
      throw e
    }
  }

  /**
   * Sends [conn] carrying an already-captured [credential] (e.g. an outgoing principal's bearer
   * token when unregistering a push token during an account switch).
   */
  internal fun sendWithCredential(
    conn: HttpURLConnection,
    credential: Credential?,
    send: (HttpURLConnection) -> Unit,
  ): HttpURLConnection = exchange(conn, credential, send)

  /** The credentials a request was sent with, for a later [refresh]. */
  internal class Attached(val request: CredentialRequest, val credential: Credential)

  /**
   * The credentials [kindFor] allows for a request to [url], from the provider (cached until they
   * expire), or null when it carries none. For transports that add headers themselves (gRPC
   * metadata).
   */
  internal fun attach(
    url: String,
    kind: AuthRequestKind,
    appBaseUrl: String?,
    trusted: Boolean,
    endpointAuth: Int = 0,
    inSession: Boolean = false,
  ): Attached? {
    val credentialKind = kindFor(kind, url, appBaseUrl, endpointAuth, trusted, inSession)
    val request = credentialKind?.let { CredentialRequest(originOf(url), it) } ?: return null
    return credentialFor(request)?.let { Attached(request, it) }
  }

  /** Fresh credentials after [attached] was rejected (401 / `UNAUTHENTICATED`), or null. */
  internal fun refresh(attached: Attached): Credential? =
    refreshed(attached.request, attached.credential)

  /**
   * Forgets every cached credential, e.g. after the signed-in account changes; the provider is
   * asked again on the next request.
   */
  fun clearCachedCredentials() {
    cached.clear()
  }

  private fun credentialFor(request: CredentialRequest): Credential? {
    cached[request]
      ?.takeIf { c -> c.expiresAtMs?.let { it > System.currentTimeMillis() } ?: true }
      ?.let {
        return it
      }
    val fresh =
      try {
        provider?.credentialFor(request)
      } catch (e: Exception) {
        Log.w("CredentialProvider.credentialFor failed: ${e.javaClass.simpleName}")
        null
      }
    if (fresh == null) cached.remove(request) else cached[request] = fresh
    return fresh
  }

  /**
   * One refresh per rejected credential: concurrent 401s for the same credential share the first
   * refresh's result instead of each asking the provider.
   */
  private fun refreshed(request: CredentialRequest, rejected: Credential): Credential? =
    synchronized(refreshLock) {
      val current = cached[request]
      if (current != null && current !== rejected) return current
      val fresh =
        try {
          provider?.refresh(request, rejected)
        } catch (e: Exception) {
          Log.w("CredentialProvider.refresh failed: ${e.javaClass.simpleName}")
          null
        }
      if (fresh == null) cached.remove(request) else cached[request] = fresh
      fresh
    }

  private fun apply(conn: HttpURLConnection, credential: Credential) {
    for ((name, value) in credential.headers) {
      conn.setRequestProperty(name, value)
    }
  }

  /** `scheme://host[:port]` of [url], lowercase; [url] itself when it has no scheme. */
  internal fun originOf(url: String): String {
    val schemeEnd = url.indexOf("://")
    if (schemeEnd < 0) return url
    val hostEnd =
      url.indexOfAny(charArrayOf('/', '?', '#'), schemeEnd + 3).let {
        if (it < 0) url.length else it
      }
    return url.substring(0, hostEnd).lowercase()
  }
}
