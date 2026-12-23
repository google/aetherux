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
  selectedMeshes: String = "",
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
  timeOfDay: String = "",
  mood: String = "",
  sunAzimuth: String = "",
  daylightLamps: String = "",
  sky: String = "",
  skyClouds: String = "",
  iblNeutrality: String = "",
  solarLatitude: String = "",
  solarLongitude: String = "",
  solarDate: String = "",
  solarTz: String = "",
  northYaw: String = "",
  fog: String = "",
  navigation: String = "",
  walkFov: String = "",
  dragLook: String = "",
  hoverRing: String = "",
  collision: String = "",
  collisionMaxMeshTris: String = "",
  interactDistance: String = "",
  autoOpenDoors: String = "",
  bookmarksUi: String = "",
  bookmarkName: String = "",
  cameraResetKey: String = "",
  layersUi: String = "",
  hiddenLayers: String = "",
  soloLayer: String = "",
  quality: String = "",
  ambientOcclusion: String = "",
  ambientOcclusionIntensity: String = "",
  ambientOcclusionRadius: String = "",
  ambientOcclusionQuality: String = "",
  shadowMapSize: String = "",
  maxActiveLocalLights: String = "",
  maxLocalShadowLights: String = "",
  proceduralTextures: String = "",
  editPayload: String = "",
  editRevision: String = "",
  photoCaptureOptions: String = "",
  photoCaptureRevision: String = "",
  onBookmarkChange: (() -> Unit)? = null,
  onCameraChange: (() -> Unit)? = null,
  onEditResult: (() -> Unit)? = null,
  onError: (() -> Unit)? = null,
  onGesture: (() -> Unit)? = null,
  onHandlesChange: (() -> Unit)? = null,
  onHoldToAsk: (() -> Unit)? = null,
  onInteractivityEvent: (() -> Unit)? = null,
  onLayersChange: (() -> Unit)? = null,
  onMeshClick: (() -> Unit)? = null,
  onNavigationChange: (() -> Unit)? = null,
  onObjectDetected: (() -> Unit)? = null,
  onPaintStroke: (() -> Unit)? = null,
  onPeerRtcSignal: (() -> Unit)? = null,
  onPhotoCaptured: (() -> Unit)? = null,
  onSceneLoaded: (() -> Unit)? = null,
  onTranscript: (() -> Unit)? = null,
  onVariantApplied: (() -> Unit)? = null,
  modifier: Modifier = Modifier,
) {}
