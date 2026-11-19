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

// First-party native views (`native_views/*`): each renders a platform view (a Three.js scene, a
// Lottie animation, a map, a camera preview, a streaming media player) the host registers.
// Parameters mirror each view's manifest; an omitted parameter keeps the view's default.

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** A barcode the camera recognized: its decoded `data` and symbology `format` (`"qr"`, ...). */
data class BarcodeEvent(val data: String? = null, val format: String? = null)

/**
 * A live camera preview (`facing` is `"back"` or `"front"`); `onBarcodeScanned` runs for each
 * barcode it recognizes, and `content` draws over the preview.
 */
@Composable
fun CameraView(
  facing: String = "back",
  modifier: Modifier = Modifier,
  onBarcodeScanned: ((BarcodeEvent) -> Unit)? = null,
  content: @Composable () -> Unit = {},
) {}

/**
 * A native view the app registers under `type` (`src/native_views/<type>`), with `props` passed to
 * it; `fallback` renders where the platform has no implementation.
 */
@Composable
fun NativeView(
  type: String,
  modifier: Modifier = Modifier,
  props: Map<String, Any?> = emptyMap(),
  fallback: (@Composable () -> Unit)? = null,
) {}

/**
 * A Three.js / glTF scene with camera controls, AR / XR, and Gemini Live
 * (`native_views/three-live`).
 */
@Composable
@AetherNativeView("ThreeLive")
fun ThreeLive(
  src: String = "",
  sceneSrc: String = "",
  iosSrc: String = "",
  scriptSrc: String = "",
  code: String = "",
  sandbox: String = "",
  poster: String = "",
  scale: String = "",
  cameraControls: String = "",
  cameraOrbit: String = "",
  camera: String = "",
  cameraTarget: String = "",
  minCameraOrbit: String = "",
  maxCameraOrbit: String = "",
  fieldOfView: String = "",
  selectedMesh: String = "",
  ar: String = "",
  arModes: String = "",
  arScale: String = "",
  arPlacement: String = "",
  exposure: String = "",
  environmentIntensity: String = "",
  environmentImage: String = "",
  skyboxImage: String = "",
  shadowIntensity: String = "",
  shadowSoftness: String = "",
  toneMapping: String = "",
  bloom: String = "",
  bloomThreshold: String = "",
  bloomRadius: String = "",
  outline: String = "",
  outlineSelected: String = "",
  outlineColor: String = "",
  autoplay: String = "",
  animationName: String = "",
  variantName: String = "",
  autoRotate: String = "",
  plugins: String = "",
  xrMode: String = "",
  xrDepth: String = "",
  xrHands: String = "",
  xrSimulator: String = "",
  xrProfile: String = "",
  soundFeedback: String = "",
  xrBlocks: String = "",
  worldUnderstanding: String = "",
  spatialPaint: String = "",
  allowRemoteSplats: String = "",
  geminiLiveUrl: String = "",
  geminiLiveSetup: String = "",
  sharedRoom: String = "",
  peerName: String = "",
  peerColor: String = "",
  sharedRoomVoice: String = "",
  onCameraChange: (() -> Unit)? = null,
  onGesture: (() -> Unit)? = null,
  onHandlesChange: (() -> Unit)? = null,
  onHoldToAsk: (() -> Unit)? = null,
  onInteractivityEvent: (() -> Unit)? = null,
  onMeshClick: (() -> Unit)? = null,
  onObjectDetected: (() -> Unit)? = null,
  onPaintStroke: (() -> Unit)? = null,
  onPeerRtcSignal: (() -> Unit)? = null,
  onTranscript: (() -> Unit)? = null,
  onVariantApplied: (() -> Unit)? = null,
  modifier: Modifier = Modifier,
) {}

/** A native map centered on a coordinate, with an optional marker. */
@Composable
@AetherNativeView("NativeMapView")
fun NativeMapView(
  id: String? = null,
  latitude: Number? = 37.422,
  longitude: Number? = -122.0841,
  zoom: Number? = 14,
  markerTitle: String? = null,
  title: String? = null,
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
) {}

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

/** Payload delivered to [MermaidLive]'s `onNodeClick` callback. */
data class MermaidNodeClickEvent(
  val id: String = "",
  val kind: String = "",
  val label: String = "",
  val callback: String = "",
  val tooltip: String = "",
)

/** Payload delivered to [MermaidLive]'s `onRender` callback. */
data class MermaidRenderEvent(val width: Double = 0.0, val height: Double = 0.0)

/** Payload delivered to [MermaidLive]'s `onError` callback. */
data class MermaidErrorEvent(
  val code: String = "",
  val line: Int = 1,
  val message: String = "",
  val suggestedFix: String = "",
)

/** A Mermaid diagram (`native_views/mermaid-live`). */
@Composable
@AetherNativeView("MermaidLive")
fun MermaidLive(
  id: String? = null,
  code: String? = null,
  src: String? = null,
  theme: String? = null,
  editable: Boolean? = null,
  streaming: Boolean? = null,
  panZoom: Boolean? = null,
  showSource: Boolean? = null,
  rtl: Boolean? = null,
  onNodeClick: ((MermaidNodeClickEvent) -> Unit)? = null,
  onRender: ((MermaidRenderEvent) -> Unit)? = null,
  onError: ((MermaidErrorEvent) -> Unit)? = null,
  modifier: Modifier = Modifier,
  fallback: (@Composable () -> Unit)? = null,
) {}
