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

package com.google.aetherux.render

import com.google.aetherux.cast.CastMediaSessionPlayer
import com.google.aetherux.cast.CastRemoteMediaClient
import com.google.aetherux.cast.CastTransport
import com.google.aetherux.cast.MediaCast
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import org.json.JSONObject
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/**
 * [MediaSessionArbiter] against `conformance/testdata/media_session_corpus.json`, the corpus the
 * core, web and iOS arbiters run too; [MediaAppPolicy.clamp]; and [MediaSessions] routing.
 */
@RunWith(RobolectricTestRunner::class)
class MediaSessionArbiterTest {
  @After
  fun tearDown() {
    MediaCast.uninstall()
    MediaSessions.resetForTest()
    MediaSessions.policy = MediaAppPolicy.CLOSED
  }

  @Test
  fun conformanceCorpus() {
    val corpus = JSONObject(findFile("conformance/testdata/media_session_corpus.json").readText())
    val cases = corpus.getJSONArray("cases")
    assertThat(cases.length()).isAtLeast(12)
    for (c in 0 until cases.length()) {
      val case = cases.getJSONObject(c)
      val name = case.getString("name")
      val arbiter = MediaSessionArbiter()
      val steps = case.getJSONArray("steps")
      for (s in 0 until steps.length()) {
        val step = steps.getJSONObject(s)
        val input = step.getJSONObject("in")
        val id = input.optString("id", "")
        val got =
          when (val event = input.getString("event")) {
            "mount" ->
              arbiter.mount(
                id,
                MediaSessionArbiter.Caps(
                  session = input.optBoolean("session", false),
                  backgroundAudio = input.optBoolean("background", false),
                  pip = MediaSessionArbiter.PipMode.parse(input.optString("pip", "")),
                  video = input.optBoolean("video", true),
                ),
              )
            "play" -> arbiter.play(id, input.optBoolean("muted", false))
            "pause" -> arbiter.pause(id)
            "mute" -> arbiter.setMuted(id, input.optBoolean("muted", false))
            "unmount" ->
              arbiter.unmount(id, if (input.has("moved_to")) input.getString("moved_to") else null)
            "remote" -> arbiter.remote()
            "background" -> arbiter.background()
            "foreground" -> arbiter.foreground()
            "pip" -> arbiter.pipChanged(id, input.optBoolean("active", false))
            else -> error("$name step $s: unknown event $event")
          }
        val want = step.getJSONObject("out")
        val ctx = "$name step $s: $input -> $got"
        fun opt(key: String): String? = if (want.isNull(key)) null else want.optString(key)
        assertWithMessage("$ctx owner").that(got.owner).isEqualTo(opt("owner"))
        val pause = want.optJSONArray("pause")
        val wantPause = (0 until (pause?.length() ?: 0)).map { pause!!.getString(it) }
        assertWithMessage("$ctx pause").that(got.pause).isEqualTo(wantPause)
        assertWithMessage("$ctx enter_pip").that(got.enterPip).isEqualTo(opt("enter_pip"))
        assertWithMessage("$ctx exit_pip").that(got.exitPip).isEqualTo(opt("exit_pip"))
        assertWithMessage("$ctx route").that(got.route).isEqualTo(opt("route"))
      }
    }
  }

  @Test
  fun clampFollowsThePolicyAndTheRouteTrust() {
    val open = MediaAppPolicy(true, true, listOf("web"), "")
    assertThat(open.clamp(true, true, 1, 2, true))
      .isEqualTo(MediaAppPolicy.Capabilities(true, true, 2, true))
    assertThat(MediaAppPolicy.CLOSED.clamp(true, true, 1, 2, true))
      .isEqualTo(MediaAppPolicy.Capabilities(true, false, 0, false))
    assertThat(open.clamp(false, true, 1, 2, true)).isEqualTo(MediaAppPolicy.Capabilities())
    // Background audio needs `media_session`; unknown enum numbers are off.
    assertThat(open.clamp(true, false, 1, 9, false).backgroundAudio).isFalse()
    assertThat(open.clamp(true, true, 1, 9, false).pip).isEqualTo(0)
  }

  @Test
  fun remoteCommandsReachOnlyTheOwnerAndAMoveKeepsTheSession() {
    val ctx = RuntimeEnvironment.getApplication()
    val watch = FakePlayer()
    val feed = FakePlayer()
    val mini = FakePlayer()
    val caps = MediaSessionArbiter.Caps(session = true)
    MediaSessions.mount(ctx, "watch", caps, MediaSessionInfo(title = "Clip"), "hero", watch)
    MediaSessions.mount(ctx, "feed", caps, MediaSessionInfo(), "", feed)

    // Nothing owns the session yet: remote commands are ignored.
    MediaSessions.routeRemote { it.pause() }
    assertThat(watch.pauses + feed.pauses).isEqualTo(0)

    MediaSessions.onPlay("watch", muted = false)
    assertThat(MediaSessions.owner).isEqualTo("watch")
    assertThat(watch.sessionStates).containsExactly(true)

    // Muted autoplay does not take it.
    MediaSessions.onPlay("feed", muted = true)
    assertThat(MediaSessions.owner).isEqualTo("watch")
    MediaSessions.routeRemote { it.pause() }
    assertThat(watch.pauses).isEqualTo(1)
    assertThat(feed.pauses).isEqualTo(0)

    // The miniplayer shares the shared-element tag and inherits the session on unmount.
    MediaSessions.mount(ctx, "mini", caps, MediaSessionInfo(), "hero", mini)
    MediaSessions.unmount("watch")
    assertThat(MediaSessions.owner).isEqualTo("mini")
    assertThat(mini.sessionStates).containsExactly(true)
    MediaSessions.unmount("mini")
    assertThat(MediaSessions.owner).isNull()
    assertThat(mini.sessionStates).containsExactly(true, false).inOrder()
  }

  @Test
  fun aNewOwnerPausesThePreviousOne() {
    val ctx = RuntimeEnvironment.getApplication()
    val a = FakePlayer()
    val b = FakePlayer()
    val caps = MediaSessionArbiter.Caps(session = true)
    MediaSessions.mount(ctx, "a", caps, MediaSessionInfo(), "", a)
    MediaSessions.mount(ctx, "b", caps, MediaSessionInfo(), "", b)
    MediaSessions.onPlay("a", muted = false)
    MediaSessions.onPlay("b", muted = false)
    assertThat(MediaSessions.owner).isEqualTo("b")
    assertThat(a.pauses).isEqualTo(1)
    assertThat(a.sessionStates).containsExactly(true, false).inOrder()
    // Picture-in-picture is refused for a node without a pip policy.
    assertThat(MediaSessions.requestEnterPip("b")).isFalse()
  }

  @Test
  fun playbackStateSkipActionsMatchOwnerNextAndPreviousTrackHandlers() {
    val ctx = RuntimeEnvironment.getApplication()
    val plain = FakePlayer(hasNextTrack = false, hasPreviousTrack = false)
    val playlist = FakePlayer(hasNextTrack = true, hasPreviousTrack = true)
    val caps = MediaSessionArbiter.Caps(session = true)
    MediaSessions.mount(ctx, "plain", caps, MediaSessionInfo(title = "Solo"), "", plain)
    MediaSessions.mount(ctx, "playlist", caps, MediaSessionInfo(title = "Mix"), "", playlist)

    MediaSessions.onPlay("plain", muted = false)
    val plainActions = MediaSessions.playbackActionsForTest()
    assertThat(plainActions and android.media.session.PlaybackState.ACTION_SKIP_TO_NEXT)
      .isEqualTo(0L)
    assertThat(plainActions and android.media.session.PlaybackState.ACTION_SKIP_TO_PREVIOUS)
      .isEqualTo(0L)

    MediaSessions.onPlay("playlist", muted = false)
    val playlistActions = MediaSessions.playbackActionsForTest()
    assertThat(playlistActions and android.media.session.PlaybackState.ACTION_SKIP_TO_NEXT)
      .isNotEqualTo(0L)
    assertThat(playlistActions and android.media.session.PlaybackState.ACTION_SKIP_TO_PREVIOUS)
      .isNotEqualTo(0L)
  }

  @Test
  fun castModuleRegistersAdapterResolvesReceiverIdAndBridgesRemoteMediaClient() {
    val ctx = RuntimeEnvironment.getApplication()
    val req =
      RemotePlaybackRequest(
        nodeId = "watch",
        src = "https://cdn.example.com/v.mp4",
        info = MediaSessionInfo(title = "Demo"),
        positionSeconds = 12.5,
        castReceiverAppId = "",
      )

    // Without the Cast module installed, adapterFor is null and request is a no-op.
    MediaSessions.policy = MediaAppPolicy(false, false, listOf("cast"), "ABCD1234")
    assertThat(RemotePlayback.adapterFor(MediaSessions.policy)).isNull()
    val events = mutableListOf<Pair<Boolean, String>>()
    RemotePlayback.request(ctx, allowed = true, request = req) { connected, device ->
      events.add(connected to device)
    }
    assertThat(events).isEmpty()

    // Install MediaCast with a fake CastTransport + CastRemoteMediaClient.
    var lastReceiverId = ""
    var lastRequest: RemotePlaybackRequest? = null
    val fakeClient =
      object : CastRemoteMediaClient {
        override val deviceName = "Bedroom TV"
        var plays = 0
        var pauses = 0
        var lastSeek = 0.0
        var rate = 1f

        override fun load(request: RemotePlaybackRequest) {
          lastRequest = request
        }

        override fun play() {
          plays++
        }

        override fun pause() {
          pauses++
        }

        override fun seekTo(seconds: Double) {
          lastSeek = seconds
        }

        override fun setPlaybackRate(rate: Float) {
          this.rate = rate
        }

        override fun snapshot() =
          MediaSessionSnapshot(positionSeconds = lastSeek, playing = plays > pauses, rate = rate)
      }
    val fakeTransport =
      object : CastTransport {
        override val remoteMediaClient: CastRemoteMediaClient = fakeClient

        override fun openRoutePicker(
          context: android.content.Context,
          receiverAppId: String,
          request: RemotePlaybackRequest,
          onChange: (connected: Boolean, deviceName: String) -> Unit,
        ) {
          lastReceiverId = receiverAppId
          fakeClient.load(request)
          onChange(true, fakeClient.deviceName)
        }
      }
    MediaCast.install(fakeTransport)
    assertThat(RemotePlayback.adapterFor(MediaSessions.policy)).isSameInstanceAs(MediaCast)
    assertThat(MediaCast.resolveReceiverAppId(ctx)).isEqualTo("ABCD1234")

    RemotePlayback.request(ctx, allowed = true, request = req) { connected, device ->
      events.add(connected to device)
    }
    assertThat(lastReceiverId).isEqualTo("ABCD1234")
    assertThat(lastRequest?.castReceiverAppId).isEqualTo("ABCD1234")
    assertThat(events).containsExactly(true to "Bedroom TV")

    // Default receiver fallback when policy has no custom ID.
    MediaSessions.policy = MediaAppPolicy(false, false, listOf("cast"), "")
    assertThat(MediaCast.resolveReceiverAppId(ctx))
      .isEqualTo(MediaCast.DEFAULT_CAST_RECEIVER_APP_ID)

    // CastMediaSessionPlayer bridges remote session commands onto CastRemoteMediaClient.
    val triggers = mutableListOf<String>()
    val castPlayer = CastMediaSessionPlayer(fakeClient) { triggers.add(it) }
    MediaSessions.mount(
      ctx,
      "castNode",
      MediaSessionArbiter.Caps(session = true),
      req.info,
      "",
      castPlayer,
    )
    MediaSessions.onPlay("castNode", muted = false)
    MediaSessions.routeRemote {
      it.play()
      it.seekTo(45.0)
      it.fireTrigger("onNextTrack")
      it.pause()
    }
    assertThat(fakeClient.plays).isEqualTo(1)
    assertThat(fakeClient.pauses).isEqualTo(1)
    assertThat(fakeClient.lastSeek).isEqualTo(45.0)
    assertThat(triggers).containsExactly("onNextTrack")
  }

  private class FakePlayer(
    override val hasNextTrack: Boolean = false,
    override val hasPreviousTrack: Boolean = false,
  ) : MediaSessionPlayer {
    var pauses = 0
    val sessionStates = mutableListOf<Boolean>()

    override fun play() {}

    override fun pause() {
      pauses++
    }

    override fun seekTo(seconds: Double) {}

    override fun snapshot() = MediaSessionSnapshot(playing = true)

    override fun fireTrigger(trigger: String) {}

    override fun onSessionChanged(owner: Boolean) {
      sessionStates.add(owner)
    }

    override fun onPipChanged(active: Boolean) {}
  }

  private fun findFile(relativeSuffix: String): java.io.File {
    for (prefix in listOf("", "../", "../../", "../../../")) {
      val f = java.io.File(prefix + relativeSuffix)
      if (f.exists()) return f
    }
    val srcDir = checkNotNull(System.getenv("TEST_SRCDIR"))
    return java.io.File(srcDir).walkTopDown().first {
      it.isFile && it.path.replace('\\', '/').endsWith(relativeSuffix)
    }
  }
}
