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

package com.google.aetherux.cast

import android.content.Context
import android.content.pm.PackageManager
import com.google.aetherux.render.Log
import com.google.aetherux.render.MediaSessionPlayer
import com.google.aetherux.render.MediaSessionSnapshot
import com.google.aetherux.render.MediaSessions
import com.google.aetherux.render.RemotePlayback
import com.google.aetherux.render.RemotePlaybackAdapter
import com.google.aetherux.render.RemotePlaybackRequest

/**
 * Opt-in Google Cast module (`aether_media_cast`, STATE_SEMANTICS.md §23 / §A.6 rule 2).
 *
 * Linked only when the app's `media.remote_playback` lists `"cast"` and the compiled bundle sets
 * `MediaPolicy.remote_playback_used`. Registers a [RemotePlaybackAdapter] with [RemotePlayback] at
 * startup via [MediaCast.install], resolves the Cast receiver application ID from
 * `media.cast_receiver_app_id` or manifest `<meta-data>`, and bridges the media controller contract
 * (load, play, pause, seek, playback rate) and session connect/disconnect events onto Cast.
 */
object MediaCast : RemotePlaybackAdapter {
  /** Default Media Receiver application ID when `media.cast_receiver_app_id` is unset. */
  const val DEFAULT_CAST_RECEIVER_APP_ID = "CC1AD845"

  /** Manifest `<meta-data>` key written by `tools/scaffolder.py` when Cast is enabled. */
  const val META_RECEIVER_APP_ID = "com.google.aetherux.cast.RECEIVER_APP_ID"

  override val routes: Set<String> = setOf("cast")

  @Volatile var transport: CastTransport = ReflectionCastTransport()

  /**
   * Registers [MediaCast] as the active [RemotePlayback.adapter]. Call from `Application.onCreate`
   * or `MainActivity.onCreate` when the Cast module is linked.
   */
  @JvmStatic
  @JvmOverloads
  fun install(customTransport: CastTransport? = null) {
    if (customTransport != null) {
      transport = customTransport
    }
    RemotePlayback.adapter = this
  }

  /** Unregisters [MediaCast] if it is the current adapter. */
  @JvmStatic
  fun uninstall() {
    if (RemotePlayback.adapter === this) {
      RemotePlayback.adapter = null
    }
  }

  /**
   * Resolves the Cast receiver application ID in priority order:
   * 1. [requestReceiverId] from the [RemotePlaybackRequest]
   * 2. [MediaSessions.policy.castReceiverAppId] from the bundle's `AppPolicy.media`
   * 3. `<meta-data android:name="com.google.aetherux.cast.RECEIVER_APP_ID" />` in the manifest
   * 4. [DEFAULT_CAST_RECEIVER_APP_ID] (`"CC1AD845"`)
   */
  @JvmStatic
  fun resolveReceiverAppId(context: Context?, requestReceiverId: String = ""): String {
    if (requestReceiverId.isNotBlank()) return requestReceiverId.trim()
    val policyId = MediaSessions.policy.castReceiverAppId
    if (policyId.isNotBlank()) return policyId.trim()
    if (context != null) {
      try {
        val ai =
          context.packageManager.getApplicationInfo(
            context.packageName,
            PackageManager.GET_META_DATA,
          )
        val metaId = ai.metaData?.getString(META_RECEIVER_APP_ID)
        if (!metaId.isNullOrBlank()) return metaId.trim()
      } catch (_: Exception) {}
    }
    return DEFAULT_CAST_RECEIVER_APP_ID
  }

  override fun requestRoutePicker(
    context: Context,
    request: RemotePlaybackRequest,
    onChange: (connected: Boolean, deviceName: String) -> Unit,
  ) {
    val receiverId = resolveReceiverAppId(context, request.castReceiverAppId)
    val resolvedRequest =
      if (request.castReceiverAppId == receiverId) request
      else request.copy(castReceiverAppId = receiverId)
    transport.openRoutePicker(context, receiverId, resolvedRequest, onChange)
  }
}

/**
 * Bridge mapping the Aether media controller contract (load, play, pause, seek, rate) onto a Cast
 * `RemoteMediaClient` session.
 */
interface CastRemoteMediaClient {
  val deviceName: String

  fun load(request: RemotePlaybackRequest)

  fun play()

  fun pause()

  fun seekTo(seconds: Double)

  fun setPlaybackRate(rate: Float)

  fun snapshot(): MediaSessionSnapshot
}

/** Pluggable Cast transport backing [MediaCast]. */
interface CastTransport {
  val remoteMediaClient: CastRemoteMediaClient?

  fun openRoutePicker(
    context: Context,
    receiverAppId: String,
    request: RemotePlaybackRequest,
    onChange: (connected: Boolean, deviceName: String) -> Unit,
  )
}

/**
 * Wraps a [CastRemoteMediaClient] as a [MediaSessionPlayer] so lock-screen and remote commands
 * route directly to the active Cast session when a node is casting.
 */
class CastMediaSessionPlayer(
  private val client: CastRemoteMediaClient,
  private val onTriggerCallback: (String) -> Unit = {},
) : MediaSessionPlayer {
  override fun play() = client.play()

  override fun pause() = client.pause()

  override fun seekTo(seconds: Double) = client.seekTo(seconds)

  override fun snapshot(): MediaSessionSnapshot = client.snapshot()

  override fun fireTrigger(trigger: String) = onTriggerCallback(trigger)

  override fun onSessionChanged(owner: Boolean) {}

  override fun onPipChanged(active: Boolean) {}
}

/**
 * Manifest `OPTIONS_PROVIDER_CLASS_NAME` entry (`com.google.aetherux.cast.CastOptionsProvider`)
 * staged by `tools/scaffolder.py` when `"cast"` is enabled and used.
 *
 * Uses reflection to construct `com.google.android.gms.cast.framework.CastOptions` at runtime when
 * the Play Services Cast framework AAR is linked in the app's Gradle build, so `aether_media_cast`
 * compiles cleanly in hermetic Bazel builds without requiring the proprietary Play Services Cast
 * SDK in the monorepo dependency graph.
 */
class CastOptionsProvider {
  fun getCastOptions(context: Context): Any? {
    val receiverId = MediaCast.resolveReceiverAppId(context)
    return try {
      val builderClass = Class.forName("com.google.android.gms.cast.framework.CastOptions\$Builder")
      val builder = builderClass.getDeclaredConstructor().newInstance()
      builderClass
        .getMethod("setReceiverApplicationId", String::class.java)
        .invoke(builder, receiverId)
      builderClass.getMethod("build").invoke(builder)
    } catch (_: Exception) {
      null
    }
  }

  fun getAdditionalSessionProviders(context: Context): List<Any>? = null
}

/**
 * Default [CastTransport] that bridges to `com.google.android.gms.cast.framework.CastContext` and
 * `androidx.mediarouter.app.MediaRouteChooserDialog` when linked at runtime.
 */
internal class ReflectionCastTransport : CastTransport {
  @Volatile override var remoteMediaClient: CastRemoteMediaClient? = null

  override fun openRoutePicker(
    context: Context,
    receiverAppId: String,
    request: RemotePlaybackRequest,
    onChange: (connected: Boolean, deviceName: String) -> Unit,
  ) {
    try {
      val castContextClass = Class.forName("com.google.android.gms.cast.framework.CastContext")
      val castContext =
        castContextClass.getMethod("getSharedInstance", Context::class.java).invoke(null, context)
      val sessionManager = castContextClass.getMethod("getSessionManager").invoke(castContext)
      val currentSession =
        sessionManager?.javaClass?.getMethod("getCurrentCastSession")?.invoke(sessionManager)
      if (currentSession != null) {
        val device = currentSession.javaClass.getMethod("getCastDevice").invoke(currentSession)
        val friendlyName =
          (device?.javaClass?.getMethod("getFriendlyName")?.invoke(device) as? String).orEmpty()
        onChange(true, friendlyName)
        return
      }
      val dialogClass = Class.forName("androidx.mediarouter.app.MediaRouteChooserDialog")
      val dialog = dialogClass.getConstructor(Context::class.java).newInstance(context)
      val selector = castContextClass.getMethod("getMergedSelector").invoke(castContext)
      if (selector != null) {
        val selectorClass = Class.forName("androidx.mediarouter.media.MediaRouteSelector")
        dialogClass.getMethod("setRouteSelector", selectorClass).invoke(dialog, selector)
      }
      dialogClass.getMethod("show").invoke(dialog)
    } catch (e: Exception) {
      Log.w(
        "#${request.nodeId}: Google Cast SDK is not on the runtime classpath (${e.javaClass.simpleName})"
      )
    }
  }
}
