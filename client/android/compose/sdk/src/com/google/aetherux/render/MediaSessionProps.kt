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

import androidx.compose.runtime.Composable

// Media session fields of a VIDEO / AUDIO node (STATE_SEMANTICS.md §23), and the player the
// baseline components and native views hand to [MediaSessions].

/** `media_session`, with bound fields applied by the core; null when the node sets none. */
fun UpbNode.mediaSessionInfo(vp: Long): MediaSessionInfo? {
  if (!isValid || !hasMediaSession(vp)) return null
  val duration = mediaSessionDurationSeconds(vp).toDouble()
  return MediaSessionInfo(
    title = mediaSessionTitle(vp),
    artist = mediaSessionArtist(vp),
    album = mediaSessionAlbum(vp),
    artworkUrl = mediaSessionArtworkUrl(vp),
    durationSeconds = if (duration.isFinite() && duration > 0) duration else 0.0,
  )
}

/** `media_background` as its `MediaBackgroundPolicy` number. */
fun UpbNode.mediaBackgroundNumber(vp: Long): Int = if (isValid) mediaBackground(vp) else 0

/** `media_pip` as its `MediaPipPolicy` number. */
fun UpbNode.mediaPipNumber(vp: Long): Int {
  if (!isValid) return 0
  val n = mediaPip(vp)
  if (n != 0) return n
  val raw = customComponentProps(vp)
  return when (raw["pip"]?.trim()?.lowercase()) {
    "manual",
    "true" -> 1
    "auto" -> 2
    else -> if (raw["pipEnabled"]?.trim()?.lowercase() == "true") 1 else 0
  }
}

/** `media_remote_playback`. */
fun UpbNode.mediaRemotePlaybackVal(vp: Long): Boolean {
  if (!isValid) return false
  if (mediaRemotePlayback(vp)) return true
  return customComponentProps(vp)["remotePlayback"]?.trim()?.lowercase() == "true"
}

/**
 * The node's capabilities for the arbiter: its fields clamped to the app's [MediaAppPolicy] and the
 * route's [trusted]-ness (an untrusted route's media plays but never owns the session).
 */
fun UpbNode.mediaSessionCaps(
  vp: Long,
  trusted: Boolean,
  video: Boolean,
): Pair<MediaSessionArbiter.Caps, MediaAppPolicy.Capabilities> {
  val requestsAny =
    hasMediaSession(vp) ||
      mediaBackgroundNumber(vp) != 0 ||
      mediaPipNumber(vp) != 0 ||
      mediaRemotePlaybackVal(vp)
  if (!trusted && requestsAny && RuntimeEnv.debuggable) {
    Log.w("Media session fields are ignored on an untrusted route (STATE_SEMANTICS.md §23)")
  }
  val clamped =
    MediaSessions.policy.clamp(
      trusted = trusted,
      hasSession = isValid && hasMediaSession(vp),
      background = mediaBackgroundNumber(vp),
      pip = if (video) mediaPipNumber(vp) else 0,
      remotePlayback = mediaRemotePlaybackVal(vp),
    )
  return MediaSessionArbiter.Caps(
    session = clamped.session,
    backgroundAudio = clamped.backgroundAudio,
    pip = MediaSessionArbiter.PipMode.fromNumber(clamped.pip),
    video = video,
  ) to clamped
}

/**
 * A [MediaSessionPlayer] over a node's registered [MediaControllerHandle]: play, pause, seek and
 * the snapshot go to whatever controller the node registered (the baseline `Video` / `Audio`, or a
 * native view), so every media implementation joins the session the same way.
 */
class RegistryMediaSessionPlayer(
  private val nodeId: String,
  private val viewportState: UiViewportState?,
  private val onTrigger: (trigger: String, fields: Array<Pair<String, Any?>>) -> Unit,
  private val writeState: (key: String, value: String) -> Unit,
  override val pipSurface: (@Composable () -> Unit)? = null,
  private val aspect: () -> Float = { 0f },
  private val onPipChange: (Boolean) -> Unit = {},
  override val hasNextTrack: Boolean = false,
  override val hasPreviousTrack: Boolean = false,
) : MediaSessionPlayer {
  private fun handle(): MediaControllerHandle? = MediaRegistry.get(nodeId, viewportState)

  override fun play() {
    handle()?.onPlay?.invoke()
  }

  override fun pause() {
    handle()?.onPause?.invoke()
  }

  override fun seekTo(seconds: Double) {
    handle()?.onSeekTo?.invoke(seconds.coerceAtLeast(0.0))
    MediaSessions.onProgress(nodeId)
  }

  override fun snapshot(): MediaSessionSnapshot =
    handle()?.sessionSnapshot?.invoke() ?: MediaSessionSnapshot()

  override fun fireTrigger(trigger: String) = onTrigger(trigger, emptyArray())

  override fun onSessionChanged(owner: Boolean) = writeState("media.$nodeId.session", "$owner")

  override fun onPipChanged(active: Boolean) {
    onPipChange(active)
    writeState("media.$nodeId.pip", "$active")
    onTrigger("onPipChange", arrayOf("pip" to active))
  }

  override val aspectRatio: Float
    get() = aspect()
}
