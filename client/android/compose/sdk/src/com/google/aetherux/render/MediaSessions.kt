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

import android.app.Activity
import android.app.Application
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import java.lang.ref.WeakReference
import java.net.URL
import java.util.concurrent.Executors

/**
 * The app's media capabilities (`AppPolicy.media`), as the bundler stamped them into the bundle the
 * app ships ([fromBundle]); never read from a server response. Every node's `media_background`,
 * `media_pip` and `media_remote_playback` is clamped to it ([clamp], the same rule as
 * `aether_common::media::clamp_capabilities`).
 */
class MediaAppPolicy(
  val backgroundAudio: Boolean,
  val pip: Boolean,
  /** `"airplay"`, `"web"`, `"cast"`. */
  val remotePlayback: List<String>,
  val castReceiverAppId: String,
) {
  /** What a node may do after the clamp (STATE_SEMANTICS.md §23). */
  data class Capabilities(
    val session: Boolean = false,
    val backgroundAudio: Boolean = false,
    /** 0 never, 1 manual, 2 auto (`MediaPipPolicy`). */
    val pip: Int = 0,
    val remotePlayback: Boolean = false,
  )

  /**
   * Clamps a node's requested fields: an untrusted route gets nothing; every other node only what
   * this policy enables. [background] and [pip] are the `MediaBackgroundPolicy` / `MediaPipPolicy`
   * numbers.
   */
  fun clamp(
    trusted: Boolean,
    hasSession: Boolean,
    background: Int,
    pip: Int,
    remotePlayback: Boolean,
  ): Capabilities {
    if (!trusted) return Capabilities()
    return Capabilities(
      session = hasSession,
      backgroundAudio = hasSession && background == 1 && backgroundAudio,
      pip = if (this.pip && (pip == 1 || pip == 2)) pip else 0,
      remotePlayback = remotePlayback && this.remotePlayback.isNotEmpty(),
    )
  }

  companion object {
    /** Nothing enabled. */
    @JvmField val CLOSED = MediaAppPolicy(false, false, emptyList(), "")

    /** The policy stamped into [bundleBytes], a bundle the app ships; [CLOSED] without one. */
    @JvmStatic
    fun fromBundle(bundleBytes: ByteArray): MediaAppPolicy {
      val flat = LayoutCache.mediaPolicyOf(bundleBytes) ?: return CLOSED
      if (flat.size < 3) return CLOSED
      return MediaAppPolicy(
        backgroundAudio = flat[0] == "1",
        pip = flat[1] == "1",
        remotePlayback = flat.drop(3).filterNotNull(),
        castReceiverAppId = flat[2] ?: "",
      )
    }
  }
}

/** Now-playing metadata of a media node (`UINode.media_session`, with its bindings applied). */
data class MediaSessionInfo(
  val title: String = "",
  val artist: String = "",
  val album: String = "",
  val artworkUrl: String = "",
  /** 0 uses the player's own duration. */
  val durationSeconds: Double = 0.0,
)

/** A player's position and state, for the platform session. */
data class MediaSessionSnapshot(
  val positionSeconds: Double = 0.0,
  val durationSeconds: Double = 0.0,
  val playing: Boolean = false,
  val rate: Float = 1f,
)

/** What a player declares it supports (the controller contract's `supports`). */
enum class MediaCapability {
  PIP,
  REMOTE,
}

/**
 * What [MediaSessions] needs from a participating player: the baseline `Video` / `Audio`,
 * `@aether/media-player`, or a custom native video player. Every call arrives on the main thread.
 */
interface MediaSessionPlayer {
  fun play()

  fun pause()

  fun seekTo(seconds: Double)

  fun snapshot(): MediaSessionSnapshot

  /** Fires `onNextTrack` / `onPreviousTrack` on the node. */
  fun fireTrigger(trigger: String)

  /** Whether this node owns the session now (`media.<id>.session`). */
  fun onSessionChanged(owner: Boolean)

  /** Picture-in-picture began or ended (`media.<id>.pip`, `onPipChange`). */
  fun onPipChanged(active: Boolean)

  /** The full-window surface shown while this node is in picture-in-picture. */
  val pipSurface: (@Composable () -> Unit)?
    get() = null

  /** Video width / height for the picture-in-picture window; 0 is 16:9. */
  val aspectRatio: Float
    get() = 0f

  /** Whether the node declares an `onNextTrack` handler (`ACTION_SKIP_TO_NEXT`). */
  val hasNextTrack: Boolean
    get() = false

  /** Whether the node declares an `onPreviousTrack` handler (`ACTION_SKIP_TO_PREVIOUS`). */
  val hasPreviousTrack: Boolean
    get() = false
}

/**
 * The app's one media session (STATE_SEMANTICS.md §23): a [MediaSessionArbiter] fed by every
 * participating player, the platform `MediaSession` (lock screen, notification, remote and headset
 * controls), audio focus, the `mediaPlayback` foreground service for background audio, and
 * picture-in-picture.
 *
 * The host sets [policy] from the bundle it ships (`MediaAppPolicy.fromBundle`); players [mount]
 * with capabilities from [MediaAppPolicy.clamp].
 */
object MediaSessions {
  /** The app's media capabilities, from the bundle it ships. Closed until the host sets it. */
  @Volatile var policy: MediaAppPolicy = MediaAppPolicy.CLOSED

  private class Participant(
    val caps: MediaSessionArbiter.Caps,
    var info: MediaSessionInfo,
    val sharedTag: String,
    val player: MediaSessionPlayer,
  )

  private val main = Handler(Looper.getMainLooper())
  private var arbiter = MediaSessionArbiter()
  private val participants = LinkedHashMap<String, Participant>()
  private var lastOwner: String? = null
  private var appContext: Context? = null
  private var currentActivity: WeakReference<Activity>? = null
  private var startedActivities = 0
  private var platformSession: MediaSession? = null
  private var lastPlaybackState: PlaybackState? = null
  private var focusRequest: AudioFocusRequest? = null
  private var noisyReceiverRegistered = false
  private var serviceRunning = false
  private var artworkFor: String? = null
  private val artworkExecutor by lazy { Executors.newSingleThreadExecutor() }

  /** The full-window surface of the node in picture-in-picture, for [PipOverlay]. */
  val pipSurface: MutableState<(@Composable () -> Unit)?> = mutableStateOf(null)

  /** The current owner, for tests and diagnostics. */
  val owner: String?
    get() = arbiter.owner

  /** The active platform `PlaybackState` action mask, for tests. */
  fun playbackActionsForTest(): Long = lastPlaybackState?.actions ?: 0L

  /** Whether [nodeId] is in picture-in-picture. */
  fun isInPip(nodeId: String): Boolean = arbiter.inPip(nodeId)

  /**
   * Starts tracking the app's activities (foreground / background, picture-in-picture). Idempotent;
   * [mount] calls it.
   */
  fun install(context: Context) {
    (context as? Activity)?.let { watch(it) }
    if (appContext != null) return
    val app = context.applicationContext as? Application ?: return
    appContext = app
    app.registerActivityLifecycleCallbacks(
      object : Application.ActivityLifecycleCallbacks {
        override fun onActivityCreated(a: Activity, b: Bundle?) = watch(a)

        override fun onActivityStarted(a: Activity) {
          watch(a)
          startedActivities++
          if (startedActivities == 1) apply(arbiter.foreground())
        }

        override fun onActivityResumed(a: Activity) = watch(a)

        override fun onActivityPaused(a: Activity) {
          // API 31+ enters automatically (`setAutoEnterEnabled`); before that the activity has to
          // ask while it is still pausing.
          if (
            Build.VERSION.SDK_INT < 31 &&
              !a.isChangingConfigurations &&
              !a.isFinishing &&
              !a.isInPictureInPictureMode
          ) {
            autoPipCandidate()?.let { enterPip(it) }
          }
        }

        override fun onActivityStopped(a: Activity) {
          startedActivities = (startedActivities - 1).coerceAtLeast(0)
          if (startedActivities == 0 && !a.isInPictureInPictureMode) apply(arbiter.background())
        }

        override fun onActivitySaveInstanceState(a: Activity, b: Bundle) {}

        override fun onActivityDestroyed(a: Activity) {
          watched.remove(a)
          if (currentActivity?.get() === a) currentActivity = null
        }
      }
    )
    // An activity already started before the first player mounted.
    if (currentActivity?.get() != null) startedActivities = 1
  }

  private val watched = java.util.WeakHashMap<Activity, Boolean>()

  /** Tracks [a] as the current activity and listens to its picture-in-picture changes. */
  private fun watch(a: Activity) {
    currentActivity = WeakReference(a)
    if (watched.containsKey(a)) return
    watched[a] = true
    (a as? androidx.core.app.OnPictureInPictureModeChangedProvider)
      ?.addOnPictureInPictureModeChangedListener { info ->
        onActivityPipModeChanged(info.isInPictureInPictureMode)
      }
  }

  /** A player mounted, or its capabilities or metadata changed. */
  fun mount(
    context: Context,
    nodeId: String,
    caps: MediaSessionArbiter.Caps,
    info: MediaSessionInfo,
    sharedTag: String,
    player: MediaSessionPlayer,
  ) {
    if (nodeId.isEmpty()) return
    install(context)
    participants[nodeId] = Participant(caps, info, sharedTag, player)
    apply(arbiter.mount(nodeId, caps))
    if (arbiter.owner == nodeId) refreshPlatformSession()
  }

  /** The node's metadata changed (a bound `mediaSession` field). */
  fun updateInfo(nodeId: String, info: MediaSessionInfo) {
    val p = participants[nodeId] ?: return
    if (p.info == info) return
    p.info = info
    if (arbiter.owner == nodeId) refreshPlatformSession()
  }

  /** The node started playing. */
  fun onPlay(nodeId: String, muted: Boolean) {
    if (!participants.containsKey(nodeId)) return
    apply(arbiter.play(nodeId, muted))
    if (arbiter.owner == nodeId) {
      if (!muted) requestAudioFocus()
      updateService()
      refreshPlatformSession()
    }
  }

  /** The node paused or ended. */
  fun onPause(nodeId: String) {
    if (!participants.containsKey(nodeId)) return
    apply(arbiter.pause(nodeId))
    if (arbiter.owner == nodeId) {
      updateService()
      refreshPlatformSession()
    }
  }

  /** The node was muted or unmuted. */
  fun onMuted(nodeId: String, muted: Boolean) {
    if (!participants.containsKey(nodeId)) return
    apply(arbiter.setMuted(nodeId, muted))
    if (arbiter.owner == nodeId && !muted) requestAudioFocus()
  }

  /** Position or rate moved (seek, rate change): the lock screen's progress. */
  fun onProgress(nodeId: String) {
    if (arbiter.owner == nodeId) refreshPlaybackState()
  }

  /**
   * The node unmounted. A mounted node with the same `shared_element_tag` (the miniplayer a
   * transition moved the media to) inherits the session (STATE_SEMANTICS.md §23 rule 5).
   */
  fun unmount(nodeId: String) {
    val gone = participants[nodeId] ?: return
    val movedTo =
      if (gone.sharedTag.isEmpty()) null
      else
        participants.entries
          .firstOrNull { it.key != nodeId && it.value.sharedTag == gone.sharedTag }
          ?.key
    // Applied before the participant goes, so it still hears that it lost the session.
    apply(arbiter.unmount(nodeId, movedTo))
    participants.remove(nodeId)
  }

  /** `MEDIA_COMMAND_ENTER_PIP`. False when the node may not, or the platform refuses. */
  fun requestEnterPip(nodeId: String): Boolean {
    val p = participants[nodeId] ?: return false
    if (p.caps.pip == MediaSessionArbiter.PipMode.NEVER || !p.caps.video) return false
    return enterPip(nodeId)
  }

  /** `MEDIA_COMMAND_EXIT_PIP`. */
  fun requestExitPip(nodeId: String) {
    if (arbiter.inPip(nodeId)) expandFromPip()
  }

  /** Routes a remote, headset or lock-screen command to the owner (none: ignored). */
  fun routeRemote(action: (MediaSessionPlayer) -> Unit) {
    val to = arbiter.remote().route ?: return
    participants[to]?.player?.let(action)
  }

  // ---------------------------------------------------------------------------------------------

  private fun apply(step: MediaSessionArbiter.Step) {
    for (id in step.pause) participants[id]?.player?.pause()
    step.exitPip?.let { if (pipSurfaceOwner == it) expandFromPip() }
    step.enterPip?.let { enterPip(it) }
    if (step.owner != lastOwner) {
      val prev = lastOwner
      lastOwner = step.owner
      prev?.let { participants[it]?.player?.onSessionChanged(false) }
      step.owner?.let { participants[it]?.player?.onSessionChanged(true) }
      if (step.owner == null) endPlatformSession() else refreshPlatformSession()
      updateService()
    }
  }

  private var pipSurfaceOwner: String? = null

  private fun autoPipCandidate(): String? {
    val owner = arbiter.owner ?: return null
    val p = participants[owner] ?: return null
    if (p.caps.pip != MediaSessionArbiter.PipMode.AUTO || !p.caps.video) return null
    return if (p.player.snapshot().playing) owner else null
  }

  private fun pipParams(nodeId: String): android.app.PictureInPictureParams? {
    val p = participants[nodeId] ?: return null
    val ratio = p.player.aspectRatio.takeIf { it.isFinite() && it > 0f } ?: (16f / 9f)
    // The platform accepts 1:2.39 .. 2.39:1.
    val clamped = ratio.coerceIn(1f / 2.39f, 2.39f)
    val builder =
      android.app.PictureInPictureParams.Builder()
        .setAspectRatio(android.util.Rational((clamped * 1000).toInt(), 1000))
    if (Build.VERSION.SDK_INT >= 31) {
      builder.setAutoEnterEnabled(autoPipCandidate() == nodeId)
    }
    return builder.build()
  }

  private fun enterPip(nodeId: String): Boolean {
    val activity = currentActivity?.get() ?: return false
    val params = pipParams(nodeId) ?: return false
    if (!activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)) {
      return false
    }
    return try {
      pipSurfaceOwner = nodeId
      val entered = activity.enterPictureInPictureMode(params)
      if (!entered) pipSurfaceOwner = null
      entered
    } catch (e: IllegalStateException) {
      // The host activity does not declare `android:supportsPictureInPicture` (the bundler adds
      // it when `media.pip` is on).
      Log.w("Picture-in-picture refused: ${e.message}")
      pipSurfaceOwner = null
      false
    }
  }

  private fun onActivityPipModeChanged(inPip: Boolean) {
    if (inPip) {
      // Ours, or the system's auto-enter for the playing owner.
      val id = pipSurfaceOwner ?: arbiter.owner ?: return
      pipSurfaceOwner = id
      val player = participants[id]?.player
      apply(arbiter.pipChanged(id, true))
      player?.onPipChanged(true)
      pipSurface.value = player?.pipSurface
    } else {
      val id = pipSurfaceOwner ?: return
      pipSurfaceOwner = null
      pipSurface.value = null
      apply(arbiter.pipChanged(id, false))
      participants[id]?.player?.onPipChanged(false)
    }
  }

  /** The node whose surface the picture-in-picture window shows, if any. */
  fun pipOwner(): String? = pipSurfaceOwner?.takeIf { pipSurface.value != null }

  private fun expandFromPip() {
    val activity = currentActivity?.get() ?: return
    if (!activity.isInPictureInPictureMode) return
    try {
      activity.startActivity(
        Intent(activity, activity.javaClass).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
      )
    } catch (e: Exception) {
      Log.w("Could not leave picture-in-picture: ${e.message}")
    }
  }

  /** Keeps the system's auto-enter in step with the owner (API 31+). */
  private fun refreshPipParams() {
    if (Build.VERSION.SDK_INT < 31) return
    val activity = currentActivity?.get() ?: return
    val owner = arbiter.owner ?: return
    val p = participants[owner] ?: return
    if (p.caps.pip == MediaSessionArbiter.PipMode.NEVER || !p.caps.video) return
    try {
      pipParams(owner)?.let { activity.setPictureInPictureParams(it) }
    } catch (_: IllegalStateException) {}
  }

  // --- Platform MediaSession ---------------------------------------------------------------------

  private fun ensurePlatformSession(): MediaSession? {
    platformSession?.let {
      return it
    }
    val ctx = appContext ?: return null
    val session = MediaSession(ctx, "AetherMediaSession")
    session.setCallback(
      object : MediaSession.Callback() {
        override fun onPlay() = routeRemote { it.play() }

        override fun onPause() = routeRemote { it.pause() }

        override fun onStop() = routeRemote { it.pause() }

        override fun onSeekTo(pos: Long) = routeRemote { it.seekTo(pos / 1000.0) }

        override fun onSkipToNext() = routeRemote { it.fireTrigger("onNextTrack") }

        override fun onSkipToPrevious() = routeRemote { it.fireTrigger("onPreviousTrack") }
      },
      main,
    )
    platformSession = session
    return session
  }

  private fun refreshPlatformSession() {
    val owner = arbiter.owner ?: return
    val p = participants[owner] ?: return
    val session = ensurePlatformSession() ?: return
    val snap = p.player.snapshot()
    val duration = if (p.info.durationSeconds > 0) p.info.durationSeconds else snap.durationSeconds
    val meta =
      MediaMetadata.Builder()
        .putString(MediaMetadata.METADATA_KEY_TITLE, p.info.title)
        .putString(MediaMetadata.METADATA_KEY_ARTIST, p.info.artist)
        .putString(MediaMetadata.METADATA_KEY_ALBUM, p.info.album)
        .putLong(MediaMetadata.METADATA_KEY_DURATION, (duration * 1000).toLong().coerceAtLeast(0))
    artworkBitmap(owner, p.info.artworkUrl)?.let {
      meta.putBitmap(MediaMetadata.METADATA_KEY_ART, it)
    }
    session.setMetadata(meta.build())
    refreshPlaybackState()
    session.isActive = true
    MediaPlaybackService.refresh(session)
    refreshPipParams()
  }

  private fun refreshPlaybackState() {
    val owner = arbiter.owner ?: return
    val session = platformSession ?: return
    val player = participants[owner]?.player ?: return
    val snap = player.snapshot()
    var actions =
      PlaybackState.ACTION_PLAY or
        PlaybackState.ACTION_PAUSE or
        PlaybackState.ACTION_PLAY_PAUSE or
        PlaybackState.ACTION_SEEK_TO or
        PlaybackState.ACTION_STOP
    if (player.hasNextTrack) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
    if (player.hasPreviousTrack) actions = actions or PlaybackState.ACTION_SKIP_TO_PREVIOUS
    val state =
      PlaybackState.Builder()
        .setActions(actions)
        .setState(
          if (snap.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
          (snap.positionSeconds * 1000).toLong().coerceAtLeast(0),
          if (snap.playing) snap.rate else 0f,
        )
        .build()
    lastPlaybackState = state
    session.setPlaybackState(state)
  }

  private fun endPlatformSession() {
    platformSession?.let {
      it.isActive = false
      it.release()
    }
    platformSession = null
    lastPlaybackState = null
    artworkFor = null
    abandonAudioFocus()
    MediaPlaybackService.stop(appContext)
    serviceRunning = false
  }

  private val artworkCache = LinkedHashMap<String, Bitmap>()

  /** The cached artwork, or null after starting its download (which refreshes the session). */
  private fun artworkBitmap(owner: String, url: String): Bitmap? {
    if (!(url.startsWith("https://") || url.startsWith("http://"))) return null
    val key = ImageCache.cacheKey(url)
    bitmapCache[key]?.let {
      return it
    }
    artworkCache[key]?.let {
      return it
    }
    if (Build.FINGERPRINT == "robolectric" || artworkFor == key) return null
    artworkFor = key
    artworkExecutor.execute {
      val bmp =
        try {
          val conn =
            URL(url).openConnection().apply {
              connectTimeout = 10_000
              readTimeout = 10_000
            }
          val bytes = conn.getInputStream().use { it.readBytes() }
          val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
          BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
          var sample = 1
          while (bounds.outWidth / sample > 512 || bounds.outHeight / sample > 512) sample *= 2
          BitmapFactory.decodeByteArray(
            bytes,
            0,
            bytes.size,
            BitmapFactory.Options().apply { inSampleSize = sample },
          )
        } catch (_: Exception) {
          null
        }
      main.post {
        if (bmp != null) {
          artworkCache[key] = bmp
          while (artworkCache.size > 8) artworkCache.remove(artworkCache.keys.first())
          if (arbiter.owner == owner) refreshPlatformSession()
        }
      }
    }
    return null
  }

  // --- Audio focus and becoming noisy ------------------------------------------------------------

  private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    when (change) {
      AudioManager.AUDIOFOCUS_LOSS,
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> routeRemote { it.pause() }
    }
  }

  private val noisyReceiver =
    object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) routeRemote { it.pause() }
      }
    }

  private fun requestAudioFocus() {
    val ctx = appContext ?: return
    val am = ctx.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return
    if (focusRequest == null) {
      val request =
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
          .setAudioAttributes(
            AudioAttributes.Builder()
              .setUsage(AudioAttributes.USAGE_MEDIA)
              .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
              .build()
          )
          .setOnAudioFocusChangeListener(focusListener, main)
          .build()
      focusRequest = request
      am.requestAudioFocus(request)
    }
    if (!noisyReceiverRegistered) {
      ctx.registerReceiver(noisyReceiver, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
      noisyReceiverRegistered = true
    }
  }

  private fun abandonAudioFocus() {
    val ctx = appContext ?: return
    val am = ctx.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
    focusRequest?.let { am?.abandonAudioFocusRequest(it) }
    focusRequest = null
    if (noisyReceiverRegistered) {
      try {
        ctx.unregisterReceiver(noisyReceiver)
      } catch (_: IllegalArgumentException) {}
      noisyReceiverRegistered = false
    }
  }

  // --- Background audio service ------------------------------------------------------------------

  /**
   * Runs the `mediaPlayback` foreground service while an owner with background audio plays. It
   * starts while the app is in the foreground (Android 12+ forbids starting it from the background)
   * and only when the bundler enabled it (`media.background_audio`).
   */
  private fun updateService() {
    val ctx = appContext ?: return
    val owner = arbiter.owner
    val p = owner?.let { participants[it] }
    val wanted = p != null && p.caps.backgroundAudio && p.player.snapshot().playing
    if (wanted && !serviceRunning && startedActivities > 0) {
      if (MediaPlaybackService.isEnabled(ctx)) {
        serviceRunning = MediaPlaybackService.start(ctx, ensurePlatformSession())
      } else if (RuntimeEnv.debuggable) {
        Log.w(
          "media.background_audio is on but MediaPlaybackService is not enabled in the " +
            "manifest; rebuild with the bundler so it writes the manifest entries"
        )
      }
    } else if (!wanted && serviceRunning) {
      MediaPlaybackService.detach(ctx)
      serviceRunning = false
    }
  }

  /** Test seam: forgets every participant and the platform state. */
  fun resetForTest() {
    participants.clear()
    lastOwner = null
    pipSurfaceOwner = null
    pipSurface.value = null
    arbiter = MediaSessionArbiter()
    endPlatformSession()
  }
}

/**
 * Draws the picture-in-picture owner's surface over the whole window while the activity is in
 * picture-in-picture (STATE_SEMANTICS.md §23 rule 3). [AetherHost] places it last, so it covers the
 * screen when the canvas is the window's content.
 */
@Composable
fun PipOverlay() {
  val surface = MediaSessions.pipSurface.value ?: return
  Box(modifier = Modifier.fillMaxSize().background(Color.Black)) { surface() }
}
