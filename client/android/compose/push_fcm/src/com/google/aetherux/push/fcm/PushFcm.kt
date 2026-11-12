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

package com.google.aetherux.push.fcm

import android.app.Activity
import android.app.ActivityManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.PendingIntentCompat
import com.google.aetherux.adapter.PlatformAdapterRegistry
import com.google.aetherux.adapter.PushToken
import com.google.aetherux.adapter.PushTransport
import com.google.aetherux.render.Intents
import com.google.aetherux.render.Log
import com.google.aetherux.render.Notifications
import com.google.aetherux.render.StateStore
import java.io.Closeable
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine
import org.json.JSONObject

/** Pluggable token source backing [FcmPushTransport]. */
fun interface FcmTokenProvider {
  suspend fun getToken(context: Context?): String?
}

/**
 * Optional Firebase Cloud Messaging module (`aether_push_fcm`, `STATE_SEMANTICS.md` §25 / §C.2).
 *
 * Linked when `notifications.android.transport` is `"fcm"` (the Android default when
 * `notifications` is enabled). Installs [FcmPushTransport] on
 * [PlatformAdapterRegistry.pushTransport], forwards `onNewToken` rotations to trigger automatic
 * re-registration, and posts OS notifications carrying a [PendingIntent] to the host activity (or
 * dispatches foreground `onNotification` actions when `notifications.foreground == "action"`).
 *
 * Bridges to `com.google.firebase.messaging.FirebaseMessaging` via reflection when the Firebase
 * Messaging AAR is on the app's Gradle classpath, so `aether_push_fcm` compiles cleanly in hermetic
 * builds without pulling Play Services / Firebase protobuf runtimes into the SDK graph.
 */
object PushFcm {
  const val TRANSPORT_FCM = "fcm"

  private val nextNotificationId = AtomicInteger(10_000)

  /** Active [FcmPushTransport] instance managed by this module. */
  @Volatile var transport: FcmPushTransport = FcmPushTransport()

  /** Optional foreground-process check override for deterministic unit testing. */
  @Volatile internal var isAppInForegroundOverrideForTest: ((Context) -> Boolean)? = null

  /**
   * Registers [FcmPushTransport] as [PlatformAdapterRegistry.pushTransport]. Safe to call from
   * `Application.onCreate` or `MainActivity.onCreate`.
   */
  @JvmStatic
  @JvmOverloads
  fun install(customTokenProvider: FcmTokenProvider? = null): FcmPushTransport {
    val active =
      if (customTokenProvider != null) {
        FcmPushTransport(customTokenProvider).also { transport = it }
      } else {
        transport
      }
    PlatformAdapterRegistry.pushTransport = active
    return active
  }

  /**
   * Unregisters [transport] from [PlatformAdapterRegistry.pushTransport] if currently installed.
   */
  @JvmStatic
  fun uninstall() {
    if (PlatformAdapterRegistry.pushTransport === transport) {
      PlatformAdapterRegistry.pushTransport = null
    }
  }

  /**
   * Called by `FirebaseMessagingService.onNewToken(token)` when FCM rotates the registration token.
   * Notifies [Notifications] so active registrations re-register automatically.
   */
  @JvmStatic
  fun onNewToken(token: String) {
    val trimmed = token.trim()
    if (trimmed.isEmpty()) return
    if (PlatformAdapterRegistry.pushTransport == null) {
      PlatformAdapterRegistry.pushTransport = transport
    }
    transport.notifyTokenRefreshed(trimmed)
  }

  /**
   * Handles an incoming FCM message (`FirebaseMessagingService.onMessageReceived`).
   *
   * - When the app is in the foreground and `notifications.foreground == "action"`, dispatches the
   *   active root screen's `onNotification` action via [Notifications.onForegroundPush] and
   *   suppresses the OS banner (returns `false`).
   * - Otherwise builds and posts a system notification on the payload's `channel` (falling back to
   *   [Notifications.DEFAULT_CHANNEL_ID]) with a [PendingIntent] targeting the host launcher
   *   activity carrying [Intents.EXTRA_AETHER_PAYLOAD] (returns `true` if posted).
   */
  @JvmStatic
  @JvmOverloads
  fun onMessageReceived(
    context: Context,
    data: Map<String, String>,
    notificationTitle: String? = null,
    notificationBody: String? = null,
    hostActivityClass: Class<out Activity>? = null,
    smallIconResId: Int = 0,
  ): Boolean {
    val payloadJson =
      buildPayloadEnvelopeJson(data, notificationTitle, notificationBody) ?: return false
    val policy = Notifications.policy
    if (!policy.enabled) return false

    if (
      isAppInForeground(context) && Notifications.onForegroundPush(payloadJson, context = context)
    ) {
      return false
    }

    val parsed = StateStore.parseNotificationPayload(payloadJson, policy.appRoutes)
    if (parsed.decision == "invalid_payload") return false

    Notifications.ensureChannelsCreated(context, policy.channels)
    val channelId = parsed.channel.ifBlank { Notifications.DEFAULT_CHANNEL_ID }
    val title = parsed.title.ifBlank { notificationTitle.orEmpty() }
    val body = parsed.body.ifBlank { notificationBody.orEmpty() }

    val launchIntent = buildTapIntent(context, payloadJson, hostActivityClass) ?: return false
    val requestCode =
      if (parsed.id.isNotEmpty()) parsed.id.hashCode() else nextNotificationId.incrementAndGet()
    val pendingIntent =
      PendingIntentCompat.getActivity(
        context,
        requestCode,
        launchIntent,
        PendingIntent.FLAG_UPDATE_CURRENT,
        /* isMutable= */ false,
      )

    val iconRes =
      when {
        smallIconResId != 0 -> smallIconResId
        context.applicationInfo.icon != 0 -> context.applicationInfo.icon
        else -> android.R.drawable.sym_def_app_icon
      }

    val notification =
      NotificationCompat.Builder(context, channelId)
        .setSmallIcon(iconRes)
        .setContentTitle(title)
        .setContentText(body)
        .setAutoCancel(true)
        .setPriority(NotificationCompat.PRIORITY_DEFAULT)
        .setContentIntent(pendingIntent)
        .build()

    val notifyId = if (parsed.id.isNotEmpty()) parsed.id.hashCode() else requestCode
    val tag = parsed.id.takeIf { it.isNotEmpty() }
    return try {
      NotificationManagerCompat.from(context).notify(tag, notifyId, notification)
      true
    } catch (e: SecurityException) {
      Log.w("FCM notification suppressed: missing POST_NOTIFICATIONS (${e.javaClass.simpleName})")
      false
    }
  }

  internal fun buildPayloadEnvelopeJson(
    data: Map<String, String>,
    notificationTitle: String?,
    notificationBody: String?,
  ): String? {
    val rawAether = data["aether"]?.trim()
    val envelope = JSONObject()
    if (!rawAether.isNullOrEmpty()) {
      val parsed = runCatching { JSONObject(rawAether) }.getOrNull() ?: return null
      if (parsed.has("aether")) {
        // Already an envelope JSON object; merge top-level title/body if absent.
        if (!parsed.has("title")) {
          (notificationTitle ?: data["title"])
            ?.takeIf { it.isNotEmpty() }
            ?.let { parsed.put("title", it) }
        }
        if (!parsed.has("body")) {
          (notificationBody ?: data["body"])
            ?.takeIf { it.isNotEmpty() }
            ?.let { parsed.put("body", it) }
        }
        return parsed.toString()
      }
      envelope.put("aether", parsed)
    } else if (
      notificationTitle != null ||
        notificationBody != null ||
        data.containsKey("title") ||
        data.containsKey("body")
    ) {
      val inner = JSONObject()
      data["id"]?.takeIf { it.isNotEmpty() }?.let { inner.put("id", it) }
      data["route"]?.takeIf { it.isNotEmpty() }?.let { inner.put("route", it) }
      data["channel"]?.takeIf { it.isNotEmpty() }?.let { inner.put("channel", it) }
      envelope.put("aether", inner)
    } else {
      return null
    }
    (notificationTitle ?: data["title"])
      ?.takeIf { it.isNotEmpty() }
      ?.let { envelope.put("title", it) }
    (notificationBody ?: data["body"])?.takeIf { it.isNotEmpty() }?.let { envelope.put("body", it) }
    return envelope.toString()
  }

  private fun buildTapIntent(
    context: Context,
    payloadJson: String,
    hostActivityClass: Class<out Activity>?,
  ): Intent? {
    val base =
      if (hostActivityClass != null) {
        Intent(context, hostActivityClass)
      } else {
        context.packageManager.getLaunchIntentForPackage(context.packageName)
          ?: Intent(Intent.ACTION_MAIN).setPackage(context.packageName)
      }
    base.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
    base.putExtra(Intents.EXTRA_AETHER_PAYLOAD, payloadJson)
    return base
  }

  private fun isAppInForeground(context: Context): Boolean {
    isAppInForegroundOverrideForTest?.invoke(context)?.let {
      return it
    }
    val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager ?: return false
    val myPid = android.os.Process.myPid()
    val procs = runCatching { am.runningAppProcesses }.getOrNull() ?: return false
    return procs.any {
      it.pid == myPid &&
        it.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }
  }
}

/**
 * [PushTransport] backed by Firebase Cloud Messaging (`FirebaseMessaging.getInstance().token` at
 * runtime, or an injected [FcmTokenProvider]).
 */
class FcmPushTransport(private val tokenProvider: FcmTokenProvider = ReflectionFcmTokenProvider) :
  PushTransport {
  override val transportName: String = PushFcm.TRANSPORT_FCM

  private val listeners = CopyOnWriteArrayList<(PushToken) -> Unit>()
  @Volatile private var latestRotatedToken: String? = null

  override suspend fun fetchToken(context: Context?): PushToken? {
    val raw =
      tokenProvider.getToken(context)?.trim()?.takeIf { it.isNotEmpty() }
        ?: latestRotatedToken
        ?: return null
    return PushToken(platform = "android", token = raw, transport = transportName)
  }

  override fun observeTokenRefresh(listener: (PushToken) -> Unit): Closeable {
    listeners.add(listener)
    return Closeable { listeners.remove(listener) }
  }

  internal fun notifyTokenRefreshed(token: String) {
    latestRotatedToken = token
    val pushToken = PushToken(platform = "android", token = token, transport = transportName)
    for (listener in listeners) {
      runCatching { listener(pushToken) }
    }
  }
}

/**
 * Default [FcmTokenProvider] that invokes `FirebaseMessaging.getInstance().getToken()` via
 * reflection when `com.google.firebase:firebase-messaging` is linked on the runtime classpath.
 */
internal object ReflectionFcmTokenProvider : FcmTokenProvider {
  override suspend fun getToken(context: Context?): String? {
    val fmClass =
      runCatching { Class.forName("com.google.firebase.messaging.FirebaseMessaging") }.getOrNull()
        ?: return null
    val instance =
      runCatching { fmClass.getMethod("getInstance").invoke(null) }.getOrNull() ?: return null
    val task =
      runCatching { fmClass.getMethod("getToken").invoke(instance) }.getOrNull() ?: return null
    val listenerInterface =
      runCatching { Class.forName("com.google.android.gms.tasks.OnCompleteListener") }.getOrNull()
        ?: return null
    return suspendCancellableCoroutine { cont ->
      try {
        val proxy =
          java.lang.reflect.Proxy.newProxyInstance(
            listenerInterface.classLoader,
            arrayOf(listenerInterface),
          ) { _, method, args ->
            if (method.name == "onComplete" && args != null && args.isNotEmpty()) {
              val completed = args[0]
              val isSuccessful =
                runCatching {
                    completed?.javaClass?.getMethod("isSuccessful")?.invoke(completed) as? Boolean
                  }
                  .getOrDefault(false) == true
              val token =
                if (isSuccessful) {
                  runCatching {
                      completed?.javaClass?.getMethod("getResult")?.invoke(completed) as? String
                    }
                    .getOrNull()
                } else {
                  null
                }
              if (cont.isActive) cont.resume(token)
            }
            null
          }
        task.javaClass.getMethod("addOnCompleteListener", listenerInterface).invoke(task, proxy)
      } catch (_: Exception) {
        if (cont.isActive) cont.resume(null)
      }
    }
  }
}

/**
 * Intent-level FCM messaging service (`com.google.aetherux.push.fcm.FcmMessagingService`) usable
 * directly in manifests or via the generated `FirebaseMessagingService` bridge staged by
 * `tools/build_platform.py` when `firebase-messaging` is linked.
 */
class FcmMessagingService : Service() {
  override fun onCreate() {
    super.onCreate()
    if (PlatformAdapterRegistry.pushTransport == null) {
      PushFcm.install()
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent != null) {
      handleMessagingIntent(applicationContext, intent)
    }
    stopSelfResult(startId)
    return START_NOT_STICKY
  }

  companion object {
    const val EXTRA_NEW_TOKEN = "token"

    @JvmStatic
    fun handleMessagingIntent(context: Context, intent: Intent) {
      val extras = intent.extras ?: return
      val newToken = extras.getString("new_token")
      if (!newToken.isNullOrBlank()) {
        PushFcm.onNewToken(newToken)
        return
      }
      val data = LinkedHashMap<String, String>()
      for (key in extras.keySet()) {
        val v = extras.getString(key)
        if (v != null) {
          data[key] = v
        }
      }
      val title = data["gcm.notification.title"] ?: data["title"]
      val body = data["gcm.notification.body"] ?: data["body"]
      PushFcm.onMessageReceived(
        context = context,
        data = data,
        notificationTitle = title,
        notificationBody = body,
      )
    }
  }
}
