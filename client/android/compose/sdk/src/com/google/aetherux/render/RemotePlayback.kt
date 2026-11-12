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

import android.content.Context

/** What a remote playback route needs to take over a node's media. */
data class RemotePlaybackRequest(
  val nodeId: String,
  val src: String,
  val info: MediaSessionInfo,
  val positionSeconds: Double,
  /** `media.cast_receiver_app_id`; empty is the Default Media Receiver. */
  val castReceiverAppId: String,
)

/**
 * Remote playback for the baseline `Video` / `Audio` (STATE_SEMANTICS.md §23 rule 6). Android's
 * built-in route is the system output switcher, which moves audio but runs no Cast session, so the
 * SDK has none of its own: the opt-in `aether_media_cast` module registers an adapter at startup.
 * Without one, `MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK` is a no-op and players do not advertise
 * [MediaCapability.REMOTE].
 */
interface RemotePlaybackAdapter {
  /** The routes this adapter provides (`"cast"`). */
  val routes: Set<String>

  /**
   * Opens the route picker for [request]. [onChange] reports connect (`true`, the device name) and
   * disconnect (`false`), on the main thread.
   */
  fun requestRoutePicker(
    context: Context,
    request: RemotePlaybackRequest,
    onChange: (connected: Boolean, deviceName: String) -> Unit,
  )
}

/** Where the Cast module registers its [RemotePlaybackAdapter]. */
object RemotePlayback {
  @Volatile var adapter: RemotePlaybackAdapter? = null

  /** The adapter, when the app's `media.remote_playback` lists one of its routes. */
  fun adapterFor(policy: MediaAppPolicy): RemotePlaybackAdapter? = adapter?.takeIf { a ->
    a.routes.any { it in policy.remotePlayback }
  }

  /**
   * `MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK` for a node whose clamped capabilities allow remote
   * playback; logs (in a debuggable build) and does nothing without an adapter.
   */
  fun request(
    context: Context,
    allowed: Boolean,
    request: RemotePlaybackRequest,
    onChange: (connected: Boolean, deviceName: String) -> Unit,
  ) {
    if (!allowed) {
      if (RuntimeEnv.debuggable) {
        Log.w("#${request.nodeId}: remote playback is not enabled for this node")
      }
      return
    }
    val a = adapterFor(MediaSessions.policy)
    if (a == null) {
      if (RuntimeEnv.debuggable) {
        Log.w(
          "#${request.nodeId}: no remote playback route is linked (add the aether_media_cast " +
            "module and \"cast\" to media.remote_playback)"
        )
      }
      return
    }
    a.requestRoutePicker(context, request, onChange)
  }
}
