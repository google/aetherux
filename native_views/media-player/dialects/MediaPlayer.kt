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

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** One subtitle track of a [MediaPlayer]. */
data class MediaSubtitleTrack(
  val src: String,
  val srclang: String? = null,
  val label: String? = null,
  val kind: String? = null,
  val isDefault: Boolean? = null,
)

/** An adaptive-streaming (HLS / DASH) player with DRM and track selection. */
@Composable
@AetherNativeView("MediaPlayer")
fun MediaPlayer(
  id: String? = null,
  src: String? = null,
  manifestType: String? = null,
  poster: String? = null,
  autoPlay: Boolean? = null,
  muted: Boolean? = null,
  loop: Boolean? = null,
  controls: Boolean? = null,
  playsInline: Boolean? = null,
  playbackRate: Number? = null,
  startPosition: Number? = null,
  objectFit: String? = null,
  aspectRatio: Number? = null,
  subtitles: List<MediaSubtitleTrack>? = null,
  selectedSubtitleLang: String? = null,
  selectedAudioLang: String? = null,
  maxBitrateBps: Int? = null,
  pipEnabled: Boolean? = null,
  drmLicenseUrl: String? = null,
  drmScheme: String? = null,
  onLoadedMetadata: (() -> Unit)? = null,
  onTimeUpdate: (() -> Unit)? = null,
  onPlay: (() -> Unit)? = null,
  onPause: (() -> Unit)? = null,
  onEnded: (() -> Unit)? = null,
  onWaiting: (() -> Unit)? = null,
  onPlaying: (() -> Unit)? = null,
  onRateChange: (() -> Unit)? = null,
  onQualityChange: (() -> Unit)? = null,
  onTrackChange: (() -> Unit)? = null,
  onFullscreenChange: (() -> Unit)? = null,
  onError: (() -> Unit)? = null,
  modifier: Modifier = Modifier,
) {}
