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

package androidx.media3.common

import android.net.Uri

class MediaMetadata private constructor() {
  class Builder {
    fun setTitle(title: CharSequence?): Builder = this

    fun setDisplayTitle(displayTitle: CharSequence?): Builder = this

    fun setArtist(artist: CharSequence?): Builder = this

    fun setAlbumArtist(albumArtist: CharSequence?): Builder = this

    fun setAlbumTitle(albumTitle: CharSequence?): Builder = this

    fun setArtworkUri(artworkUri: Uri?): Builder = this

    fun build(): MediaMetadata = MediaMetadata()
  }
}

class MediaItem private constructor() {
  class Builder {
    fun setUri(uri: String?): Builder = this

    fun setUri(uri: Uri?): Builder = this

    fun setMediaMetadata(mediaMetadata: MediaMetadata): Builder = this

    fun build(): MediaItem = MediaItem()
  }

  companion object {
    fun fromUri(uri: String): MediaItem = MediaItem()

    fun fromUri(uri: Uri): MediaItem = MediaItem()
  }
}

class PlaybackParameters(val speed: Float, val pitch: Float = 1.0f)

interface Player {
  interface Listener {
    fun onIsPlayingChanged(isPlaying: Boolean) {}

    fun onPlaybackStateChanged(playbackState: Int) {}
  }

  var playWhenReady: Boolean
  var repeatMode: Int
  var volume: Float
  var playbackParameters: PlaybackParameters

  fun setMediaItem(mediaItem: MediaItem)

  fun addMediaItem(mediaItem: MediaItem)

  fun setMediaItems(mediaItems: List<MediaItem>)

  fun prepare()

  fun play()

  fun pause()

  fun stop()

  fun seekTo(positionMs: Long)

  fun seekBack()

  fun seekForward()

  fun setPlaybackSpeed(speed: Float)

  fun addListener(listener: Listener)

  fun removeListener(listener: Listener)

  fun release()

  companion object {
    const val STATE_IDLE: Int = 1
    const val STATE_BUFFERING: Int = 2
    const val STATE_READY: Int = 3
    const val STATE_ENDED: Int = 4

    const val REPEAT_MODE_OFF: Int = 0
    const val REPEAT_MODE_ONE: Int = 1
    const val REPEAT_MODE_ALL: Int = 2
  }
}
