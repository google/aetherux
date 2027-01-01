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

import SwiftUI

/// A Three.js / glTF scene with camera controls, AR / XR, and Gemini Live
/// (`native_views/three-live`). Swift arguments go in declaration order.
public struct ThreeLive: View {
  public init(
    src: String = "",
    sceneSrc: String = "",
    iosSrc: String = "",
    poster: String = "",
    autoRotate: String = "",
    cameraControls: String = "",
    cameraOrbit: String = "",
    ar: String = "",
    arModes: String = "",
    environmentImage: String = "",
    exposure: String = "",
    exposureMin: String = "",
    exposureMax: String = "",
    exposureSpeed: String = "",
    autoplay: String = "",
    animationName: String = "",
    scriptSrc: String = "",
    code: String = "",
    sandbox: String = "",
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
    minCameraOrbit: String = "",
    maxCameraOrbit: String = "",
    shadowIntensity: String = "",
    shadowSoftness: String = "",
    screenSpaceContactShadows: String = "",
    screenSpaceContactShadowDistance: String = "",
    screenSpaceContactShadowIntensity: String = "",
    roboticsUi: String = "",
    roboticsReplayUi: String = "",
    roboticsFrames: String = "",
    roboticsRecording: String = ""
  ) {}

  public var body: some View { Color.clear }
}
