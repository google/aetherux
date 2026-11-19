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

@file:Suppress("UNUSED_PARAMETER")

package androidx.media3.exoplayer

import android.content.Context
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player

interface ExoPlayer : Player {
  class Builder(private val context: Context) {
    fun build(): ExoPlayer = StubExoPlayer()
  }
}

private class StubExoPlayer : ExoPlayer {
  override var playWhenReady: Boolean = false
  override var repeatMode: Int = Player.REPEAT_MODE_OFF
  override var volume: Float = 1.0f
  override var playbackParameters: PlaybackParameters = PlaybackParameters(1.0f)

  override fun setMediaItem(mediaItem: MediaItem) {}

  override fun addMediaItem(mediaItem: MediaItem) {}

  override fun setMediaItems(mediaItems: List<MediaItem>) {}

  override fun prepare() {}

  override fun play() {}

  override fun pause() {}

  override fun stop() {}

  override fun seekTo(positionMs: Long) {}

  override fun seekBack() {}

  override fun seekForward() {}

  override fun setPlaybackSpeed(speed: Float) {}

  override fun addListener(listener: Player.Listener) {}

  override fun removeListener(listener: Player.Listener) {}

  override fun release() {}
}
