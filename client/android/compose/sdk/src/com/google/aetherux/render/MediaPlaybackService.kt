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

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.os.Build
import android.os.IBinder
import java.lang.ref.WeakReference

/**
 * The `mediaPlayback` foreground service that keeps the media session owner playing while the app
 * is in the background (STATE_SEMANTICS.md §23 rule 2), with a `MediaStyle` notification bound to
 * the session.
 *
 * The SDK's manifest declares it disabled; the bundler enables it, and adds `FOREGROUND_SERVICE` /
 * `FOREGROUND_SERVICE_MEDIA_PLAYBACK` (and `POST_NOTIFICATIONS`), only when
 * `media.background_audio` is on. [MediaSessions] starts and stops it.
 */
class MediaPlaybackService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    instance = WeakReference(this)
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    post(foreground = true)
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    if (instance?.get() === this) instance = null
    super.onDestroy()
  }

  private fun post(foreground: Boolean) {
    val notification = buildNotification() ?: return
    if (foreground) {
      if (Build.VERSION.SDK_INT >= 29) {
        startForeground(
          NOTIFICATION_ID,
          notification,
          ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK,
        )
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
    } else {
      getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION_ID, notification)
    }
  }

  private fun buildNotification(): Notification? {
    val token = token ?: return null
    val nm = getSystemService(NotificationManager::class.java) ?: return null
    if (nm.getNotificationChannel(CHANNEL_ID) == null) {
      nm.createNotificationChannel(
        NotificationChannel(CHANNEL_ID, "Media playback", NotificationManager.IMPORTANCE_LOW)
      )
    }
    val metadata = MediaController(this, token).metadata
    val launch =
      packageManager.getLaunchIntentForPackage(packageName)?.let {
        PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
      }
    val icon = applicationInfo.icon.takeIf { it != 0 } ?: android.R.drawable.ic_media_play
    return Notification.Builder(this, CHANNEL_ID)
      .setSmallIcon(icon)
      .setContentTitle(metadata?.getString(MediaMetadata.METADATA_KEY_TITLE).orEmpty())
      .setContentText(metadata?.getString(MediaMetadata.METADATA_KEY_ARTIST).orEmpty())
      .setLargeIcon(metadata?.getBitmap(MediaMetadata.METADATA_KEY_ART))
      .setContentIntent(launch)
      .setVisibility(Notification.VISIBILITY_PUBLIC)
      .setStyle(Notification.MediaStyle().setMediaSession(token))
      .build()
  }

  companion object {
    private const val CHANNEL_ID = "aether_media_playback"
    private const val NOTIFICATION_ID = 0xAE7

    @Volatile private var token: MediaSession.Token? = null
    @Volatile private var instance: WeakReference<MediaPlaybackService>? = null

    /** Whether the app's manifest enables the service (the bundler does with background audio). */
    @JvmStatic
    fun isEnabled(context: Context): Boolean {
      val component = ComponentName(context, MediaPlaybackService::class.java)
      return try {
        val pm = context.packageManager
        when (pm.getComponentEnabledSetting(component)) {
          PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
          PackageManager.COMPONENT_ENABLED_STATE_DEFAULT ->
            pm.getServiceInfo(component, PackageManager.MATCH_DISABLED_COMPONENTS).enabled
          else -> false
        }
      } catch (_: PackageManager.NameNotFoundException) {
        false
      }
    }

    internal fun start(context: Context, session: MediaSession?): Boolean {
      token = session?.sessionToken ?: return false
      return try {
        context.startForegroundService(Intent(context, MediaPlaybackService::class.java))
        true
      } catch (e: Exception) {
        // ForegroundServiceStartNotAllowedException (the app is in the background) or a missing
        // FOREGROUND_SERVICE_MEDIA_PLAYBACK permission.
        Log.w("Media playback service did not start: ${e.message}")
        false
      }
    }

    /** Re-posts the notification with the session's current metadata. */
    internal fun refresh(session: MediaSession) {
      token = session.sessionToken
      instance?.get()?.post(foreground = false)
    }

    /** Playback paused: no longer foreground, but the notification stays to resume it. */
    internal fun detach(context: Context) {
      instance?.get()?.stopForeground(Service.STOP_FOREGROUND_DETACH)
    }

    /** The session ended. */
    internal fun stop(context: Context?) {
      val ctx = context ?: return
      if (instance?.get() == null) return
      ctx.stopService(Intent(ctx, MediaPlaybackService::class.java))
      ctx.getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_ID)
      token = null
    }
  }
}
