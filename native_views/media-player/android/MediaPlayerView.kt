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

package com.google.aetherux.views.mediaplayer

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionParameters
import androidx.media3.common.VideoSize
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import com.google.aetherux.render.MediaCapability
import com.google.aetherux.render.MediaControllerHandle
import com.google.aetherux.render.MediaRegistry
import com.google.aetherux.render.MediaSessionInfo
import com.google.aetherux.render.MediaSessionSnapshot
import com.google.aetherux.render.MediaSessions
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.NativeViews
import com.google.aetherux.render.RegistryMediaSessionPlayer
import com.google.aetherux.render.RemotePlayback
import com.google.aetherux.render.RemotePlaybackRequest
import com.google.aetherux.render.mediaSessionCaps
import com.google.aetherux.render.mediaSessionInfo
import kotlinx.coroutines.delay

private val MEDIA_PLAYER_POLICY =
  NativeViewPolicy(
    declaredCapabilities = setOf("network"),
    untrustedAllow = setOf("network"),
    untrustedBlocked = false,
    networkSchemes = setOf("https"),
    gatedProps =
      mapOf(
        "src" to setOf("network"),
        "drmLicenseUrl" to setOf("network"),
        "subtitles" to setOf("network"),
        "remotePlayback" to setOf("network"),
      ),
  )

/**
 * Registers `@aether/media-player` (`component: "MediaPlayer"`). Called by the generated registry.
 */
fun registerMediaPlayer() {
  NativeViews.register("MediaPlayer", policy = MEDIA_PLAYER_POLICY) { modifier ->
    ExoPlayerView(modifier)
  }
}

@Composable
private fun NativeViewScope.ExoPlayerView(modifier: Modifier) {
  val src = props.string("src")?.takeIf { isNetworkUrlAllowed(it) }
  if (src.isNullOrEmpty()) {
    Fallback(modifier)
    return
  }

  val context = LocalContext.current
  val manifestType = props.string("manifestType") ?: "auto"
  val autoPlay = props.boolean("autoPlay") ?: false
  val isMuted = props.boolean("muted") ?: false
  val isLoop = props.boolean("loop") ?: false
  val controls = props.boolean("controls") ?: true
  val playbackRate = (props.number("playbackRate")?.toFloat() ?: 1.0f).coerceIn(0.25f, 4.0f)
  val startPositionSec = props.number("startPosition") ?: 0.0
  val objectFit = props.string("objectFit") ?: "contain"
  val aspectRatioVal = props.number("aspectRatio")?.toFloat()
  val selectedSubtitleLang = props.string("selectedSubtitleLang")
  val selectedAudioLang = props.string("selectedAudioLang")
  val maxBitrateBps = props.int("maxBitrateBps")
  val drmLicenseUrl = props.string("drmLicenseUrl")
  val drmScheme = props.string("drmScheme") ?: "none"
  val subtitles = props.list("subtitles")

  var isFullscreen by remember(nodeId) { mutableStateOf(false) }
  var isPlaying by remember(nodeId) { mutableStateOf(autoPlay) }
  var currentMuted by remember(nodeId, isMuted) { mutableStateOf(isMuted) }
  var videoAspect by remember(nodeId) { mutableStateOf(aspectRatioVal ?: 0f) }
  val (sessionCaps, clampedCaps) = node.mediaSessionCaps(vp, isTrusted, video = true)
  val sessionInfo =
    node.mediaSessionInfo(vp) ?: MediaSessionInfo(title = props.string("title") ?: "")
  val sharedTag = if (node.isValid) node.sharedElementTag(vp) else ""
  val shownInPipWindow = MediaSessions.inPictureInPictureMode && MediaSessions.pipOwnerId == nodeId

  // Keyed on the node too: the DisposableEffect below releases the player when `nodeId` changes,
  // and a released ExoPlayer cannot be reused.
  val exoPlayer = remember(context, nodeId) { ExoPlayer.Builder(context).build() }

  fun buildMediaItem(url: String): MediaItem {
    val builder = MediaItem.Builder().setUri(Uri.parse(url))
    when (manifestType.lowercase()) {
      "dash" -> builder.setMimeType(MimeTypes.APPLICATION_MPD)
      "hls" -> builder.setMimeType(MimeTypes.APPLICATION_M3U8)
      else -> {
        val clean = url.substringBefore('?').substringBefore('#').lowercase()
        if (clean.endsWith(".mpd") || url.contains("format=dash", ignoreCase = true)) {
          builder.setMimeType(MimeTypes.APPLICATION_MPD)
        } else if (clean.endsWith(".m3u8") || url.contains("format=hls", ignoreCase = true)) {
          builder.setMimeType(MimeTypes.APPLICATION_M3U8)
        }
      }
    }
    if (
      !drmLicenseUrl.isNullOrEmpty() &&
        drmScheme.lowercase() == "widevine" &&
        isNetworkUrlAllowed(drmLicenseUrl)
    ) {
      builder.setDrmConfiguration(
        MediaItem.DrmConfiguration.Builder(C.WIDEVINE_UUID).setLicenseUri(drmLicenseUrl).build()
      )
    }
    if (!subtitles.isNullOrEmpty()) {
      val subConfigs = subtitles.mapNotNull { item ->
        // `NativeViewProps.list` yields parsed JSON: each track is a `Map`.
        val map = item as? Map<*, *> ?: return@mapNotNull null
        val trackSrc =
          (map["src"] as? String)?.takeIf { isNetworkUrlAllowed(it) } ?: return@mapNotNull null
        val mime =
          if (
            trackSrc.endsWith(".ttml", ignoreCase = true) ||
              trackSrc.endsWith(".xml", ignoreCase = true)
          ) {
            MimeTypes.APPLICATION_TTML
          } else {
            MimeTypes.TEXT_VTT
          }
        val subBuilder =
          MediaItem.SubtitleConfiguration.Builder(Uri.parse(trackSrc)).setMimeType(mime)
        (map["srclang"] as? String)?.let { subBuilder.setLanguage(it) }
        (map["label"] as? String)?.let { subBuilder.setLabel(it) }
        if (map["isDefault"] == true) {
          subBuilder.setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
        }
        subBuilder.build()
      }
      builder.setSubtitleConfigurations(subConfigs)
    }
    return builder.build()
  }

  LaunchedEffect(src, manifestType, drmLicenseUrl, drmScheme, props.string("subtitles")) {
    exoPlayer.setMediaItem(buildMediaItem(src))
    if (startPositionSec > 0.0) {
      exoPlayer.seekTo((startPositionSec * 1000.0).toLong())
    }
    exoPlayer.playWhenReady = autoPlay
    exoPlayer.prepare()
  }

  LaunchedEffect(isMuted, isLoop, playbackRate) {
    exoPlayer.volume = if (isMuted) 0f else 1f
    exoPlayer.repeatMode = if (isLoop) Player.REPEAT_MODE_ONE else Player.REPEAT_MODE_OFF
    exoPlayer.setPlaybackSpeed(playbackRate)
  }

  LaunchedEffect(selectedSubtitleLang, selectedAudioLang, maxBitrateBps) {
    val paramsBuilder: TrackSelectionParameters.Builder =
      exoPlayer.trackSelectionParameters.buildUpon()
    if (selectedSubtitleLang != null) {
      if (selectedSubtitleLang.isEmpty()) {
        paramsBuilder.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
      } else {
        paramsBuilder.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
        paramsBuilder.setPreferredTextLanguage(selectedSubtitleLang)
      }
    }
    if (!selectedAudioLang.isNullOrEmpty()) {
      paramsBuilder.setPreferredAudioLanguage(selectedAudioLang)
    }
    if (maxBitrateBps != null && maxBitrateBps > 0) {
      paramsBuilder.setMaxVideoBitrate(maxBitrateBps)
    }
    exoPlayer.trackSelectionParameters = paramsBuilder.build()
    if (selectedSubtitleLang != null || selectedAudioLang != null) {
      dispatch(
        "onTrackChange",
        "subtitleLang" to (selectedSubtitleLang ?: ""),
        "audioLang" to (selectedAudioLang ?: ""),
      )
    }
  }

  LaunchedEffect(nodeId, isPlaying) {
    if (isPlaying) MediaSessions.onPlay(nodeId, currentMuted) else MediaSessions.onPause(nodeId)
  }

  LaunchedEffect(nodeId, currentMuted) { MediaSessions.onMuted(nodeId, currentMuted) }

  LaunchedEffect(isPlaying) {
    while (isPlaying) {
      val curSec = exoPlayer.currentPosition.coerceAtLeast(0L) / 1000.0
      val durSec = exoPlayer.duration.takeIf { it > 0L }?.let { it / 1000.0 } ?: 0.0
      val bufSec = exoPlayer.bufferedPosition.coerceAtLeast(0L) / 1000.0
      val speed = exoPlayer.playbackParameters.speed.toDouble()
      MediaSessions.onProgress(nodeId)
      dispatch(
        "onTimeUpdate",
        "currentTime" to curSec,
        "duration" to durSec,
        "buffered" to bufSec,
        "playbackRate" to speed,
      )
      delay(250L)
    }
  }

  DisposableEffect(nodeId, exoPlayer) {
    val listener =
      object : Player.Listener {
        override fun onPlaybackStateChanged(playbackState: Int) {
          val curSec = exoPlayer.currentPosition.coerceAtLeast(0L) / 1000.0
          val durSec = exoPlayer.duration.takeIf { it > 0L }?.let { it / 1000.0 } ?: 0.0
          when (playbackState) {
            Player.STATE_BUFFERING -> dispatch("onWaiting", "currentTime" to curSec)
            Player.STATE_READY -> {
              val size = exoPlayer.videoSize
              dispatch(
                "onLoadedMetadata",
                "duration" to durSec,
                "width" to size.width.toDouble(),
                "height" to size.height.toDouble(),
              )
              if (exoPlayer.isPlaying) {
                dispatch("onPlaying", "currentTime" to curSec)
              }
            }
            Player.STATE_ENDED -> {
              isPlaying = false
              dispatch("onEnded", "currentTime" to curSec, "duration" to durSec)
            }
            else -> {}
          }
        }

        override fun onIsPlayingChanged(playing: Boolean) {
          isPlaying = playing
          val curSec = exoPlayer.currentPosition.coerceAtLeast(0L) / 1000.0
          if (playing) {
            dispatch("onPlay", "currentTime" to curSec)
            dispatch("onPlaying", "currentTime" to curSec)
          } else if (exoPlayer.playbackState != Player.STATE_ENDED) {
            dispatch("onPause", "currentTime" to curSec)
          }
        }

        override fun onVideoSizeChanged(videoSize: VideoSize) {
          if (videoSize.width > 0 && videoSize.height > 0) {
            videoAspect = videoSize.width.toFloat() / videoSize.height.toFloat()
          }
          val format = exoPlayer.videoFormat
          dispatch(
            "onQualityChange",
            "width" to videoSize.width.toDouble(),
            "height" to videoSize.height.toDouble(),
            "bitrate" to (format?.bitrate ?: 0).toDouble(),
          )
        }

        override fun onPlayerError(error: PlaybackException) {
          dispatch(
            "onError",
            "code" to error.errorCodeName,
            "message" to (error.message ?: "Playback error"),
          )
        }
      }
    exoPlayer.addListener(listener)

    MediaRegistry.register(
      nodeId,
      MediaControllerHandle(
        onPlay = { exoPlayer.play() },
        onPause = { exoPlayer.pause() },
        onStop = {
          exoPlayer.pause()
          exoPlayer.seekTo(0L)
        },
        onSeekTo = { seconds -> exoPlayer.seekTo((seconds.coerceAtLeast(0.0) * 1000.0).toLong()) },
        onSeekBy = { deltaSeconds ->
          val nextMs =
            (exoPlayer.currentPosition + (deltaSeconds * 1000.0).toLong()).coerceAtLeast(0L)
          val videoDurationMs = exoPlayer.duration
          exoPlayer.seekTo(
            if (videoDurationMs > 0L) nextMs.coerceAtMost(videoDurationMs) else nextMs
          )
        },
        onSetMuted = { muted ->
          currentMuted = muted
          exoPlayer.volume = if (muted) 0f else 1f
        },
        onToggleMute = {
          val next = exoPlayer.volume > 0f
          currentMuted = next
          exoPlayer.volume = if (next) 0f else 1f
        },
        onSetVolume = { vol ->
          val clamped = vol.coerceIn(0f, 1f)
          currentMuted = clamped == 0f
          exoPlayer.volume = clamped
        },
        onSetPlaybackRate = { rate ->
          val clamped = rate.coerceIn(0.25f, 4.0f)
          exoPlayer.setPlaybackSpeed(clamped)
          dispatch("onRateChange", "playbackRate" to clamped.toDouble())
        },
        onTogglePlay = { if (exoPlayer.isPlaying) exoPlayer.pause() else exoPlayer.play() },
        onEnterFullscreen = {
          if (!isFullscreen) {
            isFullscreen = true
            dispatch("onFullscreenChange", "fullscreen" to true)
          }
        },
        onExitFullscreen = {
          if (isFullscreen) {
            isFullscreen = false
            dispatch("onFullscreenChange", "fullscreen" to false)
          }
        },
        onToggleFullscreen = {
          val next = !isFullscreen
          isFullscreen = next
          dispatch("onFullscreenChange", "fullscreen" to next)
        },
        onEnterPip = { MediaSessions.requestEnterPip(nodeId) },
        onExitPip = { MediaSessions.requestExitPip(nodeId) },
        onRequestRemotePlayback = {
          RemotePlayback.request(
            context,
            clampedCaps.remotePlayback && hasCapability("network"),
            RemotePlaybackRequest(
              nodeId = nodeId,
              src = src,
              info = sessionInfo,
              positionSeconds = exoPlayer.currentPosition.coerceAtLeast(0L) / 1000.0,
              castReceiverAppId = MediaSessions.policy.castReceiverAppId,
            ),
          ) { connected, deviceName ->
            writeState("media.$nodeId.remote", connected.toString())
            dispatch("onRemotePlaybackChange", "remote" to connected, "deviceName" to deviceName)
          }
        },
        sessionSnapshot = {
          val curSec = exoPlayer.currentPosition.coerceAtLeast(0L) / 1000.0
          val durSec = exoPlayer.duration.takeIf { it > 0L }?.let { it / 1000.0 } ?: 0.0
          MediaSessionSnapshot(
            positionSeconds = curSec,
            durationSeconds = durSec,
            playing = exoPlayer.isPlaying,
            rate = exoPlayer.playbackParameters.speed,
          )
        },
        supports =
          buildSet {
            if (clampedCaps.pip != 0) add(MediaCapability.PIP)
            if (
              clampedCaps.remotePlayback && RemotePlayback.adapterFor(MediaSessions.policy) != null
            ) {
              add(MediaCapability.REMOTE)
            }
          },
      ),
      viewportState,
    )

    onDispose {
      MediaRegistry.unregister(nodeId, viewportState)
      MediaSessions.unmount(nodeId)
      exoPlayer.removeListener(listener)
      exoPlayer.release()
    }
  }

  val resizeMode =
    when (objectFit.lowercase()) {
      "cover" -> AspectRatioFrameLayout.RESIZE_MODE_ZOOM
      "fill" -> AspectRatioFrameLayout.RESIZE_MODE_FILL
      else -> AspectRatioFrameLayout.RESIZE_MODE_FIT
    }

  val effectiveModifier =
    if (aspectRatioVal != null && aspectRatioVal > 0f) {
      modifier.aspectRatio(aspectRatioVal)
    } else {
      modifier
    }

  @Composable
  fun RenderSurface(boxModifier: Modifier) {
    Box(modifier = boxModifier.background(Color.Black)) {
      AndroidView(
        factory = { ctx ->
          PlayerView(ctx).apply {
            player = exoPlayer
            useController = controls
            this.resizeMode = resizeMode
          }
        },
        update = { view ->
          view.player = exoPlayer
          view.useController = controls
          view.resizeMode = resizeMode
        },
        modifier = Modifier.fillMaxSize(),
      )
    }
  }

  LaunchedEffect(nodeId, sessionCaps, sessionInfo, sharedTag) {
    MediaSessions.mount(
      context,
      nodeId,
      sessionCaps,
      sessionInfo,
      sharedTag,
      RegistryMediaSessionPlayer(
        nodeId = nodeId,
        viewportState = viewportState,
        onTrigger = { trigger, fields -> dispatch(trigger, *fields) },
        writeState = { key, value -> writeState(key, value) },
        pipSurface = { RenderSurface(Modifier.fillMaxSize()) },
        aspect = { videoAspect },
        hasNextTrack = hasAction("onNextTrack"),
        hasPreviousTrack = hasAction("onPreviousTrack"),
      ),
    )
  }

  if (shownInPipWindow) {
    Box(modifier = effectiveModifier.background(Color.Black))
  } else if (isFullscreen) {
    Dialog(
      onDismissRequest = {
        isFullscreen = false
        dispatch("onFullscreenChange", "fullscreen" to false)
      },
      properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
      RenderSurface(Modifier.fillMaxSize())
    }
  } else {
    RenderSurface(effectiveModifier)
  }
}
