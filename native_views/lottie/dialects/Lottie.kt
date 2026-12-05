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

/** One Lottie dynamic property override (`keyPath` with `**` wildcards). */
data class LottieValueOverride(
  val keyPath: List<String>? = null,
  val property: String? = null,
  val value: Any? = null,
)

/** A Lottie animation (`native_views/lottie`). */
@Composable
@AetherNativeView("Lottie")
fun Lottie(
  id: String? = null,
  src: String? = null,
  url: String? = null,
  resource: String? = null,
  poster: String? = null,
  progress: Number? = null,
  playbackSpeed: Number? = null,
  progressStart: Number? = null,
  progressEnd: Number? = null,
  playbackState: String? = null,
  loop: Boolean? = null,
  contentMode: String? = null,
  flipForRtl: Boolean? = null,
  aspectRatio: Number? = null,
  valueOverrides: List<LottieValueOverride>? = null,
  cache: Boolean? = null,
  onAnimationComplete: (() -> Unit)? = null,
  onLoad: (() -> Unit)? = null,
  onLoadError: (() -> Unit)? = null,
  modifier: Modifier = Modifier,
  /** Renders on clients without the Lottie package (and while the server substitutes it). */
  fallback: (@Composable () -> Unit)? = null,
) {}
