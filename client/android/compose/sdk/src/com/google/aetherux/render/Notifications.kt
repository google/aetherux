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

package com.google.aetherux.render

import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.ActivityCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.adapter.PlatformAdapterRegistry
import com.google.aetherux.adapter.PushToken
import com.google.aetherux.adapter.PushTransport
import java.io.Closeable
import java.lang.ref.WeakReference
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** Android notification channel declaration stamped into [NotificationsPolicy]. */
data class NotificationsChannelConfig(
  val id: String,
  val name: String,
  val importance: String = "default",
  val description: String = "",
)

/**
 * Push notifications policy (`AppPolicy.notifications` in `repository_bundle.proto`), read only
 * from the compiled bundle the app ships ([fromBundle]) (`STATE_SEMANTICS.md` §25).
 */
data class NotificationsPolicy(
  val enabled: Boolean,
  val registerEndpoint: String = DEFAULT_REGISTER_ENDPOINT,
  val unregisterEndpoint: String = DEFAULT_UNREGISTER_ENDPOINT,
  val foreground: String = "banner",
  val androidTransport: String = "fcm",
  val webVapidPublicKey: String = "",
  val channels: List<NotificationsChannelConfig> = emptyList(),
  val appRoutes: List<String> = emptyList(),
) {
  companion object {
    const val DEFAULT_REGISTER_ENDPOINT = "/_aether/api/v1/push/register"
    const val DEFAULT_UNREGISTER_ENDPOINT = "/_aether/api/v1/push/unregister"

    /** Push notifications disabled (default until configured from the shipped bundle). */
    @JvmField val CLOSED = NotificationsPolicy(enabled = false)

    /** Decodes the `NotificationsPolicy` stamped into [bundleBytes], or [CLOSED] without one. */
    @JvmStatic
    fun fromBundle(bundleBytes: ByteArray): NotificationsPolicy {
      val flat = LayoutCache.notificationsPolicyOf(bundleBytes) ?: return CLOSED
      if (flat.size < 7) return CLOSED
      val enabled = flat[0] == "1"
      if (!enabled) return CLOSED
      val registerEndpoint = flat[1]?.takeIf { it.isNotEmpty() } ?: DEFAULT_REGISTER_ENDPOINT
      val unregisterEndpoint = flat[2]?.takeIf { it.isNotEmpty() } ?: DEFAULT_UNREGISTER_ENDPOINT
      val foreground = flat[3]?.takeIf { it.isNotEmpty() } ?: "banner"
      val androidTransport = flat[4]?.takeIf { it.isNotEmpty() } ?: "fcm"
      val webVapidPublicKey = flat[5].orEmpty()
      val channelCount = flat[6]?.toIntOrNull()?.coerceAtLeast(0) ?: 0
      val channelsEnd = 7 + channelCount * 4
      if (flat.size < channelsEnd) return CLOSED
      val channels = ArrayList<NotificationsChannelConfig>(channelCount)
      for (i in 0 until channelCount) {
        val base = 7 + i * 4
        val id = flat[base].orEmpty()
        val name = flat[base + 1].orEmpty()
        val importance = flat[base + 2]?.takeIf { it.isNotEmpty() } ?: "default"
        val description = flat[base + 3].orEmpty()
        if (id.isNotEmpty() && name.isNotEmpty()) {
          channels.add(NotificationsChannelConfig(id, name, importance, description))
        }
      }
      val appRoutes = flat.drop(channelsEnd).filterNotNull().filter { it.isNotEmpty() }
      return NotificationsPolicy(
        enabled = true,
        registerEndpoint = registerEndpoint,
        unregisterEndpoint = unregisterEndpoint,
        foreground = foreground,
        androidTransport = androidTransport,
        webVapidPublicKey = webVapidPublicKey,
        channels = channels,
        appRoutes = appRoutes,
      )
    }
  }
}

/**
 * Seam for requesting Android 13+ (`TIRAMISU`) `POST_NOTIFICATIONS` runtime permission. Returns
 * `true` if granted, `false` if denied, or `null` when no host [ComponentActivity] is available.
 */
fun interface NotificationPermissionRequester {
  suspend fun requestPostNotifications(context: Context?): Boolean?
}

/**
 * Android push notifications runtime (`STATE_SEMANTICS.md` §25):
 * - Runtime permission (`POST_NOTIFICATIONS` on API 33+, `NotificationManagerCompat` toggle check)
 * - API 26+ `NotificationChannel` creation from [NotificationsPolicy.channels]
 * - Authenticated `POST <register_endpoint>` / `<unregister_endpoint>` via [Auth]
 * - Automatic push token rotation re-registration via [PushTransport.observeTokenRefresh]
 * - Account-switch unregistration (under outgoing account's credentials) and re-registration
 * - Foreground `"action"` dispatch (`onNotification` `$event = {id, route, params, title, body}`)
 */
object Notifications : NotificationsCommandBridge.Handler {
  const val DEFAULT_CHANNEL_ID = "aether_default"
  const val DEFAULT_CHANNEL_NAME = "General"
  private const val POST_NOTIFICATIONS_PERMISSION = "android.permission.POST_NOTIFICATIONS"
  private const val PREFS_NAME = "aether_notifications"
  private const val PREF_PROMPTED_KEY = "post_notifications_prompted"
  private const val HTTP_TIMEOUT_MS = 10_000

  internal data class ActiveRegistration(
    val pushToken: PushToken,
    val accountId: String?,
    val appVersion: String,
    val locale: String,
    val appBaseUrl: String?,
    @Volatile var unregisterCredential: Credential?,
    val store: StateStore?,
  )

  private val ioExecutor = Executors.newSingleThreadExecutor { runnable ->
    Thread(runnable, "aether-notifications-io").apply { isDaemon = true }
  }
  private val ioDispatcher = ioExecutor.asCoroutineDispatcher()
  private val mainHandler = Handler(Looper.getMainLooper())
  private val foregroundActionScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
  private val nextPermissionRequestId = AtomicLong(0L)

  /** Bundled push policy; [NotificationsPolicy.CLOSED] until set from the shipped bundle. */
  @Volatile var policy: NotificationsPolicy = NotificationsPolicy.CLOSED

  /** Optional permission requester override (defaults to `ActivityResultContracts` on API 33+). */
  @Volatile
  var permissionRequester: NotificationPermissionRequester =
    NotificationPermissionRequester { context ->
      defaultRequestPostNotifications(context)
    }

  /** Optional permission state override for hermetic unit tests. */
  @Volatile internal var permissionOverrideForTest: (() -> String)? = null

  @Volatile private var promptedInMemory: Boolean = false
  @Volatile private var boundContext: Context? = null
  @Volatile private var boundActivityRef: WeakReference<Activity>? = null
  @Volatile private var boundStateStore: StateStore? = null
  @Volatile private var boundLayoutCache: LayoutCache? = null
  @Volatile private var boundViewportState: AetherHostState? = null
  @Volatile private var boundNavigationListener: NavigationListener? = null
  @Volatile private var boundOnStateChanged: (() -> Unit)? = null
  @Volatile private var configuredAppVersion: String = ""

  @Volatile internal var activeRegistration: ActiveRegistration? = null
  @Volatile private var registrationDesired: Boolean = false
  @Volatile private var transportSubscription: Closeable? = null
  @Volatile private var observedTransport: PushTransport? = null

  init {
    PlatformAdapterRegistry.onPushTransportChanged = { transport -> rebindPushTransport(transport) }
    rebindPushTransport(PlatformAdapterRegistry.pushTransport)
  }

  override fun isAvailable(): Boolean = policy.enabled

  /**
   * Configures push notifications for the host app from [policy], creates API 26+ notification
   * channels, binds the active [stateStore] / [viewportState] for state publication and foreground
   * `onNotification` actions, and publishes the initial `sys.notifications.*` snapshot.
   */
  @JvmStatic
  @JvmOverloads
  fun configure(
    context: Context?,
    policy: NotificationsPolicy,
    stateStore: StateStore? = null,
    layoutCache: LayoutCache? = null,
    viewportState: AetherHostState? = null,
    navigationListener: NavigationListener? = null,
    appVersion: String = "",
    onStateChanged: (() -> Unit)? = null,
  ) {
    this.policy = policy
    if (context != null) {
      this.boundContext = context.applicationContext ?: context
      unwrapActivity(context)?.let { this.boundActivityRef = WeakReference(it) }
    }
    if (stateStore != null) this.boundStateStore = stateStore
    if (layoutCache != null) this.boundLayoutCache = layoutCache
    if (viewportState != null) this.boundViewportState = viewportState
    if (navigationListener != null) this.boundNavigationListener = navigationListener
    if (onStateChanged != null) this.boundOnStateChanged = onStateChanged
    if (appVersion.isNotBlank()) this.configuredAppVersion = appVersion.trim()

    if (
      policy.enabled &&
        policy.androidTransport == "fcm" &&
        PlatformAdapterRegistry.pushTransport == null
    ) {
      runCatching {
        Class.forName("com.google.aetherux.push.fcm.PushFcm").getMethod("install").invoke(null)
      }
    }
    rebindPushTransport(PlatformAdapterRegistry.pushTransport)

    val ctx = context ?: this.boundContext
    if (policy.enabled && ctx != null) {
      ensureChannelsCreated(ctx, policy.channels)
    }
    val store = stateStore ?: this.boundStateStore
    if (store != null) {
      val existing = activeRegistration
      if (
        existing != null &&
          existing.store == null &&
          existing.accountId == currentSignedInAccountId(store)
      ) {
        activeRegistration = existing.copy(store = store)
      }
      val perm = resolvePermission(context ?: ctx)
      val isReg = activeRegistration?.let { it.store === store } == true
      store.publishNotificationsState(perm, isReg)
    }
  }

  /**
   * Detaches [stateStore] and optional [activity] when an Activity is destroyed so closed JNI
   * handles and Activity references are never retained across configuration changes or teardown.
   */
  @JvmStatic
  @JvmOverloads
  fun unbind(stateStore: StateStore?, activity: Activity? = null) {
    if (activity != null && boundActivityRef?.get() === activity) {
      boundActivityRef = null
    }
    if (stateStore != null && boundStateStore === stateStore) {
      boundStateStore = null
      boundLayoutCache = null
      boundViewportState = null
      boundNavigationListener = null
      boundOnStateChanged = null
    }
    val existing = activeRegistration
    if (stateStore != null && existing != null && existing.store === stateStore) {
      activeRegistration = existing.copy(store = null)
    }
  }

  /**
   * Creates or updates the configured Android [NotificationChannel]s plus [DEFAULT_CHANNEL_ID] on
   * API 26+. Safe to call multiple times (Android preserves user-customized channel settings).
   */
  @JvmStatic
  fun ensureChannelsCreated(context: Context, channels: List<NotificationsChannelConfig>) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = context.getSystemService(NotificationManager::class.java) ?: return
    val toCreate = ArrayList<NotificationChannel>(channels.size + 1)
    var hasDefault = false
    for (cfg in channels) {
      if (cfg.id.isBlank() || cfg.name.isBlank()) continue
      if (cfg.id == DEFAULT_CHANNEL_ID) hasDefault = true
      val channel =
        NotificationChannel(cfg.id, cfg.name, importanceConstant(cfg.importance)).apply {
          if (cfg.description.isNotEmpty()) {
            description = cfg.description
          }
        }
      toCreate.add(channel)
    }
    if (!hasDefault) {
      toCreate.add(
        NotificationChannel(
          DEFAULT_CHANNEL_ID,
          DEFAULT_CHANNEL_NAME,
          NotificationManager.IMPORTANCE_DEFAULT,
        )
      )
    }
    if (toCreate.isNotEmpty()) {
      manager.createNotificationChannels(toCreate)
    }
  }

  /** Resolves the current canonical permission status (`"default"`, `"granted"`, or `"denied"`). */
  @JvmStatic
  fun resolvePermission(context: Context? = boundActivityRef?.get() ?: boundContext): String {
    permissionOverrideForTest?.invoke()?.let {
      return it
    }
    val ctx = context ?: return "default"
    if (Build.VERSION.SDK_INT < 33) {
      return if (areOsNotificationsEnabled(ctx)) "granted" else "denied"
    }
    val selfPerm = ContextCompat.checkSelfPermission(ctx, POST_NOTIFICATIONS_PERMISSION)
    if (selfPerm == PackageManager.PERMISSION_GRANTED) {
      return if (areOsNotificationsEnabled(ctx)) "granted" else "denied"
    }
    val act = unwrapActivity(ctx) ?: boundActivityRef?.get()
    val rationale =
      act != null &&
        ActivityCompat.shouldShowRequestPermissionRationale(act, POST_NOTIFICATIONS_PERMISSION)
    return if (wasPrompted(ctx) || rationale) "denied" else "default"
  }

  override suspend fun execute(
    op: NotificationsParams.Op,
    context: Context?,
    stateStore: StateStore,
    layoutCache: LayoutCache?,
  ): String? {
    val activePolicy = policy
    if (!activePolicy.enabled) return "unavailable"
    val effectiveContext = context ?: boundActivityRef?.get() ?: boundContext
    if (context != null) {
      if (boundContext == null) boundContext = context.applicationContext ?: context
      unwrapActivity(context)?.let { boundActivityRef = WeakReference(it) }
    }
    boundStateStore = stateStore
    if (layoutCache != null) boundLayoutCache = layoutCache

    return when (op) {
      NotificationsParams.Op.NOTIFICATIONS_OP_REQUEST_PERMISSION -> {
        val granted =
          try {
            permissionRequester.requestPostNotifications(effectiveContext)
          } catch (e: Exception) {
            Log.w("NOTIFICATIONS: permission request failed: ${e.javaClass.simpleName}")
            val current = currentPermission(stateStore, effectiveContext)
            stateStore.publishNotificationsState(current, isRegisteredFor(stateStore))
            return "failed"
          }
        if (granted == null) {
          val current = currentPermission(stateStore, effectiveContext)
          stateStore.publishNotificationsState(current, isRegisteredFor(stateStore))
          return "unavailable"
        }
        recordPrompted(effectiveContext)
        val newPermission =
          permissionOverrideForTest?.invoke() ?: if (granted) "granted" else "denied"
        stateStore.publishNotificationsState(newPermission, isRegisteredFor(stateStore))
        if (newPermission == "granted" || newPermission == "provisional") null else "denied"
      }
      NotificationsParams.Op.NOTIFICATIONS_OP_REGISTER -> {
        val perm = currentPermission(stateStore, effectiveContext)
        stateStore.publishNotificationsState(perm, isRegisteredFor(stateStore))
        if (perm != "granted" && perm != "provisional") {
          return "denied"
        }
        val transport = PlatformAdapterRegistry.pushTransport ?: return "unavailable"
        val pushToken =
          try {
            transport.fetchToken(effectiveContext)
          } catch (e: Exception) {
            Log.w("NOTIFICATIONS: PushTransport.fetchToken failed: ${e.javaClass.simpleName}")
            return "failed"
          } ?: return "unavailable"
        if (pushToken.token.isBlank()) return "unavailable"
        val error =
          withContext(ioDispatcher) {
            performRegisterOnIo(
              pushToken = pushToken,
              stateStore = stateStore,
              context = effectiveContext,
              activePolicy = activePolicy,
            )
          }
        if (error == null) {
          registrationDesired = true
          stateStore.publishNotificationsState(perm, true)
        }
        error
      }
      NotificationsParams.Op.NOTIFICATIONS_OP_UNREGISTER -> {
        registrationDesired = false
        val existing = activeRegistration?.takeIf { it.store === stateStore }
        val tokenToUnregister =
          existing?.pushToken
            ?: runCatching { PlatformAdapterRegistry.pushTransport?.fetchToken(effectiveContext) }
              .getOrNull()
        val perm = currentPermission(stateStore, effectiveContext)
        if (tokenToUnregister == null || tokenToUnregister.token.isBlank()) {
          activeRegistration = null
          stateStore.publishNotificationsState(perm, false)
          return null
        }
        val appVersion = existing?.appVersion ?: resolveAppVersion(effectiveContext)
        val locale = existing?.locale ?: resolveRegistrationLocale()
        val appBaseUrl =
          existing?.appBaseUrl ?: RuntimeEnv.baseUrlOrNull(boundViewportState?.serverBaseUrl)
        val error =
          withContext(ioDispatcher) {
            performUnregisterOnIo(
              pushToken = tokenToUnregister,
              appVersion = appVersion,
              locale = locale,
              appBaseUrl = appBaseUrl,
              explicitCredential = null,
              activePolicy = activePolicy,
            )
          }
        if (error == null) {
          activeRegistration = null
          stateStore.publishNotificationsState(perm, false)
        }
        error
      }
      else -> "unavailable"
    }
  }

  /**
   * Handles an arriving push payload while the app is in the foreground (`STATE_SEMANTICS.md` §25
   * rule 4).
   *
   * When [NotificationsPolicy.foreground] is `"action"`, validates the payload against
   * [NotificationsPolicy.appRoutes] (clearing foreign routes so they never reach app handlers),
   * dispatches the root screen's `onNotification` action with `$event = {id, route, params, title,
   * body}`, and returns `true` so the caller suppresses the OS notification banner. Returns `false`
   * when `"banner"` is configured or notifications are disabled.
   */
  @JvmStatic
  @JvmOverloads
  fun onForegroundPush(
    payloadJson: String,
    stateStore: StateStore? = boundStateStore,
    viewportState: AetherHostState? = boundViewportState,
    layoutCache: LayoutCache? = boundLayoutCache,
    navigationListener: NavigationListener? = boundNavigationListener,
    context: Context? = boundActivityRef?.get() ?: boundContext,
  ): Boolean {
    val activePolicy = policy
    if (!activePolicy.enabled || activePolicy.foreground != "action") return false
    val parsed = StateStore.parseNotificationPayload(payloadJson, activePolicy.appRoutes)
    if (parsed.decision == "invalid_payload") return false
    val store = stateStore ?: return false
    val vs = viewportState ?: return false
    if (vs.getRawHandleOrZero() == 0L) return false
    val paramsMap = parseFlatJsonMap(parsed.paramsJson)
    val event =
      InteractionEvent.of(
        "id" to parsed.id,
        "route" to parsed.route,
        "params" to paramsMap,
        "title" to parsed.title,
        "body" to parsed.body,
      )
    val dispatchOnMain = Runnable {
      val vp = vs.getRawHandleOrZero()
      if (vp == 0L) return@Runnable
      val root = upbRoot(vp)
      if (!root.isValid) return@Runnable
      val action = root.findProtoAction(vp, "onNotification", viewportState = vs) ?: return@Runnable
      handleProtoAction(
        action = action,
        stateStore = store,
        scope = foregroundActionScope,
        navigationListener = navigationListener,
        layoutCache = layoutCache,
        context = context,
        onStateChanged = {
          boundOnStateChanged?.invoke()
          vs.stateStoreChangedWakeup?.invoke()
        },
        viewportState = vs,
        currentPath = vs.currentRoute,
        userInitiated = false,
        event = event,
      )
    }
    if (Looper.myLooper() == Looper.getMainLooper()) {
      dispatchOnMain.run()
    } else {
      mainHandler.post(dispatchOnMain)
    }
    return true
  }

  /**
   * Captures the outgoing account's freshest unregister [Credential] right before
   * `CredentialProvider.signOut()` or `switchAccount()` mutates the provider.
   */
  internal fun captureOutgoingCredentialIfNeeded() {
    val active = activeRegistration ?: return
    val activePolicy = policy
    if (!activePolicy.enabled) return
    val endpoint =
      activePolicy.unregisterEndpoint.ifBlank { NotificationsPolicy.DEFAULT_UNREGISTER_ENDPOINT }
    val resolvedUrl = RuntimeEnv.resolve(endpoint, active.appBaseUrl) ?: return
    val attached =
      Auth.attach(
        url = resolvedUrl,
        kind = AuthRequestKind.NOTIFICATIONS,
        appBaseUrl = active.appBaseUrl,
        trusted = true,
      )
    if (attached != null) {
      active.unregisterCredential = attached.credential
    }
  }

  /**
   * Invoked by [Auth.syncToStateStore] BEFORE clearing cached credentials or resetting
   * account-scoped state (`STATE_SEMANTICS.md` §25 rule 5).
   */
  internal fun onBeforeAuthSnapshot(snapshot: AuthSnapshot, store: StateStore) {
    if (snapshot.status == "unknown") return
    val active = activeRegistration ?: return
    if (active.store != null && active.store !== store) return
    val incomingAccountId =
      if (snapshot.status == "signed_in") snapshot.account?.id?.takeIf { it.isNotEmpty() } else null
    if (active.accountId == incomingAccountId) return

    // Refresh captured credential from Auth's cache if still present before cache clear.
    val activePolicy = policy
    val endpoint =
      activePolicy.unregisterEndpoint.ifBlank { NotificationsPolicy.DEFAULT_UNREGISTER_ENDPOINT }
    val resolvedUrl = RuntimeEnv.resolve(endpoint, active.appBaseUrl)
    val credential =
      active.unregisterCredential
        ?: resolvedUrl?.let {
          Auth.attach(it, AuthRequestKind.NOTIFICATIONS, active.appBaseUrl, trusted = true)
            ?.credential
        }
    activeRegistration = null
    val perm = currentPermission(store)
    store.publishNotificationsState(perm, false)
    if (activePolicy.enabled) {
      ioExecutor.execute {
        performUnregisterOnIo(
          pushToken = active.pushToken,
          appVersion = active.appVersion,
          locale = active.locale,
          appBaseUrl = active.appBaseUrl,
          explicitCredential = credential,
          activePolicy = activePolicy,
        )
      }
    }
  }

  /**
   * Invoked by [Auth.syncToStateStore] AFTER `applyAuthSnapshotJson` completes. When transitioning
   * to a new signed-in account with push permission granted and registration active, automatically
   * registers the push token for the new account (`STATE_SEMANTICS.md` §25 rule 5).
   */
  internal fun onAfterAuthSnapshot(snapshot: AuthSnapshot, store: StateStore, changed: Boolean) {
    if (!changed || snapshot.status != "signed_in" || snapshot.account == null) return
    val activePolicy = policy
    if (!activePolicy.enabled || !registrationDesired) return
    val incomingId = snapshot.account.id.takeIf { it.isNotEmpty() }
    val existing = activeRegistration
    if (existing != null && existing.accountId == incomingId) {
      if (existing.store == null || existing.store === store) {
        activeRegistration = existing.copy(store = store)
        store.publishNotificationsState(currentPermission(store), true)
      }
      return
    }
    val perm = currentPermission(store)
    if (perm != "granted" && perm != "provisional") return
    val transport = PlatformAdapterRegistry.pushTransport ?: return
    val ctx = boundActivityRef?.get() ?: boundContext
    ioExecutor.execute {
      val token =
        runCatching { runBlocking { transport.fetchToken(ctx) } }.getOrNull() ?: return@execute
      if (token.token.isBlank()) return@execute
      val err =
        performRegisterOnIo(
          pushToken = token,
          stateStore = store,
          context = ctx,
          activePolicy = activePolicy,
        )
      if (err == null) {
        store.publishNotificationsState(currentPermission(store, ctx), true)
        notifyStateChangedOnMain()
      }
    }
  }

  /** Invoked when a 401 refresh failure forces sign-out (`Auth.openAuthorized`). */
  internal fun onForcedSignOut(store: StateStore?) {
    val active = activeRegistration ?: return
    val targetStore = store ?: boundStateStore
    if (targetStore != null && active.store != null && active.store !== targetStore) return
    activeRegistration = null
    if (targetStore != null) {
      targetStore.publishNotificationsState(currentPermission(targetStore), false)
    }
    val activePolicy = policy
    if (activePolicy.enabled) {
      ioExecutor.execute {
        performUnregisterOnIo(
          pushToken = active.pushToken,
          appVersion = active.appVersion,
          locale = active.locale,
          appBaseUrl = active.appBaseUrl,
          explicitCredential = active.unregisterCredential,
          activePolicy = activePolicy,
        )
      }
    }
  }

  private fun rebindPushTransport(transport: PushTransport?) {
    if (observedTransport === transport && transportSubscription != null) return
    runCatching { transportSubscription?.close() }
    transportSubscription = null
    observedTransport = transport
    if (transport != null) {
      transportSubscription =
        runCatching { transport.observeTokenRefresh { newToken -> onTokenRefreshed(newToken) } }
          .getOrNull()
    }
  }

  private fun onTokenRefreshed(newToken: PushToken) {
    if (newToken.token.isBlank()) return
    val activePolicy = policy
    if (!activePolicy.enabled) return
    val current = activeRegistration
    if (current == null && !registrationDesired) return
    val store = current?.store ?: boundStateStore ?: return
    val ctx = boundActivityRef?.get() ?: boundContext
    val perm = currentPermission(store, ctx)
    if (perm != "granted" && perm != "provisional") return
    ioExecutor.execute {
      val err =
        performRegisterOnIo(
          pushToken = newToken,
          stateStore = store,
          context = ctx,
          activePolicy = activePolicy,
        )
      if (err == null) {
        store.publishNotificationsState(currentPermission(store, ctx), true)
        notifyStateChangedOnMain()
      }
    }
  }

  private fun performRegisterOnIo(
    pushToken: PushToken,
    stateStore: StateStore,
    context: Context?,
    activePolicy: NotificationsPolicy,
  ): String? {
    val endpoint =
      activePolicy.registerEndpoint.ifBlank { NotificationsPolicy.DEFAULT_REGISTER_ENDPOINT }
    val appBaseUrl = RuntimeEnv.baseUrlOrNull(boundViewportState?.serverBaseUrl)
    val resolvedUrl = RuntimeEnv.resolve(endpoint, appBaseUrl) ?: return "failed"

    val authPolicy = Auth.policy
    if (authPolicy.enabled) {
      val neededAuth =
        LayoutCache.authAttachment(
          authPolicy,
          AuthRequestKind.NOTIFICATIONS.code,
          resolvedUrl,
          appBaseUrl.orEmpty(),
          0,
          true,
        )
      if (neededAuth != 0) {
        val authStatus = stateStore.getState("sys.auth.status").orEmpty()
        if (authStatus != "signed_in" || !Auth.hasProvider()) {
          return "unauthenticated"
        }
      }
    }

    val appVersion = resolveAppVersion(context)
    val locale = resolveRegistrationLocale()
    val bodyBytes =
      encodeRegistrationBody(
          token = pushToken.token,
          platform = pushToken.platform.ifBlank { "android" },
          transport =
            pushToken.transport.ifBlank { activePolicy.androidTransport.ifBlank { "fcm" } },
          appVersion = appVersion,
          locale = locale,
        )
        .toByteArray(Charsets.UTF_8)

    val statusCode =
      try {
        val conn =
          Auth.openAuthorized(
            url = resolvedUrl,
            kind = AuthRequestKind.NOTIFICATIONS,
            appBaseUrl = appBaseUrl,
            trusted = true,
            open = { openJsonPostConnection(resolvedUrl, bodyBytes.size) },
            send = { c -> c.outputStream.use { it.write(bodyBytes) } },
          )
        try {
          drainQuietly(conn)
          conn.responseCode
        } finally {
          conn.disconnect()
        }
      } catch (e: Exception) {
        Log.w("NOTIFICATIONS: register POST failed: ${e.javaClass.simpleName}")
        return "failed"
      }

    if (statusCode == HttpURLConnection.HTTP_UNAUTHORIZED && authPolicy.enabled) {
      return "unauthenticated"
    }
    if (statusCode !in 200..299) {
      return "failed"
    }

    val unregisterEndpoint =
      activePolicy.unregisterEndpoint.ifBlank { NotificationsPolicy.DEFAULT_UNREGISTER_ENDPOINT }
    val unregisterUrl = RuntimeEnv.resolve(unregisterEndpoint, appBaseUrl)
    val capturedUnregisterCred = unregisterUrl?.let {
      Auth.attach(it, AuthRequestKind.NOTIFICATIONS, appBaseUrl, trusted = true)?.credential
    }
    val accountId = currentSignedInAccountId(stateStore)
    activeRegistration =
      ActiveRegistration(
        pushToken = pushToken,
        accountId = accountId,
        appVersion = appVersion,
        locale = locale,
        appBaseUrl = appBaseUrl,
        unregisterCredential = capturedUnregisterCred,
        store = stateStore,
      )
    return null
  }

  private fun performUnregisterOnIo(
    pushToken: PushToken,
    appVersion: String,
    locale: String,
    appBaseUrl: String?,
    explicitCredential: Credential?,
    activePolicy: NotificationsPolicy,
  ): String? {
    val endpoint =
      activePolicy.unregisterEndpoint.ifBlank { NotificationsPolicy.DEFAULT_UNREGISTER_ENDPOINT }
    val resolvedUrl = RuntimeEnv.resolve(endpoint, appBaseUrl) ?: return "failed"
    val bodyBytes =
      encodeRegistrationBody(
          token = pushToken.token,
          platform = pushToken.platform.ifBlank { "android" },
          transport =
            pushToken.transport.ifBlank { activePolicy.androidTransport.ifBlank { "fcm" } },
          appVersion = appVersion,
          locale = locale,
        )
        .toByteArray(Charsets.UTF_8)

    val statusCode =
      try {
        val conn =
          if (explicitCredential != null) {
            Auth.sendWithCredential(
              conn = openJsonPostConnection(resolvedUrl, bodyBytes.size),
              credential = explicitCredential,
              send = { c -> c.outputStream.use { it.write(bodyBytes) } },
            )
          } else {
            Auth.openAuthorized(
              url = resolvedUrl,
              kind = AuthRequestKind.NOTIFICATIONS,
              appBaseUrl = appBaseUrl,
              trusted = true,
              open = { openJsonPostConnection(resolvedUrl, bodyBytes.size) },
              send = { c -> c.outputStream.use { it.write(bodyBytes) } },
            )
          }
        try {
          drainQuietly(conn)
          conn.responseCode
        } finally {
          conn.disconnect()
        }
      } catch (e: Exception) {
        Log.w("NOTIFICATIONS: unregister POST failed: ${e.javaClass.simpleName}")
        return "failed"
      }

    return if (statusCode in 200..299) null else "failed"
  }

  private fun openJsonPostConnection(url: String, contentLength: Int): HttpURLConnection {
    val conn = urlConnectionFactory(URL(url))
    conn.requestMethod = "POST"
    conn.doOutput = true
    conn.connectTimeout = HTTP_TIMEOUT_MS
    conn.readTimeout = HTTP_TIMEOUT_MS
    conn.setRequestProperty("Content-Type", "application/json; charset=utf-8")
    conn.setRequestProperty("Accept", "application/json")
    conn.setFixedLengthStreamingMode(contentLength)
    return conn
  }

  private fun drainQuietly(conn: HttpURLConnection) {
    runCatching {
      val code = conn.responseCode
      val stream = if (code in 200..299) conn.inputStream else conn.errorStream
      stream?.use { it.readBytes() }
    }
  }

  private fun currentSignedInAccountId(store: StateStore): String? {
    if (store.getState("sys.auth.status") != "signed_in") return null
    val providerId = runCatching { Auth.provider?.currentAccount()?.id }.getOrNull()
    if (!providerId.isNullOrEmpty()) return providerId
    val accountJson = store.getState("sys.auth.account").orEmpty()
    if (accountJson.startsWith("{")) {
      return Json.displayString(Json.parseObject(accountJson)?.get("id"))?.takeIf {
        it.isNotEmpty()
      }
    }
    return null
  }

  private fun currentPermission(
    store: StateStore,
    context: Context? = boundActivityRef?.get() ?: boundContext,
  ): String {
    permissionOverrideForTest?.invoke()?.let {
      return it
    }
    if (context != null) return resolvePermission(context)
    return store.getState("sys.notifications.permission")?.takeIf { it.isNotEmpty() } ?: "default"
  }

  private fun isRegisteredFor(store: StateStore): Boolean =
    activeRegistration?.let { it.store === store } == true ||
      store.getState("sys.notifications.registered") == "true"

  private fun resolveAppVersion(context: Context?): String {
    if (configuredAppVersion.isNotBlank()) return configuredAppVersion
    val ctx = context ?: boundContext
    if (ctx != null) {
      val pkgVersion =
        runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }
          .getOrNull()
      if (!pkgVersion.isNullOrBlank()) return pkgVersion
    }
    return SseClient.DEFAULT_CLIENT_VERSION
  }

  private fun resolveRegistrationLocale(): String =
    resolveAcceptLanguageHeader().substringBefore(',').trim().ifEmpty { "en" }

  private fun notifyStateChangedOnMain() {
    val cb = boundOnStateChanged ?: return
    if (Looper.myLooper() == Looper.getMainLooper()) cb() else mainHandler.post(cb)
  }

  private suspend fun defaultRequestPostNotifications(context: Context?): Boolean? {
    val ctx = context ?: boundActivityRef?.get() ?: boundContext ?: return null
    if (Build.VERSION.SDK_INT < 33) {
      return areOsNotificationsEnabled(ctx)
    }
    if (
      ContextCompat.checkSelfPermission(ctx, POST_NOTIFICATIONS_PERMISSION) ==
        PackageManager.PERMISSION_GRANTED
    ) {
      return areOsNotificationsEnabled(ctx)
    }
    val activity =
      (unwrapActivity(ctx) ?: boundActivityRef?.get()) as? ComponentActivity ?: return null
    return withContext(Dispatchers.Main.immediate) {
      suspendCancellableCoroutine { cont ->
        val key = "aether_post_notifications_${nextPermissionRequestId.incrementAndGet()}"
        var launcher: ActivityResultLauncher<String>? = null
        launcher =
          activity.activityResultRegistry.register(
            key,
            ActivityResultContracts.RequestPermission(),
          ) { granted ->
            runCatching { launcher?.unregister() }
            if (cont.isActive) {
              cont.resume(granted && areOsNotificationsEnabled(activity))
            }
          }
        cont.invokeOnCancellation { runCatching { launcher.unregister() } }
        launcher.launch(POST_NOTIFICATIONS_PERMISSION)
      }
    }
  }

  private fun areOsNotificationsEnabled(context: Context): Boolean =
    runCatching { NotificationManagerCompat.from(context).areNotificationsEnabled() }
      .getOrDefault(true)

  private fun wasPrompted(context: Context): Boolean {
    if (promptedInMemory) return true
    return runCatching {
        context
          .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
          .getBoolean(PREF_PROMPTED_KEY, false)
      }
      .getOrDefault(false)
  }

  private fun recordPrompted(context: Context?) {
    promptedInMemory = true
    if (context != null) {
      runCatching {
        context
          .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
          .edit()
          .putBoolean(PREF_PROMPTED_KEY, true)
          .apply()
      }
    }
  }

  private fun importanceConstant(importance: String): Int =
    when (importance.trim().lowercase()) {
      "min" -> NotificationManager.IMPORTANCE_MIN
      "low" -> NotificationManager.IMPORTANCE_LOW
      "high" -> NotificationManager.IMPORTANCE_HIGH
      else -> NotificationManager.IMPORTANCE_DEFAULT
    }

  private fun unwrapActivity(context: Context?): Activity? {
    var cur = context
    var guard = 0
    while (cur != null && guard++ < 16) {
      if (cur is Activity) return cur
      cur = (cur as? ContextWrapper)?.baseContext
    }
    return null
  }

  internal fun parseFlatJsonMap(jsonStr: String): Map<String, Any> {
    val trimmed = jsonStr.trim()
    if (trimmed.isEmpty() || trimmed == "{}") return emptyMap()
    val obj = Json.parseObject(trimmed) ?: return emptyMap()
    val out = LinkedHashMap<String, Any>()
    for ((k, v) in obj) {
      Json.displayString(v)?.let { out[k] = it }
    }
    return out
  }

  internal fun encodeRegistrationBody(
    token: String,
    platform: String,
    transport: String,
    appVersion: String,
    locale: String,
  ): String =
    buildString(160) {
      append("{\"token\":")
      appendJsonString(token)
      append(",\"platform\":")
      appendJsonString(platform)
      append(",\"transport\":")
      appendJsonString(transport)
      append(",\"appVersion\":")
      appendJsonString(appVersion)
      append(",\"locale\":")
      appendJsonString(locale)
      append('}')
    }

  private fun StringBuilder.appendJsonString(value: String) {
    append('"')
    for (ch in value) {
      when (ch) {
        '"' -> append("\\\"")
        '\\' -> append("\\\\")
        '\b' -> append("\\b")
        '\u000C' -> append("\\f")
        '\n' -> append("\\n")
        '\r' -> append("\\r")
        '\t' -> append("\\t")
        else ->
          if (ch < ' ') {
            append("\\u").append(ch.code.toString(16).padStart(4, '0'))
          } else {
            append(ch)
          }
      }
    }
    append('"')
  }

  /** Blocks until all queued async push registration/unregistration tasks finish (for tests). */
  fun flushForTest() {
    runCatching { ioExecutor.submit {}.get(5, TimeUnit.SECONDS) }
  }

  /** Resets process-wide state between unit tests. */
  internal fun resetForTest(context: Context? = boundContext) {
    flushForTest()
    policy = NotificationsPolicy.CLOSED
    activeRegistration = null
    registrationDesired = false
    promptedInMemory = false
    permissionOverrideForTest = null
    permissionRequester = NotificationPermissionRequester { ctx ->
      defaultRequestPostNotifications(ctx)
    }
    configuredAppVersion = ""
    boundStateStore = null
    boundLayoutCache = null
    boundViewportState = null
    boundNavigationListener = null
    boundOnStateChanged = null
    boundActivityRef = null
    if (context != null) {
      runCatching {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit().clear().commit()
      }
    }
    boundContext = null
    rebindPushTransport(PlatformAdapterRegistry.pushTransport)
  }
}
