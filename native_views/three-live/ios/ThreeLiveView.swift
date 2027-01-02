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

import AetherUXSdk
import Combine
import SwiftUI

#if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
  import RealityKit
  import ThreeLiveRuntime
  import UIKit
  #if canImport(aether_client_core_shared)
    import aether_client_core_shared
  #endif

  /// Complete cross-platform configuration model for ThreeLive Native Views on iOS.
  public struct ThreeLiveConfig {
    public var id: String
    public var src: String
    public var sceneSrc: String
    public var iosSrc: String
    public var scriptSrc: String
    public var code: String
    public var sandbox: String
    public var poster: String
    public var scale: String
    public var cameraControls: Bool
    public var cameraOrbit: String
    public var cameraTarget: String
    public var minCameraOrbit: String
    public var maxCameraOrbit: String
    public var fieldOfView: String
    public var minFieldOfView: String
    public var maxFieldOfView: String
    public var cameraLensShift: Double
    public var cameraAction: String
    public var selectedMeshes: String
    public var hiddenMeshes: String
    public var ar: Bool
    public var arModes: String
    public var arScale: String
    /// Changing this enters or leaves AR.
    public var arKey: String
    /// Whether to show the built-in View in AR button.
    public var arButton: Bool
    public var arPlacement: String
    public var exposure: Double
    public var exposureAuto: Bool
    public var exposureMin: Double?
    public var exposureMax: Double?
    public var exposureSpeed: Double?
    public var environmentImage: String
    public var skyboxImage: String
    public var shadowIntensity: Double
    public var shadowSoftness: Double
    public var screenSpaceContactShadows: String
    public var screenSpaceContactShadowDistance: Float?
    public var screenSpaceContactShadowIntensity: Float?
    public var toneMapping: String
    public var bloom: Bool
    public var bloomStrength: Double
    public var bloomExplicitlyDisabled: Bool
    public var bloomThreshold: Double
    public var bloomRadius: Double
    public var outline: Bool
    public var outlineSpec: String
    public var outlineSelected: Bool
    public var outlineColor: String
    public var autoplay: Bool
    public var animationName: String
    public var variantName: String
    public var autoRotate: Bool
    public var plugins: String
    public var spatialPaint: String
    public var allowRemoteSplats: Bool
    public var geminiLiveUrl: String
    public var geminiLiveSetup: String
    public var geminiStreamFrames: Bool
    public var geminiFrameIntervalMs: Double
    /// JSON `[{label, box}]` 2D detections located in 3D on every change (`onObjectDetected`).
    public var detections: String
    /// `none`, `gemini` (Gemini Live `report_objects` tool) or `on-device`.
    public var objectDetection: String
    /// `none`, `gestures`, `joints` or `pinch`.
    public var xrHands: String
    public var spatialMeasure: String
    public var measureUnit: String
    public var measureClearRevision: String
    public var magneticSnap: String
    public var snapGrid: Double
    public var snapAngle: Double
    public var gazeDwell: String
    public var dwellTime: Int
    public var explode: Double
    public var explodeMode: String
    public var explodeScale: Double
    public var sectionPlane: String
    public var persistentAnchors: String
    public var locomotion: String
    public var snapTurnDeg: Double
    public var comfortVignette: Bool
    public var sharedRoom: String
    public var peerName: String
    public var peerColor: String
    public var sharedRoomVoice: Bool
    // xr-live-sim (see the manifest for semantics).
    public var characterController: String
    public var characterSpeed: Double?
    public var characterJump: Double?
    /// `auto`, `always` or `none`.
    public var touchJoystick: String
    public var steeringAgents: Bool
    /// `off`, `projectile` (or empty), `hitscan` or `contact`.
    public var hitZones: String
    public var fireRate: Double
    public var projectileSpeed: Double
    public var projectileGravity: Double
    public var hitAmount: Double
    public var objectives: Bool
    public var scenarioTimer: Double
    public var targetScore: Double
    public var attempts: Int?
    /// `auto`, `minimal` or `none`.
    public var simHud: String
    public var synthAudio: Bool
    public var synthVolume: Double
    /// Changing this value restarts the scenario.
    public var scenarioResetKey: String
    // Solar & daylight.
    public var timeOfDay: String
    public var mood: String
    public var sunAzimuth: Double?
    public var daylightLamps: String
    public var sky: String
    public var skyClouds: Float?
    public var iblNeutrality: Float?
    public var solarLatitude: Double?
    public var solarLongitude: Double?
    public var solarDate: String
    public var solarTz: Double?
    public var northYaw: Double?
    public var fog: String
    // Walkthrough & bookmarks.
    public var navigation: String
    public var walkFov: String
    public var dragLook: String
    public var hoverRing: Bool
    public var collision: String
    public var collisionMaxMeshTris: Int?
    public var interactDistance: Double?
    public var autoOpenDoors: Bool
    public var bookmarksUi: Bool
    public var bookmarkName: String
    public var cameraResetKey: String
    // Layers.
    public var layersUi: String
    public var hiddenLayers: String
    public var soloLayer: String
    // Rendering quality.
    public var quality: String
    public var ambientOcclusion: String
    public var ambientOcclusionIntensity: Float?
    public var ambientOcclusionRadius: Float?
    public var ambientOcclusionQuality: String
    public var shadowMapSize: Int?
    public var maxActiveLocalLights: Int?
    public var maxLocalShadowLights: Int?
    public var proceduralTextures: String
    // Fast-patch scene edit hook.
    public var editPayload: String
    public var editRevision: String
    // Photo snapshot capture hook.
    public var photoCaptureOptions: String
    public var photoCaptureRevision: String
    // Optional articulated robotics plugin hooks.
    public var roboticsUi: Bool
    public var roboticsReplayUi: Bool
    public var roboticsFrames: Bool
    public var roboticsRecording: String
    public var cutaway: String
    /// The node's CSS `background-color`, which the non-AR viewport clears to; nil for black.
    public var backgroundColor: UIColor?

    public init(
      id: String = "",
      src: String = "",
      sceneSrc: String = "",
      iosSrc: String = "",
      scriptSrc: String = "",
      code: String = "",
      sandbox: String = "worker",
      poster: String = "",
      scale: String = "",
      cameraControls: Bool = true,
      cameraOrbit: String = "",
      cameraTarget: String = "",
      minCameraOrbit: String = "",
      maxCameraOrbit: String = "",
      fieldOfView: String = "",
      minFieldOfView: String = "",
      maxFieldOfView: String = "",
      cameraLensShift: Double = 0.0,
      cameraAction: String = "",
      selectedMeshes: String = "",
      hiddenMeshes: String = "",
      ar: Bool = false,
      arModes: String = "webxr scene-viewer quick-look",
      arScale: String = "auto",
      arKey: String = "",
      arButton: Bool = true,
      arPlacement: String = "floor",
      exposure: Double = 1.0,
      exposureAuto: Bool = false,
      exposureMin: Double? = nil,
      exposureMax: Double? = nil,
      exposureSpeed: Double? = nil,
      environmentImage: String = "",
      skyboxImage: String = "",
      shadowIntensity: Double = 0.0,
      shadowSoftness: Double = 0.5,
      screenSpaceContactShadows: String = "off",
      screenSpaceContactShadowDistance: Float? = nil,
      screenSpaceContactShadowIntensity: Float? = nil,
      toneMapping: String = "neutral",
      bloom: Bool = false,
      bloomStrength: Double = 0.0,
      bloomExplicitlyDisabled: Bool = false,
      bloomThreshold: Double = 0.85,
      bloomRadius: Double = 0.4,
      outline: Bool = false,
      outlineSpec: String = "",
      outlineSelected: Bool = false,
      outlineColor: String = "#38bdf8",
      autoplay: Bool = false,
      animationName: String = "",
      variantName: String = "",
      autoRotate: Bool = false,
      plugins: String = "",
      spatialPaint: String = "",
      allowRemoteSplats: Bool = false,
      geminiLiveUrl: String = "",
      geminiLiveSetup: String = "",
      geminiStreamFrames: Bool = true,
      geminiFrameIntervalMs: Double = 1000,
      detections: String = "",
      objectDetection: String = "none",
      xrHands: String = "none",
      spatialMeasure: String = "none",
      measureUnit: String = "auto",
      measureClearRevision: String = "",
      magneticSnap: String = "",
      snapGrid: Double = 0,
      snapAngle: Double = 0,
      gazeDwell: String = "off",
      dwellTime: Int = 1200,
      explode: Double = 0,
      explodeMode: String = "radial",
      explodeScale: Double = 1.5,
      sectionPlane: String = "",
      persistentAnchors: String = "",
      locomotion: String = "",
      snapTurnDeg: Double = 30,
      comfortVignette: Bool = true,
      sharedRoom: String = "",
      peerName: String = "",
      peerColor: String = "",
      sharedRoomVoice: Bool = false,
      characterController: String = "",
      characterSpeed: Double? = nil,
      characterJump: Double? = nil,
      touchJoystick: String = "auto",
      steeringAgents: Bool = true,
      hitZones: String = "off",
      fireRate: Double = 4,
      projectileSpeed: Double = 14,
      projectileGravity: Double = 0,
      hitAmount: Double = 25,
      objectives: Bool = false,
      scenarioTimer: Double = 0,
      targetScore: Double = 0,
      attempts: Int? = nil,
      simHud: String = "auto",
      synthAudio: Bool = false,
      synthVolume: Double = 0.7,
      scenarioResetKey: String = "",
      timeOfDay: String = "",
      mood: String = "",
      sunAzimuth: Double? = nil,
      daylightLamps: String = "",
      sky: String = "",
      skyClouds: Float? = nil,
      iblNeutrality: Float? = nil,
      solarLatitude: Double? = nil,
      solarLongitude: Double? = nil,
      solarDate: String = "",
      solarTz: Double? = nil,
      northYaw: Double? = nil,
      fog: String = "",
      navigation: String = "orbit",
      walkFov: String = "",
      dragLook: String = "",
      hoverRing: Bool = true,
      collision: String = "auto",
      collisionMaxMeshTris: Int? = nil,
      interactDistance: Double? = nil,
      autoOpenDoors: Bool = false,
      bookmarksUi: Bool = false,
      bookmarkName: String = "",
      cameraResetKey: String = "",
      layersUi: String = "",
      hiddenLayers: String = "",
      soloLayer: String = "",
      quality: String = "",
      ambientOcclusion: String = "",
      ambientOcclusionIntensity: Float? = nil,
      ambientOcclusionRadius: Float? = nil,
      ambientOcclusionQuality: String = "",
      shadowMapSize: Int? = nil,
      maxActiveLocalLights: Int? = nil,
      maxLocalShadowLights: Int? = nil,
      proceduralTextures: String = "",
      editPayload: String = "",
      editRevision: String = "",
      photoCaptureOptions: String = "",
      photoCaptureRevision: String = "",
      roboticsUi: Bool = false,
      roboticsReplayUi: Bool = false,
      roboticsFrames: Bool = false,
      roboticsRecording: String = "",
      cutaway: String = "",
      backgroundColor: UIColor? = nil
    ) {
      self.id = id
      self.src = src
      self.sceneSrc = sceneSrc
      self.iosSrc = iosSrc
      self.scriptSrc = scriptSrc
      self.code = code
      self.sandbox = sandbox
      self.poster = poster
      self.scale = scale
      self.cameraControls = cameraControls
      self.cameraOrbit = cameraOrbit
      self.cameraTarget = cameraTarget
      self.minCameraOrbit = minCameraOrbit
      self.maxCameraOrbit = maxCameraOrbit
      self.fieldOfView = fieldOfView
      self.minFieldOfView = minFieldOfView
      self.maxFieldOfView = maxFieldOfView
      self.cameraLensShift = cameraLensShift
      self.cameraAction = cameraAction
      self.selectedMeshes = selectedMeshes
      self.hiddenMeshes = hiddenMeshes
      self.ar = ar
      self.arModes = arModes
      self.arScale = arScale
      self.arKey = arKey
      self.arButton = arButton
      self.arPlacement = arPlacement
      self.exposure = exposure
      self.exposureAuto = exposureAuto
      self.exposureMin = exposureMin
      self.exposureMax = exposureMax
      self.exposureSpeed = exposureSpeed
      self.environmentImage = environmentImage
      self.skyboxImage = skyboxImage
      self.shadowIntensity = shadowIntensity
      self.shadowSoftness = shadowSoftness
      self.screenSpaceContactShadows = screenSpaceContactShadows
      self.screenSpaceContactShadowDistance = screenSpaceContactShadowDistance
      self.screenSpaceContactShadowIntensity = screenSpaceContactShadowIntensity
      self.toneMapping = toneMapping
      self.bloom = bloom
      self.bloomStrength = bloomStrength
      self.bloomExplicitlyDisabled = bloomExplicitlyDisabled
      self.bloomThreshold = bloomThreshold
      self.bloomRadius = bloomRadius
      self.outline = outline
      self.outlineSpec = outlineSpec
      self.outlineSelected = outlineSelected
      self.outlineColor = outlineColor
      self.autoplay = autoplay
      self.animationName = animationName
      self.variantName = variantName
      self.autoRotate = autoRotate
      self.plugins = plugins
      self.spatialPaint = spatialPaint
      self.allowRemoteSplats = allowRemoteSplats
      self.geminiLiveUrl = geminiLiveUrl
      self.geminiLiveSetup = geminiLiveSetup
      self.geminiStreamFrames = geminiStreamFrames
      self.geminiFrameIntervalMs = geminiFrameIntervalMs
      self.detections = detections
      self.objectDetection = objectDetection
      self.xrHands = xrHands
      self.spatialMeasure = spatialMeasure
      self.measureUnit = measureUnit
      self.measureClearRevision = measureClearRevision
      self.magneticSnap = magneticSnap
      self.snapGrid = snapGrid
      self.snapAngle = snapAngle
      self.gazeDwell = gazeDwell
      self.dwellTime = dwellTime
      self.explode = explode
      self.explodeMode = explodeMode
      self.explodeScale = explodeScale
      self.sectionPlane = sectionPlane
      self.persistentAnchors = persistentAnchors
      self.locomotion = locomotion
      self.snapTurnDeg = snapTurnDeg
      self.comfortVignette = comfortVignette
      self.sharedRoom = sharedRoom
      self.peerName = peerName
      self.peerColor = peerColor
      self.sharedRoomVoice = sharedRoomVoice
      self.characterController = characterController
      self.characterSpeed = characterSpeed
      self.characterJump = characterJump
      self.touchJoystick = touchJoystick
      self.steeringAgents = steeringAgents
      self.hitZones = hitZones
      self.fireRate = fireRate
      self.projectileSpeed = projectileSpeed
      self.projectileGravity = projectileGravity
      self.hitAmount = hitAmount
      self.objectives = objectives
      self.scenarioTimer = scenarioTimer
      self.targetScore = targetScore
      self.attempts = attempts
      self.simHud = simHud
      self.synthAudio = synthAudio
      self.synthVolume = synthVolume
      self.scenarioResetKey = scenarioResetKey
      self.timeOfDay = timeOfDay
      self.mood = mood
      self.sunAzimuth = sunAzimuth
      self.daylightLamps = daylightLamps
      self.sky = sky
      self.skyClouds = skyClouds
      self.iblNeutrality = iblNeutrality
      self.solarLatitude = solarLatitude
      self.solarLongitude = solarLongitude
      self.solarDate = solarDate
      self.solarTz = solarTz
      self.northYaw = northYaw
      self.fog = fog
      self.navigation = navigation
      self.walkFov = walkFov
      self.dragLook = dragLook
      self.hoverRing = hoverRing
      self.collision = collision
      self.collisionMaxMeshTris = collisionMaxMeshTris
      self.interactDistance = interactDistance
      self.autoOpenDoors = autoOpenDoors
      self.bookmarksUi = bookmarksUi
      self.bookmarkName = bookmarkName
      self.cameraResetKey = cameraResetKey
      self.layersUi = layersUi
      self.hiddenLayers = hiddenLayers
      self.soloLayer = soloLayer
      self.quality = quality
      self.ambientOcclusion = ambientOcclusion
      self.ambientOcclusionIntensity = ambientOcclusionIntensity
      self.ambientOcclusionRadius = ambientOcclusionRadius
      self.ambientOcclusionQuality = ambientOcclusionQuality
      self.shadowMapSize = shadowMapSize
      self.maxActiveLocalLights = maxActiveLocalLights
      self.maxLocalShadowLights = maxLocalShadowLights
      self.proceduralTextures = proceduralTextures
      self.editPayload = editPayload
      self.editRevision = editRevision
      self.photoCaptureOptions = photoCaptureOptions
      self.photoCaptureRevision = photoCaptureRevision
      self.roboticsUi = roboticsUi
      self.roboticsReplayUi = roboticsReplayUi
      self.roboticsFrames = roboticsFrames
      self.roboticsRecording = roboticsRecording
      self.cutaway = cutaway
      self.backgroundColor = backgroundColor
    }

    /// Copies the `xr-live-sim` options onto `world`.
    public func apply(to world: XRSimWorld) {
      world.characterMode = characterController.isEmpty ? nil : characterController
      world.characterSpeed = characterSpeed
      world.characterJump = characterJump
      world.steeringEnabled = steeringAgents
      world.hitMode = hitZones
      world.fireRate = fireRate
      world.projectileSpeed = projectileSpeed
      world.projectileGravity = projectileGravity
      world.hitAmount = hitAmount
      world.objectivesEnabled = objectives
      world.scenarioTimerSec = scenarioTimer
      world.targetScore = targetScore
      world.attempts = attempts
      world.audioEnabled = synthAudio
    }

    /// Whether Gemini Live should expose the `report_objects` tool.
    public var geminiDetectObjects: Bool { objectDetection == "gemini" }

    /// Whether hand tracking / gesture classification is enabled.
    public var handsEnabled: Bool { !xrHands.isEmpty && xrHands != "none" }

    /// Returns true if Option A (External Apple AR Quick Look modal via QLPreviewController) is prioritized over Option B (Inline RealityKit ARView).
    public var prefersQuickLookModal: Bool {
      let firstMode =
        arModes
        .split(whereSeparator: { $0.isWhitespace })
        .first?
        .lowercased() ?? "webxr"
      return firstMode == "quick-look"
    }

    /// Camera options in the `<three-live>` attribute grammar.
    public var cameraOptions: XRCameraOptions {
      XRCameraOptions(
        cameraOrbit: cameraOrbit.isEmpty ? nil : cameraOrbit,
        cameraTarget: cameraTarget.isEmpty ? nil : cameraTarget,
        minCameraOrbit: minCameraOrbit.isEmpty ? nil : minCameraOrbit,
        maxCameraOrbit: maxCameraOrbit.isEmpty ? nil : maxCameraOrbit,
        fieldOfView: fieldOfView.isEmpty ? nil : fieldOfView,
        cameraControls: cameraControls,
        autoRotate: autoRotate,
        minFieldOfView: minFieldOfView.isEmpty ? nil : minFieldOfView,
        maxFieldOfView: maxFieldOfView.isEmpty ? nil : maxFieldOfView)
    }

    /// Paint color from `spatialPaint` (`#rrggbb`, any other non-empty value → pink), or `nil`.
    public var paintColor: SIMD4<Float>? {
      let v = spatialPaint.trimmingCharacters(in: .whitespaces)
      if v.isEmpty || v == "false" { return nil }
      let hex = v.hasPrefix("#") ? String(v.dropFirst()) : v
      if hex.count == 6, let n = UInt32(hex, radix: 16) {
        return SIMD4<Float>(
          Float((n >> 16) & 0xFF) / 255, Float((n >> 8) & 0xFF) / 255, Float(n & 0xFF) / 255, 1)
      }
      return SIMD4<Float>(1, 0.2, 0.4, 1)
    }

    /// Applies spatial plugin options to an active `XRSpatialRealityKitFeatures` instance.
    @MainActor
    public func apply(
      to features: XRSpatialRealityKitFeatures,
      capabilities: ThreeLiveCapabilities = .all
    ) {
      features.capabilities = capabilities
      features.paintColor = paintColor
      let sm = spatialMeasure.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      features.measureBoundsEnabled = (sm == "bounds" || sm == "true" || sm == "both")
      // Two-tap surface picking is driven by Coordinator.handleTap so 1-finger pan keeps orbiting
      // even when linked against a v2.0.1 runtime where pointerDown captures tape drags.
      features.tapeMeasureEnabled = false
      features.measureUnit = measureUnit.isEmpty ? "auto" : measureUnit
      switch gazeDwell.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
      case "true", "on": features.gazeDwellMode = "on"
      case "auto": features.gazeDwellMode = "auto"
      default: features.gazeDwellMode = "off"
      }
      features.defaultDwellMs = max(250, min(10_000, dwellTime))
      features.explodeMode = explodeMode.isEmpty ? "radial" : explodeMode
      features.explodeScale = Float(max(0, min(10, explodeScale)))
      features.sectionPlaneSpec = sectionPlane.isEmpty ? "none" : sectionPlane
      features.setExplode(Float(explode))
      features.persistentAnchorsNamespace =
        (capabilities.storage && !persistentAnchors.isEmpty) ? persistentAnchors : nil
      let loc = locomotion.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      features.locomotionEnabled = (!loc.isEmpty && loc != "none" && loc != "false")
      features.snapTurnDeg = Float(max(15, min(90, snapTurnDeg)))
      features.comfortVignetteEnabled = comfortVignette
      if !peerName.isEmpty { features.peerName = peerName }
      if !peerColor.isEmpty { features.peerColor = peerColor }
    }
  }

  /// Flat scene metadata emitted once a GLB finishes loading (parity with Web and Android).
  public struct ThreeLiveSceneMetadata: Sendable, Equatable {
    public var hasWalkable: Bool
    public var hasBookmarks: Bool
    public var bookmarkNamesJson: String
    public var hasSolar: Bool
    public var solarMetaJson: String
    public var layerNamesJson: String
    public var meshCount: Int
    public var triCount: Int
    public var cameraTarget: String
    public var threeLiveJson: String
    public var detectedPluginsJson: String
    public var hasRobotics: Bool

    public init(
      hasWalkable: Bool = false,
      hasBookmarks: Bool = false,
      bookmarkNamesJson: String = "[]",
      hasSolar: Bool = false,
      solarMetaJson: String = "{}",
      layerNamesJson: String = "[]",
      meshCount: Int = 0,
      triCount: Int = 0,
      cameraTarget: String = "",
      threeLiveJson: String = "{}",
      detectedPluginsJson: String = "[]",
      hasRobotics: Bool = false
    ) {
      self.hasWalkable = hasWalkable
      self.hasBookmarks = hasBookmarks
      self.bookmarkNamesJson = bookmarkNamesJson
      self.hasSolar = hasSolar
      self.solarMetaJson = solarMetaJson
      self.layerNamesJson = layerNamesJson
      self.meshCount = meshCount
      self.triCount = triCount
      self.cameraTarget = cameraTarget
      self.threeLiveJson = threeLiveJson
      self.detectedPluginsJson = detectedPluginsJson
      self.hasRobotics = hasRobotics
    }
  }

  /// Flat receipt emitted after executing a reactive `editPayload` / `editRevision` command.
  public struct ThreeLiveEditResult: Sendable, Equatable {
    public var revision: Int
    public var op: String
    public var status: String
    public var applied: Bool
    public var undoDepth: Int
    public var reclaimedBytes: Int
    public var error: String
    public var warningsJson: String

    public init(
      revision: Int,
      op: String,
      status: String,
      applied: Bool,
      undoDepth: Int,
      reclaimedBytes: Int,
      error: String,
      warningsJson: String
    ) {
      self.revision = revision
      self.op = op
      self.status = status
      self.applied = applied
      self.undoDepth = undoDepth
      self.reclaimedBytes = reclaimedBytes
      self.error = error
      self.warningsJson = warningsJson
    }
  }

  /// Flat receipt emitted after capturing a viewport photo snapshot.
  public struct ThreeLivePhotoCaptureResult: Sendable, Equatable {
    public var revision: Int
    public var filePath: String
    public var blobId: String
    public var width: Int
    public var height: Int
    public var fovDeg: Double
    public var visibleNamesJson: String
    public var walkPoseJson: String
    public var error: String

    public init(
      revision: Int,
      filePath: String,
      width: Int,
      height: Int,
      fovDeg: Double,
      visibleNamesJson: String,
      error: String,
      walkPoseJson: String = "",
      blobId: String = ""
    ) {
      self.revision = revision
      self.filePath = filePath
      self.blobId = blobId
      self.width = width
      self.height = height
      self.fovDeg = fovDeg
      self.visibleNamesJson = visibleNamesJson
      self.walkPoseJson = walkPoseJson
      self.error = error
    }
  }

  /// Events the representable reports back to the Aether node (web-compatible payloads).
  public struct ThreeLiveEventSink {
    /// Called with the glTF node index, mesh name, world-space hit point `(x, y, z)`, and normal `(nx, ny, nz)` of a tap.
    public var meshClick: (Int, String, Float, Float, Float, Float, Float, Float) -> Void
    /// Called once a GLB finishes loading with flat scene capability/stats metadata.
    public var sceneLoaded: (ThreeLiveSceneMetadata) -> Void
    /// `{message, stage}` when script compilation or scene loading fails.
    public var sceneError: (String, String) -> Void
    /// `{mode, flying}` when walkthrough/fly/orbit navigation changes.
    public var navigationChange: (String, Bool) -> Void
    /// `{index, name, lensShift}` when navigating to a named camera bookmark.
    public var bookmarkChange: (Int, String, Double) -> Void
    /// `{layersJson, solo}` when layer visibility changes.
    public var layersChange: (String, String) -> Void
    /// `searching`, `ready`, `placed`, or `off` as AR progresses.
    public var arStatus: (String) -> Void
    /// Result of a reactive `editPayload` / `editRevision` scene edit.
    public var editResult: (ThreeLiveEditResult) -> Void
    /// Result of a reactive `photoCaptureRevision` viewport snapshot.
    public var photoCaptured: (ThreeLivePhotoCaptureResult) -> Void
    /// Called for every `KHR_interactivity` `event/send` (id, JSON payload).
    public var interactivityEvent: (String, String) -> Void
    /// Called once the orbit camera settles (150 ms), like the web view.
    public var cameraChange: (XRCameraChange, String) -> Void
    /// Called once walkthrough/fly pitch settles (150 ms) with `pitchDeg`.
    public var walkPitchChange: (Double) -> Void
    /// `{mesh, scale, yawDeg}` after a handle drag.
    public var handlesChange: (String, Float, Float) -> Void
    /// `{index, points, lengthMeters}` after a paint stroke.
    public var paintStroke: (Int, Int, Float) -> Void
    /// `{mesh, transcript, prompt}` after a hold-to-ask query.
    public var holdToAsk: (String, String, String) -> Void
    /// Gemini Live transcript updates.
    public var transcript: (TranscriptEvent) -> Void
    /// `{label, x, y, z}` for each located `detections` entry (world meters).
    public var objectDetected: (String, Float, Float, Float) -> Void
    /// `{hand, gesture, confidence}` when a hand's gesture changes (`xrHands != "none"`).
    public var gesture: (String, String, Double) -> Void
    /// `{point}` when the first tape-measure endpoint is anchored.
    public var measureStart: (SIMD3<Float>) -> Void
    /// `{start, end, distanceMeters, formatted}` after a tape segment ends.
    public var measureComplete: (SIMD3<Float>, SIMD3<Float>, Float, String) -> Void
    /// `{node, socket, mode, position}` when a node snaps.
    public var snap: (String, String, String, SIMD3<Float>) -> Void
    /// `{node, socket}` when a snapped node breaks away.
    public var unsnap: (String, String) -> Void
    /// `{node, action, point}` when gaze dwell completes.
    public var gazeDwell: (String, String, SIMD3<Float>) -> Void
    /// `{factor, source}` when explosion factor changes.
    public var explodeChange: (Float, String) -> Void
    /// `{count, source}` when persisted anchors restore.
    public var anchorsRestored: (Int, String) -> Void
    /// `{to, yawDeg}` when a spatial teleport commits.
    public var teleport: (SIMD3<Float>, Float) -> Void
    /// `{peerId, name, color}` when a remote peer joins `shared-room`.
    public var peerJoin: (String, String, String) -> Void
    /// `{peerId, name, color}` when a remote peer leaves `shared-room`.
    public var peerLeave: (String, String, String) -> Void
    /// `{peerId, nodeId}` when a remote state delta is applied.
    public var peerSync: (String, String) -> Void
    /// `{variantName}` when a `KHR_materials_variants` variant is applied.
    public var variantApplied: (String) -> Void
    /// `{peerId, targetPeerId, signalType, sdp, candidate, sdpMid, sdpMLineIndex}` for WebRTC signaling.
    public var peerRtcSignal: (String, String, String, String, String, String, Int) -> Void
    /// `xr-live-sim` events: the Aether trigger (`onHit`, `onScenarioEnd`, ...) and its fields.
    public var simEvent: (String, [(String, InteractionEvent.Value)]) -> Void
    /// Robotics controller state snapshot updates.
    public var roboticsState: ([String: Any]) -> Void
    /// Throttled (~15 Hz) robotics replay playhead and live FK updates.
    public var roboticsReplayTick: ([String: Any]) -> Void
    /// Throttled (~10 Hz while playing, immediate on transport actions) glTF animation ticks.
    public var animationTick: ([String: Any]) -> Void

    public init(
      meshClick: @escaping (Int, String, Float, Float, Float, Float, Float, Float) -> Void = {
        _, _, _, _, _, _, _, _ in
      },
      sceneLoaded: @escaping (ThreeLiveSceneMetadata) -> Void = { _ in },
      sceneError: @escaping (String, String) -> Void = { _, _ in },
      navigationChange: @escaping (String, Bool) -> Void = { _, _ in },
      bookmarkChange: @escaping (Int, String, Double) -> Void = { _, _, _ in },
      layersChange: @escaping (String, String) -> Void = { _, _ in },
      arStatus: @escaping (String) -> Void = { _ in },
      editResult: @escaping (ThreeLiveEditResult) -> Void = { _ in },
      photoCaptured: @escaping (ThreeLivePhotoCaptureResult) -> Void = { _ in },
      interactivityEvent: @escaping (String, String) -> Void = { _, _ in },
      cameraChange: @escaping (XRCameraChange, String) -> Void = { _, _ in },
      walkPitchChange: @escaping (Double) -> Void = { _ in },
      handlesChange: @escaping (String, Float, Float) -> Void = { _, _, _ in },
      paintStroke: @escaping (Int, Int, Float) -> Void = { _, _, _ in },
      holdToAsk: @escaping (String, String, String) -> Void = { _, _, _ in },
      transcript: @escaping (TranscriptEvent) -> Void = { _ in },
      objectDetected: @escaping (String, Float, Float, Float) -> Void = { _, _, _, _ in },
      gesture: @escaping (String, String, Double) -> Void = { _, _, _ in },
      measureStart: @escaping (SIMD3<Float>) -> Void = { _ in },
      measureComplete: @escaping (SIMD3<Float>, SIMD3<Float>, Float, String) -> Void = {
        _, _, _, _ in
      },
      snap: @escaping (String, String, String, SIMD3<Float>) -> Void = { _, _, _, _ in },
      unsnap: @escaping (String, String) -> Void = { _, _ in },
      gazeDwell: @escaping (String, String, SIMD3<Float>) -> Void = { _, _, _ in },
      explodeChange: @escaping (Float, String) -> Void = { _, _ in },
      anchorsRestored: @escaping (Int, String) -> Void = { _, _ in },
      teleport: @escaping (SIMD3<Float>, Float) -> Void = { _, _ in },
      peerJoin: @escaping (String, String, String) -> Void = { _, _, _ in },
      peerLeave: @escaping (String, String, String) -> Void = { _, _, _ in },
      peerSync: @escaping (String, String) -> Void = { _, _ in },
      variantApplied: @escaping (String) -> Void = { _ in },
      peerRtcSignal: @escaping (String, String, String, String, String, String, Int) -> Void = {
        _, _, _, _, _, _, _ in
      },
      simEvent: @escaping (String, [(String, InteractionEvent.Value)]) -> Void = { _, _ in },
      roboticsState: @escaping ([String: Any]) -> Void = { _ in },
      roboticsReplayTick: @escaping ([String: Any]) -> Void = { _ in },
      animationTick: @escaping ([String: Any]) -> Void = { _ in }
    ) {
      self.meshClick = meshClick
      self.sceneLoaded = sceneLoaded
      self.sceneError = sceneError
      self.navigationChange = navigationChange
      self.bookmarkChange = bookmarkChange
      self.layersChange = layersChange
      self.arStatus = arStatus
      self.editResult = editResult
      self.photoCaptured = photoCaptured
      self.interactivityEvent = interactivityEvent
      self.cameraChange = cameraChange
      self.walkPitchChange = walkPitchChange
      self.handlesChange = handlesChange
      self.paintStroke = paintStroke
      self.holdToAsk = holdToAsk
      self.transcript = transcript
      self.objectDetected = objectDetected
      self.gesture = gesture
      self.measureStart = measureStart
      self.measureComplete = measureComplete
      self.snap = snap
      self.unsnap = unsnap
      self.gazeDwell = gazeDwell
      self.explodeChange = explodeChange
      self.anchorsRestored = anchorsRestored
      self.teleport = teleport
      self.peerJoin = peerJoin
      self.peerLeave = peerLeave
      self.peerSync = peerSync
      self.variantApplied = variantApplied
      self.peerRtcSignal = peerRtcSignal
      self.simEvent = simEvent
      self.roboticsState = roboticsState
      self.roboticsReplayTick = roboticsReplayTick
      self.animationTick = animationTick
    }
  }

  /// `xr-live-sim` overlay state shared by the SwiftUI controls and the coordinator (main thread).
  @MainActor
  public final class ThreeLiveSimController: ObservableObject {
    /// Whether the scene has a controlled character (shows the joystick and jump button).
    @Published public private(set) var hasCharacter = false
    /// Whether the fire button applies (`hitZones` is `projectile` or `hitscan`).
    @Published public private(set) var canFire = false
    /// Score HUD text, or empty when hidden.
    @Published public private(set) var hud = ""
    /// Joystick input in -1...1 (`moveZ` is forward).
    public var moveX = 0.0
    public var moveZ = 0.0
    private var jumpQueued = false
    private var fireQueued = false

    /// Nonisolated so views can create it in `@StateObject` default values.
    nonisolated public init() {}

    public func jump() { jumpQueued = true }
    public func fire() { fireQueued = true }

    func takeJump() -> Bool {
      defer { jumpQueued = false }
      return jumpQueued
    }

    func takeFire() -> Bool {
      defer { fireQueued = false }
      return fireQueued
    }

    func publish(hasCharacter: Bool, canFire: Bool, hud: String) {
      if self.hasCharacter != hasCharacter { self.hasCharacter = hasCharacter }
      if self.canFire != canFire { self.canFire = canFire }
      if self.hud != hud { self.hud = hud }
    }

    /// HUD text matching the web `sim-hud` (`Score 30 · 0:42 · Attempts 2`).
    static func hudText(_ sc: Objectives.Scenario, minimal: Bool) -> String {
      let score =
        sc.score == sc.score.rounded() && abs(sc.score) < 1e15
        ? String(Int64(sc.score)) : String(sc.score)
      var parts = [minimal ? score : "Score \(score)"]
      if let t = sc.timeRemainingSec {
        let secs = max(0, Int(t.rounded(.up)))
        parts.append(String(format: "%d:%02d", secs / 60, secs % 60))
      }
      if !minimal, let a = sc.attemptsLeft { parts.append("Attempts \(a)") }
      switch sc.status {
      case "pass": parts.append("Pass")
      case "fail": parts.append("Fail")
      case "timeout": parts.append("Time")
      default: break
      }
      return parts.joined(separator: " · ")
    }
  }

  /// Buffers `XRSimWorld` callbacks; the coordinator drains them right after each call into the
  /// world (same thread and call stack), so no actor hop is needed.
  final class ThreeLiveSimBridge: XRSimWorldDelegate {
    enum Output {
      case event(String, [String: Any])
      case clip(String)
      case pose(String, Int, SIMD3<Double>, simd_quatd, Bool)
      case removed(String)
      case audio(String, Double, Double, Double)
    }

    var pending: [Output] = []

    func drain() -> [Output] {
      defer { pending.removeAll() }
      return pending
    }

    func simEvent(_ type: String, detail: [String: Any]) {
      pending.append(.event(type, detail))
    }

    func simCharacterClip(_ name: String) {
      pending.append(.clip(name))
    }

    func simInstancePose(
      _ instanceId: String, templateNodeIndex: Int, position: SIMD3<Double>, rotation: simd_quatd,
      visible: Bool
    ) {
      pending.append(.pose(instanceId, templateNodeIndex, position, rotation, visible))
    }

    func simInstanceRemoved(_ instanceId: String) {
      pending.append(.removed(instanceId))
    }

    func simAudioCue(_ cue: String, pan: Double, gain: Double, pitch: Double) {
      pending.append(.audio(cue, pan, gain, pitch))
    }

    /// Maps a sim event to its Aether trigger and fields (same keys as the web and Android views).
    static func aetherEvent(_ type: String, _ d: [String: Any]) -> (
      String, [(String, InteractionEvent.Value)]
    )? {
      func s(_ k: String) -> InteractionEvent.Value {
        guard let v = d[k], !(v is NSNull) else { return .string("") }
        return .string(String(String(describing: v).prefix(4096)))
      }
      func num(_ k: String) -> Double? {
        if let v = d[k] as? Double { return v.isFinite ? v : nil }
        if let v = d[k] as? Int { return Double(v) }
        if let v = d[k] as? Float { return v.isFinite ? Double(v) : nil }
        return nil
      }
      func n(_ k: String) -> InteractionEvent.Value { .number(num(k) ?? 0) }
      func p(_ k: String, _ i: Int) -> InteractionEvent.Value {
        if let a = d[k] as? [Double], i < a.count, a[i].isFinite { return .number(a[i]) }
        if let a = d[k] as? SIMD3<Double>, a[i].isFinite { return .number(a[i]) }
        return .number(0)
      }
      switch type {
      case "characterjump":
        return (
          "onCharacterJump",
          [
            ("node", s("nodeId")), ("x", p("position", 0)), ("y", p("position", 1)),
            ("z", p("position", 2)),
          ]
        )
      case "characterland":
        return ("onCharacterLand", [("node", s("nodeId")), ("fallSpeed", n("fallSpeed"))])
      case "agentstatechange":
        return (
          "onAgentStateChange",
          [("node", s("nodeId")), ("state", s("state")), ("target", s("targetId"))]
        )
      case "agentreach":
        return ("onAgentReach", [("agent", s("agentId")), ("target", s("targetId"))])
      case "xrhit":
        return (
          "onHit",
          [
            ("target", s("targetId")), ("source", s("sourceId")), ("amount", n("amount")),
            ("remaining", n("remaining")),
          ]
        )
      case "xrdepleted":
        return (
          "onDepleted",
          [("target", s("targetId")), ("group", s("group")), ("scoreValue", n("scoreValue"))]
        )
      case "xrzoneenter", "xrzoneexit":
        return (
          type == "xrzoneenter" ? "onZoneEnter" : "onZoneExit",
          [("zone", s("zoneId")), ("node", s("nodeId")), ("group", s("group"))]
        )
      case "xrspawn":
        return (
          "onSpawn",
          [
            ("spawner", s("spawnerId")), ("instance", s("instanceId")),
            ("index", .number((num("index") ?? 0).rounded(.towardZero))),
          ]
        )
      case "xrobjective":
        return (
          "onObjective",
          [
            ("node", s("nodeId")), ("tag", s("tag")), ("type", s("type")), ("amount", n("amount")),
            ("totalScore", n("totalScore")),
            ("remainingRequired", .number((num("remainingRequired") ?? 0).rounded(.towardZero))),
            ("outOfOrder", .bool(d["outOfOrder"] as? Bool ?? false)),
          ]
        )
      case "xrscorechange":
        return (
          "onScoreChange",
          [
            ("score", n("score")), ("delta", n("delta")),
            ("attemptsLeft", .number(num("attemptsLeft") ?? -1)),
            ("timeRemaining", .number(num("timeRemaining") ?? -1)),
          ]
        )
      case "xrscenarioend":
        return (
          "onScenarioEnd",
          [
            ("outcome", s("outcome")), ("finalScore", n("finalScore")),
            ("elapsedSec", n("elapsedSec")),
          ]
        )
      default:
        return nil
      }
    }
  }

  public struct ThreeLiveRepresentable: UIViewRepresentable {
    public var config: ThreeLiveConfig
    public var capabilities: ThreeLiveCapabilities
    public var isInlineARActive: Bool
    public var events: ThreeLiveEventSink
    /// Overlay state for `xr-live-sim` scenes (joystick input and HUD), or nil.
    public var sim: ThreeLiveSimController?
    internal var stateStore: StateStore?
    internal var isTrusted: Bool
    internal var isMcpGuest: Bool
    internal var onActivateAR: (@MainActor () -> Bool)?

    public init(
      config: ThreeLiveConfig,
      capabilities: ThreeLiveCapabilities = .all,
      isInlineARActive: Bool = false,
      events: ThreeLiveEventSink = ThreeLiveEventSink(),
      sim: ThreeLiveSimController? = nil
    ) {
      self.config = config
      self.capabilities = capabilities
      self.isInlineARActive = isInlineARActive
      self.events = events
      self.sim = sim
      self.stateStore = nil
      self.isTrusted = false
      self.isMcpGuest = false
      self.onActivateAR = nil
    }

    internal init(
      config: ThreeLiveConfig,
      capabilities: ThreeLiveCapabilities,
      isInlineARActive: Bool,
      events: ThreeLiveEventSink,
      sim: ThreeLiveSimController?,
      stateStore: StateStore?,
      isTrusted: Bool,
      isMcpGuest: Bool,
      onActivateAR: (@MainActor () -> Bool)?
    ) {
      self.config = config
      self.capabilities = capabilities
      self.isInlineARActive = isInlineARActive
      self.events = events
      self.sim = sim
      self.stateStore = stateStore
      self.isTrusted = isTrusted
      self.isMcpGuest = isMcpGuest
      self.onActivateAR = onActivateAR
    }

    /// Owns the loaded scene, its behavior runtime, camera, gestures and Gemini session.
    @MainActor
    public final class Coordinator: NSObject, UIGestureRecognizerDelegate, ThreeLiveViewHandle {
      weak var registeredStore: StateStore?
      var registeredViewId: String?
      var isTrustedRoute: Bool = false
      var isMcpGuestRoute: Bool = false
      var onActivateAR: (@MainActor () -> Bool)?
      var lastGlbData: Data?
      var lastSceneThreeLive: [String: Any]?
      var events: ThreeLiveEventSink
      var config = ThreeLiveConfig()
      var capabilities: ThreeLiveCapabilities = .none
      var isAR = false
      private var arPlacement: XRArPlacementController?
      var loadedKey: String?
      var live: XRLiveRealityKitSession?
      var features: XRSpatialRealityKitFeatures?
      weak var arView: ARView?
      var loadTask: Task<Void, Never>?

      var orbit = XROrbitCameraState()
      let camera = PerspectiveCamera()
      let cameraAnchor = AnchorEntity(world: .zero)
      let pivot = Entity()
      private var updateSubscription: Combine.Cancellable?
      private var lastPan = CGPoint.zero
      private var capturingPointer = false
      private var pointerDown = false
      private var pendingCamera: DispatchWorkItem?
      private var pendingWalkPitch: DispatchWorkItem?
      private var lastWalkPitchDeg: Double = .nan
      private var lastAutoStudioExposure: Double = .nan
      private var lastAutoSkyProbeTime: TimeInterval = 0
      private var cachedAutoSkyVisibility: Double = 1.0
      private var gemini: XRGeminiLiveController?
      private var geminiKey = ""
      private var holdToAsk: HoldToAskController?
      private var frames: ARViewFrameSource?
      private var detectionFrames: ARViewFrameSource?
      private var photoFrameSource: ARViewFrameSource?
      private var detectionLoop: XRObjectDetectionLoop?
      private final class SpatialDiscoverObserver: NSObject, @unchecked Sendable {
        private nonisolated(unsafe) weak var coordinator: Coordinator?
        init(_ coordinator: Coordinator) { self.coordinator = coordinator }

        @objc nonisolated func handleDiscover(_ note: Notification) {
          if Thread.isMainThread {
            let targetRegistry = note.object as AnyObject?
            MainActor.assumeIsolated {
              self.coordinator?.reannounceSpatialPanelHost(for: targetRegistry)
            }
          } else {
            DispatchQueue.main.async {
              MainActor.assumeIsolated {
                self.coordinator?.reannounceSpatialPanelHost(for: nil)
              }
            }
          }
        }

        deinit {
          NotificationCenter.default.removeObserver(self)
        }
      }

      private var lifecycleObservers: [NSObjectProtocol] = []
      private let spatialHostToken = UUID()
      private var spatialDiscoverObserver: SpatialDiscoverObserver?
      private var detectionsJSON = ""
      private var pendingDetections: DispatchWorkItem?
      var appliedVariantName = ""
      /// `xr-live-sim` world for scenes with sim traits.
      var sim: XRSimWorld?
      var simController: ThreeLiveSimController?
      private let simBridge = ThreeLiveSimBridge()
      private var simPlayer: SynthAudio.Player?
      /// Draws instances, the follow camera, and hit-zones visuals for `sim`.
      private var simView: XRSimRealityKitBridge?
      private var roboticsBridge: ThreeLiveRoboticsBridge?
      private var animationBridge: ThreeLiveAnimationBridge?
      var layers: LayersController?
      var walkthrough: WalkthroughController?
      var editor: SceneEditor?
      var editTask: Task<Void, Never>?
      private var postProcessor: AnyObject?
      var appliedHiddenLayers = ""
      var appliedSoloLayer = ""
      var appliedBookmarkName = ""
      var appliedCameraResetKey = ""
      var appliedEditRevision = ""
      var appliedPhotoCaptureRevision = ""
      var appliedMeasureClearRevision = ""
      var appliedCameraActionRev = ""
      var appliedHiddenMeshesRaw = ""
      var appliedHiddenMeshIndices: Set<Int> = []
      private var lensShiftActive = false
      private var lastLensShiftKey = ""
      private var bookmarkLensShift: Double? = nil
      var appliedSelectionOutlineKey = ""
      var selectionSavedMaterials: [ObjectIdentifier: (Entity, [RealityKit.Material])] = [:]
      var selectionOutlinedNodes: Set<Int> = []
      var lastSceneCueNames: [String] = []
      var appliedNavMode: WalkthroughNavigationMode = .orbit
      var appliedNavFlying = false
      var tapeMeasureActive = false
      var tapePendingStart: SIMD3<Float>? = nil

      init(events: ThreeLiveEventSink) {
        self.events = events
        super.init()
        self.roboticsBridge = ThreeLiveRoboticsBridge(
          onState: { [weak self] payload in self?.events.roboticsState(payload) },
          onReplayTick: { [weak self] payload in self?.events.roboticsReplayTick(payload) }
        )
        self.animationBridge = ThreeLiveAnimationBridge(
          onTick: { [weak self] payload in self?.events.animationTick(payload) }
        )
        cameraAnchor.addChild(camera)
        // Frames to Gemini and on-device detection pause while the app is in the background.
        let center = NotificationCenter.default
        lifecycleObservers = [
          center.addObserver(
            forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main
          ) {
            [weak self] _ in
            Task { @MainActor in
              self?.frames?.paused = true
              self?.detectionFrames?.paused = true
              self?.detectionLoop?.paused = true
              self?.animationBridge?.isLifecyclePaused = true
            }
          },
          center.addObserver(
            forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main
          ) {
            [weak self] _ in
            Task { @MainActor in
              self?.frames?.paused = false
              self?.detectionFrames?.paused = false
              self?.detectionLoop?.paused = false
              self?.animationBridge?.isLifecyclePaused = false
            }
          },
        ]
      }

      // MARK: Frame loop

      func startUpdates(in arView: ARView) {
        guard updateSubscription == nil else { return }
        updateSubscription = arView.scene.subscribe(to: SceneEvents.Update.self) {
          [weak self] event in
          self?.step(dt: event.deltaTime)
        }
      }

      private static let spatialHostRegisterNotification = Notification.Name(
        "com.google.aetherux.spatialPanelHost.register")
      private static let spatialHostUnregisterNotification = Notification.Name(
        "com.google.aetherux.spatialPanelHost.unregister")
      private static let spatialHostDiscoverNotification = Notification.Name(
        "com.google.aetherux.spatialPanelHost.discover")

      @objc func aetherProjectSpatialNode(_ args: NSDictionary) -> NSArray? {
        guard
          let name = args["node"] as? String,
          let ox = (args["ox"] as? NSNumber)?.doubleValue,
          let oy = (args["oy"] as? NSNumber)?.doubleValue,
          let oz = (args["oz"] as? NSNumber)?.doubleValue,
          let arView = self.arView,
          let live = self.live,
          let worldPos = live.worldPosition(
            for: .node(name: name, offset: SIMD3<Float>(Float(ox), Float(oy), Float(oz))))
        else {
          return nil
        }
        let camMat = arView.cameraTransform.matrix
        let rel = worldPos - arView.cameraTransform.translation
        let forward = SIMD3<Float>(
          -camMat.columns.2.x, -camMat.columns.2.y, -camMat.columns.2.z)
        let depth = Double(forward.x * rel.x + forward.y * rel.y + forward.z * rel.z)
        guard depth > 1e-4, let pt = arView.project(worldPos), pt.x.isFinite, pt.y.isFinite else {
          return [NSNumber(value: 0.0), NSNumber(value: 0.0), NSNumber(value: depth), NSNumber(value: false)]
        }
        return [
          NSNumber(value: Double(pt.x)),
          NSNumber(value: Double(pt.y)),
          NSNumber(value: depth),
          NSNumber(value: arView.bounds.contains(pt)),
        ]
      }

      private func reannounceSpatialPanelHost(for targetRegistry: AnyObject?) {
        guard let activeStore = registeredStore else { return }
        announceSpatialPanelHost(
          store: activeStore, viewId: registeredViewId ?? "", targetRegistry: targetRegistry)
      }

      private func announceSpatialPanelHost(
        store: StateStore, viewId: String, targetRegistry: AnyObject? = nil
      ) {
        NotificationCenter.default.post(
          name: Self.spatialHostRegisterNotification,
          object: targetRegistry,
          userInfo: [
            "store": store,
            "targetId": viewId,
            "token": spatialHostToken.uuidString,
            "owner": self,
          ])
      }

      private func retractSpatialPanelHost(store: StateStore, viewId: String) {
        NotificationCenter.default.post(
          name: Self.spatialHostUnregisterNotification,
          object: nil,
          userInfo: [
            "store": store,
            "targetId": viewId,
            "token": spatialHostToken.uuidString,
          ])
      }

      func unregisterFromRegistry() {
        if let observer = spatialDiscoverObserver {
          NotificationCenter.default.removeObserver(observer)
          spatialDiscoverObserver = nil
        }
        if let prevStore = registeredStore {
          retractSpatialPanelHost(store: prevStore, viewId: registeredViewId ?? "")
          ThreeLiveViewRegistry.shared.unregister(self, for: prevStore)
          registeredStore = nil
          registeredViewId = nil
        }
      }

      func stop() {
        stopPlacement()
        unregisterFromRegistry()
        onActivateAR = nil
        lastGlbData = nil
        lastSceneThreeLive = nil
        updateSubscription?.cancel()
        updateSubscription = nil
        pendingCamera?.cancel()
        pendingWalkPitch?.cancel()
        pendingWalkPitch = nil
        lastWalkPitchDeg = .nan
        lastAutoStudioExposure = .nan
        lastAutoSkyProbeTime = 0
        cachedAutoSkyVisibility = 1.0
        pendingDetections?.cancel()
        loadTask?.cancel()
        editTask?.cancel()
        editTask = nil
        editor = nil
        layers?.dispose()
        layers = nil
        walkthrough = nil
        detectionLoop?.stop()
        detectionLoop = nil
        detectionFrames = nil
        features?.dispose()
        features = nil
        live?.stop()
        live = nil
        #if os(iOS) && canImport(CoreImage)
          if #available(iOS 15.0, *), let proc = postProcessor as? XRLivePostProcessor,
            let arView = arView
          {
            proc.detach(from: arView)
          }
        #endif
        postProcessor = nil
        holdToAsk?.cancel()
        gemini?.disconnect()
        gemini = nil
        frames = nil
        detachSim()
        roboticsBridge?.detach()
        animationBridge?.detach(emitReset: false)
        for o in lifecycleObservers { NotificationCenter.default.removeObserver(o) }
        lifecycleObservers.removeAll()
      }

      /// Places the scene in the room: the model waits for a surface, then for a tap.
      private func startPlacement(of entity: Entity, in arView: ARView) {
        arPlacement?.stop()
        pivot.transform = .identity
        let box = entity.visualBounds(relativeTo: pivot)
        let placement = XRArPlacementController(
          arView: arView, root: pivot, center: box.center, halfExtents: box.extents / 2,
          fixedScale: config.arScale == "fixed")
        placement.onStatus = { [weak self] status in
          let name: String
          switch status {
          case .searching: name = "searching"
          case .readyToPlace: name = "ready"
          case .placed: name = "placed"
          }
          // Not from inside the render update: a state change may rebuild this view.
          DispatchQueue.main.async { self?.events.arStatus(name) }
        }
        arPlacement = placement
        events.arStatus("searching")
        placement.start()
      }

      func stopPlacement() {
        guard let placement = arPlacement else { return }
        arPlacement = nil
        placement.stop()
        events.arStatus("off")
      }

      private func step(dt: TimeInterval) {
        arPlacement?.step()
        var autoExpCamPos: SIMD3<Float>? = nil
        if !isAR {
          if let wt = walkthrough, wt.mode != .orbit {
            wt.step(dt: dt)
            let p = wt.pose.pitchDeg
            if p.isFinite && (lastWalkPitchDeg.isNaN || abs(p - lastWalkPitchDeg) > 0.25) {
              lastWalkPitchDeg = p
              scheduleWalkPitch(p)
            }
            let eye = wt.pose.eyePosition
            let fwd = wt.pose.forwardVector
            let target = eye + fwd
            let eyeF = SIMD3<Float>(Float(eye.x), Float(eye.y), Float(eye.z))
            if config.exposureAuto { autoExpCamPos = eyeF }
            camera.look(
              at: SIMD3<Float>(Float(target.x), Float(target.y), Float(target.z)),
              from: eyeF, relativeTo: nil)
            let activeFov = Float(wt.walkFov)
            applyLensShift(fovDeg: activeFov)
            pivot.transform = .identity
          } else {
            if !lastWalkPitchDeg.isNaN {
              lastWalkPitchDeg = .nan
              pendingWalkPitch?.cancel()
              pendingWalkPitch = nil
            }
            let now = ProcessInfo.processInfo.systemUptime
            if let change = orbit.step(dt: dt, now: now, pointerDown: pointerDown) {
              scheduleCamera(change)
            }
            let eye = orbit.eye
            let target = orbit.target
            let eyeF = SIMD3<Float>(Float(eye.x), Float(eye.y), Float(eye.z))
            if config.exposureAuto { autoExpCamPos = eyeF }
            camera.look(
              at: SIMD3<Float>(Float(target.x), Float(target.y), Float(target.z)),
              from: eyeF, relativeTo: nil)
            let activeFov = Float(effectiveFieldOfViewDeg())
            applyLensShift(fovDeg: activeFov)
            pivot.setTransformMatrix(orbit.turntableMatrix, relativeTo: nil)
          }
        } else if config.exposureAuto {
          autoExpCamPos = arView?.cameraTransform.translation
        }
        if config.exposureAuto, let live = live {
          var appliedToProcessor = false
          #if os(iOS) && canImport(CoreImage)
            if #available(iOS 15.0, *), let proc = postProcessor as? XRLivePostProcessor {
              // Step adaptiveExposureController directly so XRLiveRealityKitSession.stepAdaptiveExposure
              // (which writes lastStudioExposure on v2.0.1) does not double-expose against proc.exposure.
              if let camPos = autoExpCamPos {
                let now = ProcessInfo.processInfo.systemUptime
                if now - lastAutoSkyProbeTime >= 0.2 {
                  lastAutoSkyProbeTime = now
                  cachedAutoSkyVisibility = live.sampleSkyVisibility(cameraPosition: camPos)
                }
              }
              let ambient = Double(live.daylightController.evaluate()?.ambientIntensity ?? 1.0)
              _ = live.adaptiveExposureController.updateAnalytic(
                ambientIntensity: ambient, skyVisibility: cachedAutoSkyVisibility)
              let nextD = live.adaptiveExposureController.step(dtSec: dt)
              if abs(nextD - proc.exposure) > 0.005
                || (live.adaptiveExposureController.isSettled && abs(nextD - proc.exposure) > 1e-6)
              {
                proc.exposure = nextD
              }
              appliedToProcessor = true
            }
          #endif
          if !appliedToProcessor {
            let nextExp = live.stepAdaptiveExposure(dtSec: dt, cameraPosition: autoExpCamPos)
            if !isAR {
              let nextD = Double(nextExp)
              if lastAutoStudioExposure.isNaN || abs(nextD - lastAutoStudioExposure) > 0.01 {
                lastAutoStudioExposure = nextD
                if live.daylightController.evaluate() != nil {
                  live.applyDaylight()
                } else {
                  live.installStudioLights(exposure: nextExp)
                }
              }
            }
          }
        }
        features?.step(dt: dt)
        stepSim(dt: dt)
        roboticsBridge?.stepFrame(dt: dt)
        animationBridge?.stepFrame(dt: dt)
      }

      // MARK: xr-live-sim

      /// Creates the `xr-live-sim` world when the scene declares sim traits.
      func attachSim(live: XRLiveRealityKitSession, glb: Data) {
        detachSim()
        guard let root = XRLiveGLB.jsonRoot(fromGLB: glb) else { return }
        let world = XRSimWorld(session: live.session, gltf: root)
        guard !world.bodies.isEmpty else { return }
        world.delegate = simBridge
        config.apply(to: world)
        sim = world
        let view = XRSimRealityKitBridge(world: world, live: live)
        view.onCameraFollow = { [weak self] target, polarDeg, distance, reframe in
          guard let self = self, !self.isAR else { return }
          self.orbit.follow(target)
          if target != nil && reframe {
            self.orbit.frameFollow(polarDeg: polarDeg, distance: distance)
          }
        }
        simView = view
        publishSimUi()
      }

      func detachSim() {
        sim?.delegate = nil
        sim = nil
        _ = simBridge.drain()
        simView?.dispose()
        simView = nil
        // Releasing the player stops its AVAudioEngine.
        simPlayer = nil
        simController?.publish(hasCharacter: false, canFire: false, hud: "")
      }

      /// Applies new options; restarts the scenario when `scenarioResetKey` changed.
      func updateSim(previousResetKey: String) {
        guard let world = sim else { return }
        config.apply(to: world)
        if config.scenarioResetKey != previousResetKey {
          world.reset()
          flushSim()
        }
        publishSimUi()
      }

      private func stepSim(dt: TimeInterval) {
        guard let world = sim, let arView = arView else { return }
        if let input = simController {
          world.moveX = input.moveX
          world.moveZ = input.moveZ
          if input.takeJump() { world.jump() }
          if input.takeFire() { world.fire() }
        }
        world.step(
          dt: dt, headPose: XRPose(matrix: arView.cameraTransform.matrix), inXRSession: isAR)
        flushSim()
        simView?.sync()
        publishSimUi()
      }

      /// Applies buffered sim output: session changes, events, clips, audio and instances.
      private func flushSim() {
        live?.applyPendingChanges()
        for out in simBridge.drain() {
          switch out {
          case .event(let type, let detail):
            if let (name, fields) = ThreeLiveSimBridge.aetherEvent(type, detail) {
              events.simEvent(name, fields)
            }
          case .clip(let name):
            guard let root = live?.root,
              let anim = root.availableAnimations.first(where: { $0.definition.name == name })
            else { break }
            root.playAnimation(anim.repeat(), transitionDuration: 0.2, startsPaused: false)
          case .audio(let cue, let pan, let gain, let pitch):
            guard config.synthAudio else { break }
            let player = simPlayer ?? SynthAudio.Player()
            simPlayer = player
            player.play(
              cue, pan: pan, gain: gain * max(0, min(1, config.synthVolume)), pitch: pitch)
          case .pose(let id, let template, let pos, let rot, let visible):
            simView?.instancePose(
              id, template: template, position: pos, rotation: rot, visible: visible)
          case .removed(let id):
            simView?.instanceRemoved(id)
          }
        }
      }

      private func publishSimUi() {
        guard let controller = simController else { return }
        guard let world = sim else {
          controller.publish(hasCharacter: false, canFire: false, hud: "")
          return
        }
        let hudMode = config.simHud.trimmingCharacters(in: .whitespaces).lowercased()
        var hud = ""
        if hudMode != "none", let sc = Objectives.scenario(world) {
          hud = ThreeLiveSimController.hudText(sc, minimal: hudMode == "minimal")
        }
        let mode = HitZones.mode(world)
        controller.publish(
          hasCharacter: world.character != nil,
          canFire: mode == "projectile" || mode == "hitscan",
          hud: hud)
      }

      private func formatOrbitTarget() -> String {
        let t = orbit.target
        guard t.x.isFinite && t.y.isFinite && t.z.isFinite else { return "" }
        return String(
          format: "%.4fm %.4fm %.4fm", locale: Locale(identifier: "en_US_POSIX"), t.x, t.y, t.z)
      }

      private func scheduleCamera(_ change: XRCameraChange) {
        pendingCamera?.cancel()
        let work = DispatchWorkItem { [weak self] in
          guard let self else { return }
          self.events.cameraChange(change, self.formatOrbitTarget())
        }
        pendingCamera = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
      }

      private func scheduleWalkPitch(_ pitchDeg: Double) {
        pendingWalkPitch?.cancel()
        let work = DispatchWorkItem { [weak self] in
          self?.events.walkPitchChange(pitchDeg)
        }
        pendingWalkPitch = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
      }

      /// Frames the loaded scene with the orbit camera (non-AR mode only).
      func frame(_ entity: Entity) {
        let bounds = entity.visualBounds(relativeTo: nil)
        let center = bounds.isEmpty ? SIMD3<Float>(0, 0, 0) : bounds.center
        let radius = bounds.isEmpty ? 1 : simd_length(bounds.extents) / 2
        orbit.apply(config.cameraOptions)
        orbit.setBounds(
          center: SIMD3<Double>(Double(center.x), Double(center.y), Double(center.z)),
          radius: Double(radius))
        syncIdealAspect()
      }

      /// Computes and applies the scene's ideal framing aspect (`<model-viewer>` `ModelScene.idealAspect`)
      /// so portrait viewports widen vertical FOV instead of clipping horizontally.
      func syncIdealAspect(for active: XRLiveRealityKitSession? = nil) {
        guard let session = (active ?? live)?.session else { return }
        orbit.setIdealAspect(
          session.sceneIdealAspect(
            forTarget: orbit.hasCustomTarget ? orbit.turntablePivot : nil,
            radius: orbit.framingRadius,
            framedFovDeg: orbit.framedFieldOfViewDeg
          )
        )
      }

      /// Vertical FOV widened for narrow viewports via `orbit.idealAspect` (matches Web, Android,
      /// and `ContentView`). Use raw `orbit.fieldOfViewDeg` for serialized bookmarks/telemetry.
      func effectiveFieldOfViewDeg() -> Double {
        let size = arView?.bounds.size ?? .zero
        let aspect = (size.width > 0 && size.height > 0) ? Double(size.width / size.height) : 1.0
        return orbit.effectiveFieldOfViewDeg(aspect: aspect)
      }

      /// Merges scene-embedded `extras.threeLive.cameraOptions` defaults beneath explicit host props.
      func resolvedCameraOptions(for active: XRLiveRealityKitSession? = nil) -> XRCameraOptions {
        (active ?? live)?.session.resolvedCameraOptions(host: config.cameraOptions)
          ?? config.cameraOptions
      }

      /// Selects `config.variantName` when changed and recolors active primitives.
      func applyVariantIfNeeded(live: XRLiveRealityKitSession) {
        guard config.variantName != appliedVariantName else { return }
        appliedVariantName = config.variantName
        let requested = config.variantName.isEmpty ? nil : config.variantName
        guard live.session.selectVariant(requested) else { return }
        var seen = Set<Int>()
        for n in 0..<live.session.nodeCount {
          for m in live.session.materialIndices(forNode: n)
          where m >= 0 && seen.insert(m).inserted {
            if let state = live.session.material(at: m) {
              live.session.delegate?.materialChanged(m, material: state)
            }
          }
        }
        live.applyPendingChanges()
        events.variantApplied(live.session.activeVariantName ?? "")
      }

      // MARK: Detections

      /// Locates `config.detections` in 3D when it changed (or `force`, after a scene load).
      func updateDetections(force: Bool = false) {
        guard force || config.detections != detectionsJSON else { return }
        detectionsJSON = config.detections
        pendingDetections?.cancel()
        locateDetections(retries: 30)
      }

      private func locateDetections(retries: Int) {
        let boxes = XRDetections.parse(json: detectionsJSON)
        guard !boxes.isEmpty, live != nil, let arView = arView else { return }
        guard
          let matrices = ARViewFrameSource.cameraMatrices(
            of: arView, fieldOfViewDegrees: effectiveFieldOfViewDeg())
        else {
          // Not laid out yet: retry for about a second.
          guard retries > 0 else { return }
          let work = DispatchWorkItem { [weak self] in self?.locateDetections(retries: retries - 1)
          }
          pendingDetections = work
          DispatchQueue.main.asyncAfter(deadline: .now() + 0.033, execute: work)
          return
        }
        for d in XRDetections.detect(
          boxes, cameraWorld: matrices.world, projection: matrices.projection)
        {
          events.objectDetected(d.label, d.position.x, d.position.y, d.position.z)
        }
      }

      /// Locates boxes Gemini reported for the last frame it saw (current camera without frames).
      private func locateReported(_ boxes: [XRDetections.Box]) {
        let world: simd_float4x4
        let projection: simd_float4x4
        if let frame = frames?.history.latest {
          world = frame.cameraWorld
          projection = frame.projection
        } else if let arView = arView,
          let matrices = ARViewFrameSource.cameraMatrices(
            of: arView, fieldOfViewDegrees: effectiveFieldOfViewDeg())
        {
          world = matrices.world
          projection = matrices.projection
        } else {
          return
        }
        for d in XRDetections.detect(boxes, cameraWorld: world, projection: projection) {
          events.objectDetected(d.label, d.position.x, d.position.y, d.position.z)
        }
      }

      /// Starts or stops the ~2 Hz on-device `XRObjectDetectionLoop` (`objectDetection == "on-device"`).
      func syncOnDeviceDetection() {
        guard config.objectDetection == "on-device",
          let arView = arView,
          capabilities.check(.camera, feature: "objectDetection")
        else {
          detectionLoop?.stop()
          detectionLoop = nil
          detectionFrames = nil
          return
        }
        if detectionLoop != nil { return }
        let detector: XRObjectDetector?
        #if canImport(Vision)
          detector = XRObjectDetectors.current() ?? XRVisionDetector()
        #else
          detector = XRObjectDetectors.current()
        #endif
        guard let detector = detector else { return }
        let source = ARViewFrameSource(arView: arView) { [weak self] in
          self?.effectiveFieldOfViewDeg() ?? 45
        }
        detectionFrames = source
        let loop = XRObjectDetectionLoop(
          captureFrame: source.makeFrameCapture(), detector: detector
        ) {
          [weak self] located in
          guard let self = self else { return }
          for d in located {
            self.events.objectDetected(d.label, d.position.x, d.position.y, d.position.z)
          }
        }
        loop.start()
        detectionLoop = loop
      }

      // MARK: Gestures

      public func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
      ) -> Bool {
        gestureRecognizer is UIPinchGestureRecognizer || other is UIPinchGestureRecognizer
      }

      func syncTapeMeasureState() {
        let sm = config.spatialMeasure.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let active = (sm == "tape" || sm == "both")
        let wasActive = tapeMeasureActive
        tapeMeasureActive = active
        if !active && (wasActive || tapePendingStart != nil) {
          tapePendingStart = nil
          features?.clearMeasurements()
        }
      }

      private func raycastTapeSurface(
        at point: CGPoint, in arView: ARView, live: XRLiveRealityKitSession
      ) -> SIMD3<Float>? {
        if let ray = arView.ray(through: point) {
          let len = simd_length(ray.direction)
          if len.isFinite, len > 1e-6 {
            let origin = ray.origin
            let dir = ray.direction / len
            let session = live.session
            var bestT: Float = 200.0
            var bestPoint: SIMD3<Float>? = nil
            for node in 0..<session.nodeCount {
              guard session.isEffectivelyVisible(node),
                session.traits(at: node)?.pointerEventsNone != true,
                let lb = session.localBounds(forNode: node)
              else { continue }
              let world = session.worldMatrix(of: node)
              let det = world.determinant
              guard det.isFinite, abs(det) > 1e-8 else { continue }
              let inv = world.inverse
              let lo4 = inv * SIMD4<Float>(origin.x, origin.y, origin.z, 1)
              let lf4 = inv * SIMD4<Float>(origin.x + dir.x, origin.y + dir.y, origin.z + dir.z, 1)
              let lo = SIMD3<Float>(lo4.x, lo4.y, lo4.z)
              let ld = SIMD3<Float>(lf4.x - lo4.x, lf4.y - lo4.y, lf4.z - lo4.z)
              var tMin: Float = 0
              var tMax = Float.infinity
              var miss = false
              for k in 0..<3 {
                if abs(ld[k]) < 1e-8 {
                  if lo[k] < lb.min[k] || lo[k] > lb.max[k] {
                    miss = true
                    break
                  }
                } else {
                  let invD = 1 / ld[k]
                  var t1 = (lb.min[k] - lo[k]) * invD
                  var t2 = (lb.max[k] - lo[k]) * invD
                  if t1 > t2 { swap(&t1, &t2) }
                  if t1 > tMin { tMin = t1 }
                  if t2 < tMax { tMax = t2 }
                  if tMin > tMax {
                    miss = true
                    break
                  }
                }
              }
              if miss || tMax < 1e-4 || tMin >= bestT { continue }
              if let bvh = session.collisionBvh(forNode: node) {
                if let hit = bvh.raycastClosest(
                  origin: SIMD3<Double>(Double(lo.x), Double(lo.y), Double(lo.z)),
                  direction: SIMD3<Double>(Double(ld.x), Double(ld.y), Double(ld.z)),
                  tMin: 1e-4,
                  tMax: Double(bestT),
                  cull: .double
                ) {
                  let t = Float(hit.distance)
                  if t < bestT {
                    bestT = t
                    bestPoint = origin + dir * t
                  }
                }
              } else {
                let tLocal = tMin >= 1e-4 ? tMin : tMax
                let lp = lo + ld * tLocal
                let wp4 = world * SIMD4<Float>(lp.x, lp.y, lp.z, 1)
                let wp = SIMD3<Float>(wp4.x, wp4.y, wp4.z)
                let dist = simd_length(wp - origin)
                if dist < bestT {
                  bestT = dist
                  bestPoint = wp
                }
              }
            }
            if let hit = bestPoint { return hit }
          }
        }
        return pointerHit(at: point, in: arView)?.position
      }

      /// Nearest entity under `point` that touches can land on. Nodes with
      /// `userData.xr.pointerEvents: 'none'` let them through to what is behind, as on web.
      private func pointerHit(at point: CGPoint, in arView: ARView) -> CollisionCastHit? {
        arView.hitTest(point, query: .all, mask: .all)
          .filter { hit in
            guard let live = live, let node = live.nodeIndex(for: hit.entity) else { return true }
            return live.session.traits(at: node)?.pointerEventsNone != true
          }
          .min { $0.distance < $1.distance }
      }

      @objc func handleTap(_ recognizer: UITapGestureRecognizer) {
        guard let arView = arView else { return }
        if arPlacement?.handleTap() == true { return }
        orbit.touch(now: ProcessInfo.processInfo.systemUptime)
        let point = recognizer.location(in: arView)
        if tapeMeasureActive, let features = features, let live = live {
          guard let pt = raycastTapeSurface(at: point, in: arView, live: live) else { return }
          if tapePendingStart == nil {
            tapePendingStart = pt
            features.beginTape(pt)
            events.measureStart(pt)
          } else {
            tapePendingStart = nil
            features.updateTape(pt)
            features.endTape()
          }
          return
        }
        guard let hit = pointerHit(at: point, in: arView) else {
          // A tap on empty space still counts for a small object it only just missed.
          _ = live?.handleTap(at: point, in: arView)
          return
        }
        ensureGemini()
        if let world = sim {
          let hp = SIMD3<Double>(
            Double(hit.position.x), Double(hit.position.y), Double(hit.position.z))
          if let id = simView?.instanceId(for: hit.entity) {
            world.selectInstance(id, hitPoint: hp)
          } else {
            world.select(nodeIndex: live?.nodeIndex(for: hit.entity) ?? -1, hitPoint: hp)
          }
          flushSim()
        }
        // Dispatch into the behavior graph first, then report the click.
        _ = live?.handleTap(on: hit.entity, hitPoint: hit.position)
        let index = live?.nodeIndex(for: hit.entity) ?? -1
        let mesh = live?.session.meshName(forNode: index) ?? hit.entity.name
        events.meshClick(
          index, mesh, hit.position.x, hit.position.y, hit.position.z,
          hit.normal.x, hit.normal.y, hit.normal.z)
      }

      @objc func handlePan(_ recognizer: UIPanGestureRecognizer) {
        guard let arView = arView else { return }
        let point = recognizer.location(in: arView)
        if let placement = arPlacement, !capturingPointer {
          let captured =
            recognizer.state == .began && (features?.pointerDown(at: point, in: arView) ?? false)
          if !captured {
            placement.handlePan(recognizer.state, at: point)
            return
          }
          capturingPointer = true
          pointerDown = true
          lastPan = point
          return
        }
        switch recognizer.state {
        case .began:
          pointerDown = true
          lastPan = point
          capturingPointer = features?.pointerDown(at: point, in: arView) ?? false
        case .changed:
          if capturingPointer {
            features?.pointerMove(at: point, in: arView)
          } else if !isAR {
            let dx = Double(point.x - lastPan.x)
            let dy = Double(point.y - lastPan.y)
            if let wt = walkthrough, wt.mode != .orbit {
              let mode = config.dragLook.trimmingCharacters(in: .whitespacesAndNewlines)
                .lowercased()
              let sign: Double = (mode == "fps") ? -1.0 : 1.0
              wt.applyLookDelta(dxDeg: dx * 0.25 * sign, dyDeg: dy * 0.25 * sign)
            } else {
              orbit.drag(dx: dx, dy: dy, now: ProcessInfo.processInfo.systemUptime)
            }
          }
          lastPan = point
        default:
          if capturingPointer { features?.pointerUp() }
          capturingPointer = false
          pointerDown = false
          orbit.touch(now: ProcessInfo.processInfo.systemUptime)
        }
      }

      @objc func handleTwist(_ recognizer: UIRotationGestureRecognizer) {
        guard recognizer.state == .changed else { return }
        arPlacement?.handleRotation(radians: recognizer.rotation)
        recognizer.rotation = 0
      }

      @objc func handlePinch(_ recognizer: UIPinchGestureRecognizer) {
        if let placement = arPlacement {
          guard recognizer.state == .changed else { return }
          placement.handlePinch(factor: recognizer.scale)
          recognizer.scale = 1
          return
        }
        if let wt = walkthrough, wt.mode != .orbit { return }
        guard !isAR, !capturingPointer, recognizer.state == .changed else { return }
        orbit.pinch(scale: Double(recognizer.scale), now: ProcessInfo.processInfo.systemUptime)
        recognizer.scale = 1
      }

      @objc func handleLongPress(_ recognizer: UILongPressGestureRecognizer) {
        guard let arView = arView, let live = live else { return }
        switch recognizer.state {
        case .began:
          let point = recognizer.location(in: arView)
          guard let hit = pointerHit(at: point, in: arView),
            let found = holdToAskOptions(for: hit.entity, live: live),
            let controller = ensureGemini()
          else { return }
          let hold = holdToAsk ?? makeHoldToAsk(controller)
          let name =
            live.session.meshName(forNode: found.node) ?? live.session.nodeName(at: found.node)
          hold.begin(meshName: name, options: found.options)
        case .ended, .cancelled, .failed:
          holdToAsk?.end()
        default:
          break
        }
      }

      private func holdToAskOptions(for entity: Entity, live: XRLiveRealityKitSession)
        -> (node: Int, options: XRLiveHoldToAsk)?
      {
        var current: Entity? = entity
        var depth = 0
        while let e = current, depth < 256 {
          if let node = live.nodeIndex(for: e),
            let options = live.session.traits(at: node)?.holdToAsk
          {
            return (node: node, options: options)
          }
          current = e.parent
          depth += 1
        }
        return nil
      }

      private func makeHoldToAsk(_ controller: XRGeminiLiveController) -> HoldToAskController {
        let hold = HoldToAskController(controller: controller)
        hold.onHoldToAsk = { [weak self] mesh, transcript, prompt in
          self?.events.holdToAsk(mesh, transcript, prompt)
        }
        holdToAsk = hold
        return hold
      }

      /// Connects Gemini Live on the first interaction (never at load).
      @discardableResult
      func ensureGemini() -> XRGeminiLiveController? {
        let key =
          config.geminiLiveUrl + "\n" + config.geminiLiveSetup + "\n\(config.geminiStreamFrames)"
          + "\n\(config.geminiFrameIntervalMs)\n\(config.geminiDetectObjects)\n\(capabilities)"
        if let g = gemini, key == geminiKey { return g }
        holdToAsk?.cancel()
        holdToAsk = nil
        gemini?.disconnect()
        gemini = nil
        geminiKey = key
        guard !config.geminiLiveUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
          capabilities.check(.network, feature: "geminiLiveUrl", url: config.geminiLiveUrl),
          capabilities.check(.microphone, feature: "geminiLiveUrl"),
          GeminiLiveEndpoints.isAllowedLiveURL(config.geminiLiveUrl),
          let url = URL(string: config.geminiLiveUrl),
          let transport = URLSessionLiveTransport(url: url)
        else { return nil }
        var provider: XRGeminiLiveController.FrameProvider?
        if config.geminiStreamFrames,
          capabilities.check(.camera, feature: "geminiStreamFrames"),
          let arView = arView
        {
          let source = ARViewFrameSource(arView: arView) { [weak self] in
            self?.effectiveFieldOfViewDeg() ?? 45
          }
          frames = source
          provider = source.makeProvider()
        } else {
          frames = nil
        }
        let controller = XRGeminiLiveController(
          frameProvider: provider, audioSink: AVAudioPcmSink())
        controller.onTranscript = { [weak self] ev in self?.events.transcript(ev) }
        // Callbacks run on the main queue (like onTranscript above).
        controller.onObjectsReported = { [weak self] boxes in self?.locateReported(boxes) }
        var setup: [String: Any]?
        if !config.geminiLiveSetup.isEmpty, let data = config.geminiLiveSetup.data(using: .utf8) {
          setup = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        }
        controller.connect(
          transport, setup: setup, frameInterval: config.geminiFrameIntervalMs / 1000,
          streamFrames: provider != nil, detectObjects: config.geminiDetectObjects)
        gemini = controller
        return controller
      }

      // MARK: Studio controls, layers, walkthrough & scene edits

      func clearScene(in arView: ARView, preserveEditor: Bool = false) {
        lastGlbData = nil
        lastSceneThreeLive = nil
        appliedVariantName = ""
        lastAutoStudioExposure = .nan
        lastAutoSkyProbeTime = 0
        cachedAutoSkyVisibility = 1.0
        appliedHiddenLayers = ""
        appliedSoloLayer = ""
        appliedHiddenMeshesRaw = ""
        appliedHiddenMeshIndices.removeAll()
        appliedCameraActionRev = ""
        layers?.dispose()
        layers = nil
        walkthrough = nil
        if !preserveEditor {
          appliedBookmarkName = ""
          appliedNavMode = .orbit
          appliedNavFlying = false
          editTask?.cancel()
          editTask = nil
          editor = nil
        }
        features?.dispose()
        features = nil
        tapePendingStart = nil
        selectionSavedMaterials.removeAll()
        selectionOutlinedNodes.removeAll()
        appliedSelectionOutlineKey = ""
        detachSim()
        roboticsBridge?.detach()
        animationBridge?.detach(emitReset: true)
        live?.stop()
        live = nil
        #if os(iOS) && canImport(CoreImage)
          if #available(iOS 15.0, *), let proc = postProcessor as? XRLivePostProcessor {
            proc.detach(from: arView)
          }
        #endif
        postProcessor = nil
        let stale = arView.scene.anchors.filter { $0 !== cameraAnchor }
        for anchor in stale { arView.scene.removeAnchor(anchor) }
        pivot.children.removeAll()
      }

      func applyStudioConfig(
        live: XRLiveRealityKitSession, prev: ThreeLiveConfig, force: Bool
      ) {
        applyPostProcessing(live: live, prev: prev, force: force)
        applySelectionAndOutline(live: live, force: force)
        if force || config.cameraLensShift != prev.cameraLensShift {
          bookmarkLensShift = nil
        }
        applyDaylightAndQuality(live: live, prev: prev, force: force)
        let layersChanged = applyLayers(force: force)
        applyWalkthrough(prev: prev, force: force)
        if force || config.cutaway != prev.cutaway {
          let cut = config.cutaway.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
          live.session.cutawayEnabled = (cut != "off" && cut != "false" && cut != "none")
        }
        applyHiddenMeshes(live: live, force: force || layersChanged)
        applyCameraAction(config.cameraAction)
      }

      private func applyLensShift(fovDeg: Float) {
        let clampedFov = min(179.0, max(1.0, fovDeg.isFinite ? fovDeg : 30.0))
        let rawShift = Float(bookmarkLensShift ?? config.cameraLensShift)
        let shiftY = rawShift.isFinite ? min(0.35, max(-0.35, rawShift)) : 0.0
        #if compiler(>=6.0)
          if #available(iOS 18.0, visionOS 2.0, *), abs(shiftY) > 1e-4 {
            let bounds = arView?.bounds ?? .zero
            let aspect: Float =
              (bounds.height > 1 && bounds.width > 1)
              ? Float(bounds.width / bounds.height) : 1.0
            let key = "\(shiftY)|\(clampedFov)|\(aspect)"
            if !lensShiftActive || key != lastLensShiftKey {
              let nearZ: Float = 0.01
              let farZ: Float = 1000.0
              let f = 1.0 / tan(clampedFov * .pi / 360.0)
              var m = simd_float4x4(0)
              m.columns.0 = SIMD4<Float>(f / max(0.01, aspect), 0, 0, 0)
              m.columns.1 = SIMD4<Float>(0, f, 0, 0)
              // Positive shiftY shifts the view upward (matches Three.js/Filament +2*shiftY).
              m.columns.2 = SIMD4<Float>(0, 2.0 * shiftY, nearZ / (farZ - nearZ), -1.0)
              m.columns.3 = SIMD4<Float>(0, 0, (farZ * nearZ) / (farZ - nearZ), 0)
              camera.components.remove(PerspectiveCameraComponent.self)
              camera.components.set(ProjectiveTransformCameraComponent(projectionMatrix: m))
              lensShiftActive = true
              lastLensShiftKey = key
            }
            return
          }
          if #available(iOS 18.0, visionOS 2.0, *), lensShiftActive {
            camera.components.remove(ProjectiveTransformCameraComponent.self)
            lensShiftActive = false
            lastLensShiftKey = ""
          }
        #endif
        if camera.components[PerspectiveCameraComponent.self] == nil {
          camera.components.set(
            PerspectiveCameraComponent(
              near: 0.01, far: 1000.0, fieldOfViewInDegrees: clampedFov))
        } else {
          camera.camera.fieldOfViewInDegrees = clampedFov
        }
      }

      private func applyHiddenMeshes(live: XRLiveRealityKitSession, force: Bool) {
        let trimmed = config.hiddenMeshes.trimmingCharacters(in: .whitespacesAndNewlines)
        if !force && trimmed == appliedHiddenMeshesRaw { return }
        appliedHiddenMeshesRaw = trimmed
        let next: Set<Int> =
          (trimmed.isEmpty || trimmed == "[]")
          ? [] : live.session.resolveSelectedNodeIndices(trimmed)
        var restoredAny = false
        for idx in appliedHiddenMeshIndices where !next.contains(idx) {
          _ = live.session.setNodeVisible(idx, true)
          restoredAny = true
        }
        if restoredAny, let lc = layers {
          lc.applyAttributes(hiddenLayers: config.hiddenLayers, soloLayer: config.soloLayer)
        }
        var kept: Set<Int> = []
        for idx in next {
          if appliedHiddenMeshIndices.contains(idx) {
            _ = live.session.setNodeVisible(idx, false)
            kept.insert(idx)
          } else if live.session.isNodeVisible(at: idx) {
            _ = live.session.setNodeVisible(idx, false)
            kept.insert(idx)
          }
        }
        appliedHiddenMeshIndices = kept
      }

      private func applyCameraAction(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return }
        guard let data = trimmed.data(using: .utf8),
          let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else { return }
        let rev: String
        if let s = obj["rev"] as? String {
          rev = s
        } else if let n = obj["rev"] as? NSNumber {
          rev = n.stringValue
        } else {
          return
        }
        if rev.isEmpty || rev == appliedCameraActionRev { return }
        appliedCameraActionRev = rev
        let eyeHeight = jsonDouble(obj["eyeHeight"]).map { min(4.0, max(0.4, $0)) }
        if let eh = eyeHeight, let wt = walkthrough {
          wt.applyAttributes(["eye-height": "\(eh)m"])
        }
        let orbitStr =
          (obj["orbit"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let targetStr =
          (obj["target"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !orbitStr.isEmpty || !targetStr.isEmpty {
          var opts = resolvedCameraOptions()
          if !orbitStr.isEmpty { opts.cameraOrbit = orbitStr }
          if !targetStr.isEmpty { opts.cameraTarget = targetStr }
          orbit.apply(opts)
          syncIdealAspect()
        }
        let level = jsonBool(obj["level"]) ?? false
        if let arr = obj["eyePosition"] as? [Any], arr.count >= 3,
          let ex = jsonDouble(arr[0]), let ey = jsonDouble(arr[1]), let ez = jsonDouble(arr[2]),
          let wt = walkthrough
        {
          let eh = eyeHeight ?? wt.config.eyeHeight
          let yaw = jsonDouble(obj["yawDeg"])
          let pitch = jsonDouble(obj["pitchDeg"])
          wt.teleportTo(x: ex, y: ey - eh, z: ez, yawDeg: yaw, pitchDeg: pitch)
          if level { wt.levelPitch() }
        } else if level, let wt = walkthrough, wt.mode != .orbit {
          wt.levelPitch()
        }
        if jsonBool(obj["jump"]) == true {
          orbit.snap()
        }
      }

      private static func parseHostOutlineSpec(
        _ raw: String, fallbackColor: String
      ) -> XRLiveOutline? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return nil }
        let lower = trimmed.lowercased()
        if lower == "false" || lower == "0" || lower == "none" || lower == "off" {
          return nil
        }
        var color = fallbackColor.isEmpty ? "#38bdf8" : fallbackColor
        var thickness: Float = 3.0
        var pulse = false
        for tok in trimmed.split(whereSeparator: { $0.isWhitespace }) {
          let s = String(tok)
          let sl = s.lowercased()
          if sl == "true" || sl == "on" {
            continue
          } else if sl == "pulse" {
            pulse = true
          } else if s.hasPrefix("#") && (s.count == 4 || s.count == 7) {
            color = s
          } else if let n = Float(s), n.isFinite, n > 0 {
            thickness = n
          }
        }
        return XRLiveOutline(enabled: true, color: color, thickness: thickness, pulse: pulse)
      }

      private static func isStagingOutlineMeshName(_ name: String) -> Bool {
        let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower.isEmpty || lower.hasPrefix("__") { return true }
        for prefix in ["ground", "floor", "stage", "backdrop", "sky", "grid"] {
          if lower == prefix || lower.hasPrefix(prefix + "_") || lower.hasPrefix(prefix + "-") {
            return true
          }
        }
        return false
      }

      private func clearSelectionHighlightMaterials() {
        for (_, pair) in selectionSavedMaterials {
          let (entity, saved) = pair
          if var model = entity.components[ModelComponent.self] {
            model.materials = saved
            entity.components[ModelComponent.self] = model
          }
        }
        selectionSavedMaterials.removeAll()
      }

      private func applySelectionHighlight(to entity: Entity) {
        let highlightColor = UIColor(red: 0.15, green: 0.35, blue: 0.6, alpha: 1.0)
        func visit(_ e: Entity) {
          if e.name == "__xr_outline_shell" { return }
          if var model = e.components[ModelComponent.self] {
            let key = ObjectIdentifier(e)
            if selectionSavedMaterials[key] == nil {
              selectionSavedMaterials[key] = (e, model.materials)
            }
            model.materials = model.materials.map { mat in
              if var pbr = mat as? PhysicallyBasedMaterial {
                pbr.emissiveColor = PhysicallyBasedMaterial.EmissiveColor(
                  color: highlightColor, texture: pbr.emissiveColor.texture)
                pbr.emissiveIntensity = 1.0
                return pbr
              }
              return mat
            }
            e.components[ModelComponent.self] = model
          }
          for child in e.children { visit(child) }
        }
        visit(entity)
      }

      func applySelectionAndOutline(live: XRLiveRealityKitSession, force: Bool) {
        let spec = config.outlineSpec.isEmpty ? (config.outline ? "true" : "") : config.outlineSpec
        let key =
          "\(config.selectedMeshes)|\(spec)|\(config.outlineSelected)|\(config.outlineColor)"
        if !force && key == appliedSelectionOutlineKey { return }
        appliedSelectionOutlineKey = key

        clearSelectionHighlightMaterials()
        let selectedIndices = live.session.resolveSelectedNodeIndices(config.selectedMeshes)
        for idx in selectedIndices {
          if let entity = live.entitiesByNode[idx] {
            applySelectionHighlight(to: entity)
          }
        }

        let lowerSpec = spec.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let explicitlyDisabled =
          lowerSpec == "false" || lowerSpec == "0" || lowerSpec == "none" || lowerSpec == "off"
        let hostTrait =
          explicitlyDisabled
          ? nil
          : Self.parseHostOutlineSpec(spec, fallbackColor: config.outlineColor)

        var nextOutlined = Set<Int>()
        for (idx, entity) in live.entitiesByNode {
          var targetOutline: XRLiveOutline? = nil
          if !explicitlyDisabled {
            if let traitOutline = live.session.traits(at: idx)?.outline, traitOutline.enabled {
              targetOutline = traitOutline
            } else if !selectedIndices.isEmpty {
              if selectedIndices.contains(idx) {
                if let ht = hostTrait {
                  targetOutline = ht
                } else if config.outlineSelected {
                  targetOutline = XRLiveOutline(
                    enabled: true,
                    color: config.outlineColor.isEmpty ? "#38bdf8" : config.outlineColor,
                    thickness: 3.0,
                    pulse: false)
                }
              }
            } else if let ht = hostTrait {
              let nodeName = live.session.nodeName(at: idx) ?? entity.name
              if !Self.isStagingOutlineMeshName(nodeName) {
                targetOutline = ht
              }
            }
          }
          if let outline = targetOutline {
            RealityKitHelper.applyOutline(outline, to: entity)
            nextOutlined.insert(idx)
          } else if selectionOutlinedNodes.contains(idx) || explicitlyDisabled {
            RealityKitHelper.removeOutline(from: entity)
          }
        }
        selectionOutlinedNodes = nextOutlined
      }

      private func applyPostProcessing(
        live: XRLiveRealityKitSession, prev: ThreeLiveConfig, force: Bool
      ) {
        let autoExposureChanged =
          force || config.exposureAuto != prev.exposureAuto
          || config.exposureMin != prev.exposureMin
          || config.exposureMax != prev.exposureMax
          || config.exposureSpeed != prev.exposureSpeed
        if autoExposureChanged {
          live.setAutoExposure(
            enabled: config.exposureAuto,
            min: config.exposureMin ?? 0.35,
            max: config.exposureMax ?? 2.5,
            speed: config.exposureSpeed ?? 1.5)
          if !config.exposureAuto {
            lastAutoStudioExposure = .nan
            lastAutoSkyProbeTime = 0
            cachedAutoSkyVisibility = 1.0
          }
        }
        if !config.exposureAuto && (force || prev.exposureAuto || config.exposure != prev.exposure) {
          live.adaptiveExposureController.setFixedExposure(config.exposure)
        }
        let effectiveExposure =
          config.exposureAuto
          ? Double(live.adaptiveExposureController.currentExposure)
          : config.exposure
        #if os(iOS) && canImport(CoreImage)
          if #available(iOS 15.0, *) {
            guard let arView = arView else { return }
            let normalizedTone = XRLivePostProcessing.normalizeToneMapping(config.toneMapping)
            let bloomChanged =
              force || config.bloom != prev.bloom
              || config.bloomStrength != prev.bloomStrength
              || config.bloomThreshold != prev.bloomThreshold
              || config.bloomRadius != prev.bloomRadius
              || config.bloomExplicitlyDisabled != prev.bloomExplicitlyDisabled
            let sceneHasBloom =
              XRLivePostProcessing.strongestBloom(
                [live.session.sceneBloom]
                  + (0..<live.session.nodeCount).map { live.session.traits(at: $0)?.bloom }
              ) != nil
            let needsProcessor =
              postProcessor != nil
              || normalizedTone != "neutral"
              || config.exposureAuto
              || abs(effectiveExposure - 1.0) > 1e-4
              || config.bloom
              || (sceneHasBloom && !config.bloomExplicitlyDisabled)
            guard needsProcessor else { return }
            if let proc = postProcessor as? XRLivePostProcessor, !bloomChanged {
              proc.toneMapping = normalizedTone
              proc.exposure = effectiveExposure
              return
            }
            let bloomArg: XRLiveBloom?
            if config.bloom {
              bloomArg = XRLiveBloom(
                enabled: true,
                strength: Float(config.bloomStrength),
                threshold: Float(config.bloomThreshold),
                radius: Float(config.bloomRadius))
            } else if config.bloomExplicitlyDisabled || (!force && prev.bloom) {
              bloomArg = XRLiveBloom(enabled: false, strength: 0)
            } else {
              bloomArg = nil
            }
            postProcessor = live.enablePostProcessing(
              on: arView,
              toneMapping: normalizedTone,
              exposure: effectiveExposure,
              bloom: bloomArg)
            return
          }
        #endif
        if !config.exposureAuto && !force && (config.exposure != prev.exposure || prev.exposureAuto)
          && !isAR
        {
          live.installStudioLights(exposure: Float(config.exposure))
          if live.daylightController.evaluate() != nil {
            live.applyDaylight()
          }
        }
      }

      private func applyDaylightAndQuality(
        live: XRLiveRealityKitSession, prev: ThreeLiveConfig, force: Bool
      ) {
        if force || config.quality != prev.quality {
          if !config.quality.isEmpty { live.setQualityPreset(config.quality) }
        }
        if force || config.ambientOcclusion != prev.ambientOcclusion {
          if !config.ambientOcclusion.isEmpty || !force {
            live.ambientOcclusionMode = XRAmbientOcclusionMode(parsing: config.ambientOcclusion)
          }
        }
        // The session has no setters for shadowIntensity / shadowSoftness, and RealityKit has no
        // pass for screenSpaceContactShadows*, so those stay on ThreeLiveConfig.
        if force || config.maxLocalShadowLights != prev.maxLocalShadowLights {
          if let count = config.maxLocalShadowLights { live.setMaxLocalShadowLights(count) }
        }
        if force || config.maxActiveLocalLights != prev.maxActiveLocalLights {
          if config.maxActiveLocalLights != nil || !force {
            live.session.setMaxActiveLocalLights(config.maxActiveLocalLights)
          }
        }
        let hasSkyOverride =
          !config.sky.isEmpty || config.skyClouds != nil || config.iblNeutrality != nil
        let hadSkyOverride =
          !prev.sky.isEmpty || prev.skyClouds != nil || prev.iblNeutrality != nil
        let hasSolarOverride =
          config.solarLatitude != nil || config.solarLongitude != nil || !config.solarDate.isEmpty
          || config.solarTz != nil || config.northYaw != nil
        let daylightChanged =
          force || config.timeOfDay != prev.timeOfDay || config.mood != prev.mood
          || config.sunAzimuth != prev.sunAzimuth || config.daylightLamps != prev.daylightLamps
          || config.sky != prev.sky || config.skyClouds != prev.skyClouds
          || config.iblNeutrality != prev.iblNeutrality
          || config.solarLatitude != prev.solarLatitude
          || config.solarLongitude != prev.solarLongitude || config.solarDate != prev.solarDate
          || config.solarTz != prev.solarTz || config.northYaw != prev.northYaw
          || config.fog != prev.fog
        guard daylightChanged else { return }

        if (force && !config.timeOfDay.isEmpty) || config.timeOfDay != prev.timeOfDay {
          live.setTimeOfDay(config.timeOfDay.isEmpty ? nil : config.timeOfDay)
        }
        if (force && !config.mood.isEmpty) || config.mood != prev.mood {
          live.setMood(config.mood.isEmpty ? nil : config.mood)
        }
        if let az = config.sunAzimuth, force || config.sunAzimuth != prev.sunAzimuth {
          live.setSunAzimuth(az)
        }
        if (force && !config.daylightLamps.isEmpty) || config.daylightLamps != prev.daylightLamps {
          live.setDaylightLamps(config.daylightLamps.isEmpty ? nil : config.daylightLamps)
        }
        if hasSkyOverride || (!force && hadSkyOverride) {
          let baseSky = live.session.sceneSky
          let skyOpts: XRSkyOptions?
          if config.sky.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "none" {
            skyOpts = nil
          } else if hasSkyOverride {
            let mode =
              DaylightController.parseSkyMode(config.sky.isEmpty ? nil : config.sky)
              ?? baseSky?.mode ?? .atmospheric
            skyOpts = XRSkyOptions(
              mode: mode,
              clouds: config.skyClouds ?? baseSky?.clouds,
              iblNeutrality: config.iblNeutrality ?? baseSky?.iblNeutrality,
              iblGroundLift: baseSky?.iblGroundLift)
          } else {
            skyOpts = baseSky
          }
          live.setSkyOptions(skyOpts)
        }
        if hasSolarOverride {
          let baseSolar = live.session.sceneSolar
          if let lat = config.solarLatitude ?? baseSolar?.latitude {
            let solarOpts = XRSolarOptions(
              latitude: lat,
              longitude: config.solarLongitude ?? baseSolar?.longitude,
              date: config.solarDate.isEmpty ? baseSolar?.date : config.solarDate,
              timeOfDay: baseSolar?.timeOfDay,
              tzOffsetHours: config.solarTz ?? baseSolar?.tzOffsetHours,
              northYawDeg: config.northYaw ?? baseSolar?.northYawDeg,
              timeOfDayEvent: baseSolar?.timeOfDayEvent)
            live.setSolarOptions(solarOpts)
          }
        }
        if (force && !config.fog.isEmpty) || config.fog != prev.fog {
          let trimmedFog = config.fog.trimmingCharacters(in: .whitespacesAndNewlines)
          live.setFog(
            trimmedFog.isEmpty || trimmedFog.lowercased() == "off" ? nil : trimmedFog)
        }
        if !force || !config.timeOfDay.isEmpty || !config.mood.isEmpty || hasSkyOverride
          || hasSolarOverride || !config.fog.isEmpty
        {
          live.applyDaylight()
        }
      }

      @discardableResult
      private func applyLayers(force: Bool) -> Bool {
        guard let lc = layers else { return false }
        if config.hiddenLayers != appliedHiddenLayers || config.soloLayer != appliedSoloLayer
          || (force && (!config.hiddenLayers.isEmpty || !config.soloLayer.isEmpty))
        {
          appliedHiddenLayers = config.hiddenLayers
          appliedSoloLayer = config.soloLayer
          lc.applyAttributes(hiddenLayers: config.hiddenLayers, soloLayer: config.soloLayer)
          return true
        }
        return false
      }

      private func applyWalkthrough(prev: ThreeLiveConfig, force: Bool) {
        guard let wt = walkthrough else { return }
        let wtChanged =
          force || config.navigation != prev.navigation || config.walkFov != prev.walkFov
          || config.collision != prev.collision
          || config.collisionMaxMeshTris != prev.collisionMaxMeshTris
          || config.interactDistance != prev.interactDistance
          || config.autoOpenDoors != prev.autoOpenDoors
        if wtChanged {
          var attrs: [String: String?] = [
            "navigation": config.navigation.isEmpty ? "orbit" : config.navigation,
            "collision": config.collision.isEmpty ? "auto" : config.collision,
            "auto-open-doors": config.autoOpenDoors ? "true" : "false",
          ]
          if !config.walkFov.isEmpty { attrs["walk-fov"] = config.walkFov }
          if let maxTris = config.collisionMaxMeshTris {
            attrs["collision-max-mesh-tris"] = String(maxTris)
          }
          if let dist = config.interactDistance { attrs["interact-distance"] = String(dist) }
          let wasOrbit = (wt.mode == .orbit)
          wt.applyAttributes(attrs)
          if wasOrbit && wt.mode != .orbit && !isAR && wt.getBookmarks().isEmpty {
            wt.seedFromOrbit(orbit, includePitch: wt.mode == .fly)
          }
          let flying = (wt.mode == .fly)
          if wt.mode != appliedNavMode || flying != appliedNavFlying {
            appliedNavMode = wt.mode
            appliedNavFlying = flying
            events.navigationChange(wt.mode.rawValue, flying)
          }
        }
        if !config.bookmarkName.isEmpty && config.bookmarkName != appliedBookmarkName {
          appliedBookmarkName = config.bookmarkName
          if wt.goToBookmark(named: config.bookmarkName) {
            let needle = config.bookmarkName.trimmingCharacters(in: .whitespacesAndNewlines)
              .lowercased()
            let bms = wt.getBookmarks()
            let idx = bms.firstIndex(where: { $0.name.lowercased() == needle }) ?? -1
            let resolved = (idx >= 0) ? bms[idx].name : config.bookmarkName
            var bmShift = 0.0
            if idx >= 0 {
              for child in Mirror(reflecting: bms[idx]).children where child.label == "lensShift" {
                if let val = child.value as? Double, val.isFinite {
                  bmShift = max(-0.35, min(0.35, val))
                }
                break
              }
            }
            bookmarkLensShift = bmShift
            events.bookmarkChange(idx, resolved, bmShift)
          }
        }
      }

      private func emitEditResult(
        fallbackOp: String, receipt: SceneEditReceipt?, error: String = ""
      ) {
        guard let r = receipt else {
          events.editResult(
            ThreeLiveEditResult(
              revision: -1, op: fallbackOp, status: "error", applied: false, undoDepth: 0,
              reclaimedBytes: 0, error: error, warningsJson: "[]"))
          return
        }
        events.editResult(
          ThreeLiveEditResult(
            revision: r.revision, op: r.op.rawValue, status: r.status.rawValue, applied: r.applied,
            undoDepth: r.undoDepth, reclaimedBytes: r.reclaimedBytes ?? 0,
            error: r.errors.joined(separator: "; "),
            warningsJson: encodeJSONString(r.warnings, fallback: "[]")))
      }

      func triggerSceneEdit(rawPayload: String, caps: ThreeLiveCapabilities) {
        editTask?.cancel()
        editTask = Task { @MainActor [weak self] in
          guard let self = self else { return }
          guard let payloadData = rawPayload.data(using: .utf8),
            let parsed = (try? JSONSerialization.jsonObject(with: payloadData, options: []))
              as? [String: Any]
          else {
            self.emitEditResult(fallbackOp: "", receipt: nil, error: "Invalid editPayload JSON")
            return
          }
          let opStr = (parsed["op"] as? String ?? "replace")
            .trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
          guard let ed = self.editor else {
            self.emitEditResult(fallbackOp: opStr, receipt: nil, error: "No loaded scene to edit")
            return
          }
          do {
            let receipt: SceneEditReceipt
            switch opStr {
            case "accept": receipt = try ed.acceptNodeEdit()
            case "reject": receipt = try ed.rejectNodeEdit()
            case "undo": receipt = try ed.undoNodeEdit()
            case "compact": receipt = try ed.compact()
            case "replace", "append", "remove":
              let op: SceneEditOp =
                (opStr == "append") ? .append : (opStr == "remove" ? .remove : .replace)
              var replacement: Data?
              if op != .remove {
                if let b64 = parsed["glbBase64"] as? String, !b64.isEmpty {
                  guard let decoded = Data(base64Encoded: b64, options: .ignoreUnknownCharacters)
                  else {
                    throw NSError(
                      domain: "ThreeLiveEdit", code: 1,
                      userInfo: [NSLocalizedDescriptionKey: "Invalid glbBase64 in editPayload"])
                  }
                  replacement = decoded
                } else if let url = parsed["glbUrl"] as? String,
                  !url.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                  guard caps.remoteContent && caps.network else {
                    throw NSError(
                      domain: "ThreeLiveEdit", code: 2,
                      userInfo: [
                        NSLocalizedDescriptionKey:
                          "Capability remote_content and network required for glbUrl edit"
                      ])
                  }
                  guard
                    let fetched = await loadSceneData(
                      from: url.trimmingCharacters(in: .whitespacesAndNewlines), capabilities: caps)
                  else {
                    throw NSError(
                      domain: "ThreeLiveEdit", code: 3,
                      userInfo: [NSLocalizedDescriptionKey: "Failed to fetch edit glbUrl"])
                  }
                  replacement = fetched
                } else if let code = parsed["code"] as? String,
                  !code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                  guard caps.scripts else {
                    throw NSError(
                      domain: "ThreeLiveEdit", code: 4,
                      userInfo: [
                        NSLocalizedDescriptionKey: "Capability scripts required for code edit"
                      ])
                  }
                  replacement = try await ThreeCompiler.compileGLB(code, capabilities: caps)
                } else {
                  throw NSError(
                    domain: "ThreeLiveEdit", code: 5,
                    userInfo: [
                      NSLocalizedDescriptionKey:
                        "\(opStr) edit requires glbBase64, glbUrl, or code"
                    ])
                }
              }
              guard !Task.isCancelled else { return }
              var targetList: [String] = []
              if let s = parsed["target"] as? String, !s.isEmpty {
                targetList.append(s)
              } else if let arr = parsed["target"] as? [Any] {
                targetList.append(contentsOf: arr.compactMap { $0 as? String })
              }
              if let arr = parsed["targets"] as? [Any] {
                targetList.append(contentsOf: arr.compactMap { $0 as? String })
              }
              let singleTarget = targetList.first ?? ""
              let extraTargets = targetList.count > 1 ? Array(targetList.dropFirst()) : []
              let opts = SceneEditOptions(
                target: singleTarget,
                replacementTarget: parsed["replacementTarget"] as? String,
                preserveTransform: jsonBool(parsed["preserveTransform"]) ?? true,
                preserveTargetName: jsonBool(parsed["preserveTargetName"]) ?? true,
                op: op,
                parent: parsed["parent"] as? String,
                transform: parseEditTransform(parsed["transform"] as? [String: Any]),
                copyMaterialFrom: parsed["copyMaterialFrom"] as? String,
                targets: extraTargets)
              var rc = try ed.previewNodeEdit(replacementGlb: replacement, options: opts)
              if jsonBool(parsed["autoAccept"]) == true && rc.applied {
                rc = try ed.acceptNodeEdit()
              }
              receipt = rc
            default:
              throw NSError(
                domain: "ThreeLiveEdit", code: 6,
                userInfo: [NSLocalizedDescriptionKey: "Unsupported edit op: \(opStr)"])
            }
            guard !Task.isCancelled else { return }
            self.emitEditResult(fallbackOp: opStr, receipt: receipt)
          } catch is CancellationError {
            return
          } catch {
            guard !Task.isCancelled else { return }
            self.emitEditResult(
              fallbackOp: opStr, receipt: nil, error: error.localizedDescription)
          }
        }
      }

      func installScene(
        entity loadedEntity: Entity,
        glbData: Data?,
        activeUrl: String,
        isInlineARActive: Bool,
        in arView: ARView,
        preserveEditor: Bool = false
      ) {
        clearScene(in: arView, preserveEditor: preserveEditor)
        lastGlbData = glbData
        let anchor = AnchorEntity(world: .zero)
        anchor.addChild(pivot)
        pivot.addChild(loadedEntity)
        arView.scene.addAnchor(anchor)
        // ARView hit-testing only sees entities with collision shapes.
        loadedEntity.generateCollisionShapes(recursive: true)
        if isAR && (arPlacement == nil || !preserveEditor) {
          startPlacement(of: loadedEntity, in: arView)
        }
        if !isAR && !preserveEditor {
          orbit = XROrbitCameraState()
          frame(loadedEntity)
        }

        if let glb = glbData,
          let live = XRLiveRealityKitSession(glbData: glb, root: loadedEntity)
        {
          if !isAR {
            if !preserveEditor {
              let sb = live.session.sceneBounds
              orbit.apply(resolvedCameraOptions(for: live))
              orbit.setBounds(center: sb.center, radius: sb.radius)
              syncIdealAspect(for: live)
            }
            #if os(iOS) && canImport(CoreImage)
              if #available(iOS 15.0, *) {
                live.installStudioLights(exposure: 1.0)
              } else {
                live.installStudioLights(exposure: Float(config.exposure))
              }
            #else
              live.installStudioLights(exposure: Float(config.exposure))
            #endif
          }
          live.capabilities = capabilities
          // Read the latest sink each time: updateUIView refreshes it per render.
          live.handsEnabled = config.handsEnabled && capabilities.sensors
          live.onInteractivityEvent = { [weak self] id, payload in
            self?.events.interactivityEvent(id, payload)
          }
          live.onGesture = { [weak self] ev in
            self?.events.gesture(ev.hand.rawValue, ev.gesture.rawValue, ev.confidence)
          }
          live.headPoseProvider = { [weak arView] in
            guard let arView = arView else { return nil }
            return XRPose(matrix: arView.cameraTransform.matrix)
          }
          live.installInputTargets()
          live.start()
          live.startUpdates(in: arView.scene)
          if isInlineARActive && capabilities.camera && !QuickLookHelper.isARPlacementSupported {
            live.setArSurfacePreviewEnabled(true)
          }
          self.live = live
          if !config.variantName.isEmpty {
            applyVariantIfNeeded(live: live)
          }

          let lc = LayersController(session: live.session)
          lc.onChange = { [weak self, weak live] infos in
            live?.applyPendingChanges()
            guard let self = self else { return }
            let items: [[String: Any]] = infos.map {
              ["name": $0.name, "visible": $0.visible, "meshCount": $0.meshCount]
            }
            self.events.layersChange(encodeJSONString(items, fallback: "[]"), self.config.soloLayer)
          }
          self.layers = lc

          let wt = WalkthroughController(session: live.session)
          wt.setBookmarks(live.session.cameraBookmarks)
          wt.applyAttributes(["navigation": "orbit"])
          self.walkthrough = wt

          if !preserveEditor {
            let expectedKey = self.loadedKey
            let ed = SceneEditor(baseGlb: glb)
            ed.onApplyModel = { [weak self, weak arView] updated in
              Task { @MainActor in
                guard let self = self, let arView = arView, self.loadedKey == expectedKey else {
                  return
                }
                guard let newEntity = try? await RealityKitHelper.loadEntity(fromGLB: updated)
                else { return }
                guard self.loadedKey == expectedKey else { return }
                self.installScene(
                  entity: newEntity, glbData: updated, activeUrl: activeUrl,
                  isInlineARActive: isInlineARActive, in: arView, preserveEditor: true)
              }
            }
            self.editor = ed
          }
          applyStudioConfig(live: live, prev: ThreeLiveConfig(), force: true)

          let features = XRSpatialRealityKitFeatures(
            live: live,
            baseURL: activeUrl.isEmpty ? nil : activeUrl,
            allowRemoteSplats: config.allowRemoteSplats && capabilities.remoteContent)
          features.capabilities = capabilities
          features.cameraTransformProvider = { [weak arView] in arView?.cameraTransform.matrix }
          let nodeLabel: (Int?) -> String = { [weak live] idx in
            guard let idx = idx, idx >= 0 else { return "" }
            return live?.session.nodeName(at: idx) ?? "node_\(idx)"
          }
          features.onHandlesChange = { [weak self] mesh, scale, yaw in
            self?.events.handlesChange(mesh, scale, yaw)
          }
          features.onPaintStroke = { [weak self] index, points, length in
            self?.events.paintStroke(index, points, length)
          }
          features.onMeasureComplete = { [weak self] start, end, dist, formatted in
            self?.events.measureComplete(start, end, dist, formatted)
          }
          features.onSnap = { [weak self] nodeIdx, socketIdx, pos, _, mode in
            self?.events.snap(nodeLabel(nodeIdx), nodeLabel(socketIdx), mode, pos)
          }
          features.onUnsnap = { [weak self] nodeIdx, socketIdx in
            self?.events.unsnap(nodeLabel(nodeIdx), nodeLabel(socketIdx))
          }
          features.onGazeDwell = { [weak self] nodeIdx, action, pt in
            self?.events.gazeDwell(nodeLabel(nodeIdx), action, pt)
          }
          features.onExplodeChange = { [weak self] factor, source in
            self?.events.explodeChange(factor, source)
          }
          features.onAnchorsRestored = { [weak self] count, source in
            self?.events.anchorsRestored(count, source)
          }
          features.onTeleport = { [weak self] _, to, yawDeg in
            self?.events.teleport(to, yawDeg)
          }
          features.onPeerJoin = { [weak self] peerId, name, color in
            self?.events.peerJoin(peerId, name, color)
          }
          features.onPeerLeave = { [weak self] peerId, name, color in
            self?.events.peerLeave(peerId, name, color)
          }
          features.onPeerSync = { [weak self] peerId, nodeId in
            self?.events.peerSync(peerId, nodeId)
          }
          features.onPeerRtcSignal = { [weak self] msg in
            if case .rtc(
              let peerId, let targetPeerId, let signalType, let sdp, let candidate, let sdpMid,
              let sdpMLineIndex) = msg
            {
              self?.events.peerRtcSignal(
                peerId, targetPeerId, signalType, sdp ?? "", candidate ?? "", sdpMid ?? "",
                sdpMLineIndex ?? -1)
            }
          }
          config.apply(to: features, capabilities: capabilities)
          syncTapeMeasureState()
          features.selectedNodeIndices =
            live.session.resolveSelectedNodeIndices(config.selectedMeshes)
          if !config.persistentAnchors.isEmpty && capabilities.storage {
            features.restorePersistedAnchors()
          }
          self.features = features
          attachSim(live: live, glb: glb)
          lastSceneCueNames = extractSceneCueNamesFromGLB(glb)
          var meta = extractSceneMetadataFromGLB(glb)
          if !preserveEditor {
            meta.cameraTarget = formatOrbitTarget()
            if !meta.threeLiveJson.isEmpty && meta.threeLiveJson != "{}",
              let data = meta.threeLiveJson.data(using: .utf8),
              let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            {
              lastSceneThreeLive = parsed
            } else {
              lastSceneThreeLive = nil
            }
            events.sceneLoaded(meta)
            if !config.editRevision.isEmpty && config.editRevision != appliedEditRevision {
              appliedEditRevision = config.editRevision
              triggerSceneEdit(rawPayload: config.editPayload, caps: capabilities)
            }
          }
          roboticsBridge?.attach(
            live: live,
            glb: glb,
            hasRoboticsPlugin: meta.hasRobotics,
            initialFramesVisible: config.roboticsFrames,
            capabilities: capabilities,
            initialRecording: config.roboticsRecording,
            store: registeredStore)
          animationBridge?.attach(
            live: live,
            glb: glb,
            autoplay: config.autoplay,
            animationName: config.animationName)
          // Like web, detections are located again for every loaded scene.
          updateDetections(force: true)
        }
      }

      func syncRegistration(
        store: StateStore?,
        viewId: String,
        isTrusted: Bool,
        isMcpGuest: Bool,
        onActivateAR: (@MainActor () -> Bool)?
      ) {
        self.isTrustedRoute = isTrusted
        self.isMcpGuestRoute = isMcpGuest
        self.onActivateAR = onActivateAR
        if registeredStore !== store || registeredViewId != viewId {
          if let prev = registeredStore {
            retractSpatialPanelHost(store: prev, viewId: registeredViewId ?? "")
            ThreeLiveViewRegistry.shared.unregister(self, for: prev)
          }
          registeredStore = store
          registeredViewId = viewId
          if let next = store {
            ThreeLiveViewRegistry.shared.register(self, viewId: viewId, for: next)
            announceSpatialPanelHost(store: next, viewId: viewId)
            if spatialDiscoverObserver == nil {
              let observer = SpatialDiscoverObserver(self)
              spatialDiscoverObserver = observer
              NotificationCenter.default.addObserver(
                observer,
                selector: #selector(SpatialDiscoverObserver.handleDiscover(_:)),
                name: Self.spatialHostDiscoverNotification,
                object: nil)
            }
          } else if let observer = spatialDiscoverObserver {
            NotificationCenter.default.removeObserver(observer)
            spatialDiscoverObserver = nil
          }
        }
      }

      private func fmtOrbitNum(_ v: Double) -> String {
        let rounded = (v * 10000.0).rounded() / 10000.0
        let clean = rounded == 0.0 ? 0.0 : rounded
        if clean == floor(clean) && abs(clean) < 1e9 {
          return String(Int64(clean))
        }
        var s = String(format: "%.4f", locale: Locale(identifier: "en_US_POSIX"), clean)
        while s.hasSuffix("0") { s.removeLast() }
        if s.hasSuffix(".") { s.removeLast() }
        return s
      }

      private func finiteDouble(_ v: Double, fallback: Double) -> Double {
        v.isFinite ? v : fallback
      }

      func readCameraJSON() throws -> String {
        let orbitStr: String
        let theta = Double(orbit.theta)
        let phi = Double(orbit.phi)
        let dist = Double(orbit.distance)
        if theta.isFinite && phi.isFinite && dist.isFinite {
          let thetaDeg =
            ((theta * 180.0 / .pi).truncatingRemainder(dividingBy: 360.0) + 360.0)
            .truncatingRemainder(dividingBy: 360.0)
          // `orbit.phi` is elevation in radians; camera-orbit expects polar angle from +Y.
          let phiDeg = 90.0 - phi * 180.0 / .pi
          orbitStr =
            "\(fmtOrbitNum(thetaDeg))deg \(fmtOrbitNum(phiDeg))deg \(fmtOrbitNum(dist))m"
        } else {
          orbitStr = "0deg 90deg 3m"
        }
        let target = formatOrbitTarget()
        let defaultFov = appliedNavMode != .orbit ? 70.0 : 30.0
        let rawFov: Double
        if appliedNavMode != .orbit {
          let stripped = config.walkFov.replacingOccurrences(of: "deg", with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
          rawFov = Double(stripped) ?? 70.0
        } else {
          rawFov = Double(orbit.fieldOfViewDeg)
        }
        var dict: [String: Any] = [
          "orbit": orbitStr,
          "target": target.isEmpty ? "0.0000m 0.0000m 0.0000m" : target,
          "fovDeg": finiteDouble(rawFov, fallback: defaultFov),
          "lensShift": finiteDouble(bookmarkLensShift ?? config.cameraLensShift, fallback: 0.0),
          "navigationMode": appliedNavMode.rawValue,
        ]
        if let wt = walkthrough, wt.mode != .orbit {
          let eye = wt.pose.eyePosition
          dict["walkPose"] = [
            "eyePosition": [
              finiteDouble(Double(eye.x), fallback: 0.0),
              finiteDouble(Double(eye.y), fallback: 0.0),
              finiteDouble(Double(eye.z), fallback: 0.0),
            ],
            "yawDeg": finiteDouble(Double(wt.pose.yawDeg), fallback: 0.0),
            "pitchDeg": finiteDouble(Double(wt.pose.pitchDeg), fallback: 0.0),
            "eyeHeight": finiteDouble(Double(wt.config.eyeHeight), fallback: 0.0),
          ] as [String: Any]
        }
        if let tl = lastSceneThreeLive {
          dict["sceneThreeLive"] = tl
        }
        return try encodeHostJSON(dict)
      }

      func getBoundsJSON(meshes: Set<String>?) throws -> String {
        guard let session = live?.session else {
          throw ThreeLiveHostError.message("No loaded scene bounds available")
        }
        var minX = Double.greatestFiniteMagnitude
        var minY = Double.greatestFiniteMagnitude
        var minZ = Double.greatestFiniteMagnitude
        var maxX = -Double.greatestFiniteMagnitude
        var maxY = -Double.greatestFiniteMagnitude
        var maxZ = -Double.greatestFiniteMagnitude
        var found = false
        for i in 0..<session.nodeCount {
          if let meshes {
            let nName = session.nodeName(at: i)
            let mName = session.meshName(forNode: i)
            if (nName == nil || !meshes.contains(nName!))
              && (mName == nil || !meshes.contains(mName!))
            {
              continue
            }
          } else if !session.isEffectivelyVisible(i) {
            continue
          }
          guard let local = session.localBounds(forNode: i) else { continue }
          let m = session.sceneMatrix(of: i)
          for mask in 0..<8 {
            let lx = (mask & 1) != 0 ? local.max.x : local.min.x
            let ly = (mask & 2) != 0 ? local.max.y : local.min.y
            let lz = (mask & 4) != 0 ? local.max.z : local.min.z
            let w = m * SIMD4<Float>(lx, ly, lz, 1.0)
            let wx = Double(w.x)
            let wy = Double(w.y)
            let wz = Double(w.z)
            if wx.isFinite && wy.isFinite && wz.isFinite {
              if wx < minX { minX = wx }
              if wy < minY { minY = wy }
              if wz < minZ { minZ = wz }
              if wx > maxX { maxX = wx }
              if wy > maxY { maxY = wy }
              if wz > maxZ { maxZ = wz }
              found = true
            }
          }
        }
        guard found else {
          throw ThreeLiveHostError.message(
            meshes != nil
              ? "No matching meshes found for getBounds"
              : "No loaded scene bounds available")
        }
        let sx = maxX - minX
        let sy = maxY - minY
        let sz = maxZ - minZ
        let cx = (minX + maxX) / 2.0
        let cy = (minY + maxY) / 2.0
        let cz = (minZ + maxZ) / 2.0
        let radius = (sx * sx + sy * sy + sz * sz).squareRoot() / 2.0
        guard sx.isFinite, sy.isFinite, sz.isFinite,
          cx.isFinite, cy.isFinite, cz.isFinite, radius.isFinite
        else {
          throw ThreeLiveHostError.message("Scene bounds overflow finite range")
        }
        return try encodeHostJSON([
          "min": [minX, minY, minZ],
          "max": [maxX, maxY, maxZ],
          "center": [cx, cy, cz],
          "size": [sx, sy, sz],
          "radius": radius,
        ])
      }

      func capturePhotoJSON(optionsJson: String, store: StateStore) async throws -> String {
        guard let arView else {
          throw ThreeLiveHostError.message("3D renderer is not ready")
        }
        return try await withCheckedThrowingContinuation { cont in
          self.triggerPhotoCapture(
            revStr: "0",
            rawOptions: optionsJson,
            in: arView,
            emitEvent: false,
            explicitStore: store
          ) { result in
            cont.resume(with: result)
          }
        }
      }

      func activateARJSON() throws -> String {
        guard capabilities.camera else {
          throw ThreeLiveHostError.message("SecurityError: Capability camera required for activateAR")
        }
        let activated = onActivateAR?() ?? false
        return try encodeHostJSON(["supported": activated, "activated": activated])
      }

      func currentGlbData() -> Data? {
        editor?.currentGlb ?? lastGlbData
      }

      func syncRoboticsConfig(store: StateStore?) {
        roboticsBridge?.syncConfig(
          framesVisible: config.roboticsFrames,
          recording: config.roboticsRecording,
          capabilities: capabilities,
          store: store ?? registeredStore)
        animationBridge?.syncConfig(
          autoplay: config.autoplay,
          animationName: config.animationName)
      }

      func roboticsOpJSON(
        rawArgsJson: String, fallbackArgs: [String: String], store: StateStore
      ) async throws -> String {
        guard let bridge = roboticsBridge else {
          return try encodeHostJSON(["ok": false, "supported": false, "ready": false])
        }
        let args: [String: Any]
        if !rawArgsJson.isEmpty,
          let data = rawArgsJson.data(using: .utf8),
          let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
          args = parsed
        } else {
          args = fallbackArgs
        }
        return try await bridge.handleOp(args: args, store: store)
      }

      func animationOpJSON(
        rawArgsJson: String, fallbackArgs: [String: String]
      ) throws -> String {
        guard let bridge = animationBridge else {
          let empty: [String: Any] = [
            "ok": false,
            "ready": false,
            "clips": [] as [[String: Any]],
            "activeIndex": -1,
            "activeName": "",
            "playing": false,
            "currentTimeSec": 0.0,
            "durationSec": 0.0,
            "speed": 1.0,
            "looping": true,
          ]
          return try encodeHostJSON(empty)
        }
        return try bridge.handleOp(rawArgsJson: rawArgsJson, fallbackArgs: fallbackArgs)
      }

      func triggerPhotoCapture(
        revStr: String,
        rawOptions: String,
        in arView: ARView,
        emitEvent: Bool = true,
        explicitStore: StateStore? = nil,
        completion: (@Sendable (Result<String, Error>) -> Void)? = nil
      ) {
        let rev = Int(Double(revStr) ?? 0)
        var scale: Double = 2.0
        var maxDim: Int = 2048
        if let data = rawOptions.data(using: .utf8),
          let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
          if let s = jsonDouble(parsed["scale"]), s > 0 { scale = s }
          if let m = jsonInt(parsed["maxDimension"]), m > 0 { maxDim = m }
        }
        let defaultFov = appliedNavMode != .orbit ? 70.0 : 30.0
        let rawFov: Double
        if appliedNavMode != .orbit {
          let stripped = config.walkFov.replacingOccurrences(of: "deg", with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
          rawFov = Double(stripped) ?? 70.0
        } else {
          rawFov = Double(orbit.fieldOfViewDeg)
        }
        let fovDeg = finiteDouble(rawFov, fallback: defaultFov)
        let hidden = Set(
          config.hiddenLayers.split(separator: ",").map {
            String($0).trimmingCharacters(in: .whitespacesAndNewlines)
          }.filter { !$0.isEmpty })
        let cues = hidden.isEmpty ? lastSceneCueNames : lastSceneCueNames.filter { !hidden.contains($0) }
        let cuesJson = encodeJSONString(cues, fallback: "[]")
        let walkPoseJson: String
        if let wt = walkthrough, wt.mode != .orbit {
          let eye = wt.pose.eyePosition
          let dict: [String: Any] = [
            "eyePosition": [
              finiteDouble(Double(eye.x), fallback: 0.0),
              finiteDouble(Double(eye.y), fallback: 0.0),
              finiteDouble(Double(eye.z), fallback: 0.0),
            ],
            "yawDeg": finiteDouble(Double(wt.pose.yawDeg), fallback: 0.0),
            "pitchDeg": finiteDouble(Double(wt.pose.pitchDeg), fallback: 0.0),
            "eyeHeight": finiteDouble(Double(wt.config.eyeHeight), fallback: 0.0),
          ]
          walkPoseJson = encodeJSONString(dict, fallback: "")
        } else {
          walkPoseJson = ""
        }
        let blobStore: StateStore?
        if let explicitStore {
          blobStore = explicitStore
        } else if isTrustedRoute, !isMcpGuestRoute, let reg = registeredStore {
          let trust = RouteTrustRegistry.shared.trust(for: reg)
          blobStore = (trust.isTrusted && trust.sessionOrigin == nil) ? reg : nil
        } else {
          blobStore = nil
        }
        let source = ARViewFrameSource(arView: arView) { [weak self] in
          self?.effectiveFieldOfViewDeg() ?? 30
        }
        // Non-AR 3D viewport capture does not access the hardware camera feed.
        source.capabilities =
          isAR ? capabilities : ThreeLiveCapabilities(camera: true)
        photoFrameSource = source
        let opts = XRCapturePhotoOptions(
          scale: scale, maxDimension: maxDim, format: .png)
        source.capturePhoto(options: opts) { [weak self] captured in
          Task { @MainActor in
            guard let self = self else {
              completion?(.failure(ThreeLiveHostError.message("3D view was unmounted")))
              return
            }
            self.photoFrameSource = nil
            guard let captured = captured, !captured.data.isEmpty else {
              if emitEvent {
                self.events.photoCaptured(
                  ThreeLivePhotoCaptureResult(
                    revision: rev, filePath: "", width: 0, height: 0, fovDeg: fovDeg,
                    visibleNamesJson: cuesJson, error: "Photo capture unavailable",
                    walkPoseJson: walkPoseJson, blobId: ""))
              }
              completion?(.failure(ThreeLiveHostError.message("Photo capture unavailable")))
              return
            }
            var blobHandle: BlobHandle? = nil
            var blobError: Error? = nil
            if let blobStore {
              do {
                blobHandle = try AetherBlobRegistry.shared.register(
                  store: blobStore,
                  data: captured.data,
                  mimeType: "image/png",
                  name: "photo.png",
                  owner: BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: nil))
              } catch {
                blobError = error
              }
            }
            if emitEvent {
              do {
                let dir = FileManager.default.temporaryDirectory
                  .appendingPathComponent("studio_photos", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let stamp = Int64(Date().timeIntervalSince1970 * 1000.0)
                let url = dir.appendingPathComponent("photo_\(stamp)_\(rev).png")
                try captured.data.write(to: url, options: .atomic)
                self.events.photoCaptured(
                  ThreeLivePhotoCaptureResult(
                    revision: rev, filePath: url.path, width: captured.width, height: captured.height,
                    fovDeg: fovDeg, visibleNamesJson: cuesJson, error: "",
                    walkPoseJson: walkPoseJson, blobId: blobHandle?.blobId ?? ""))
              } catch {
                self.events.photoCaptured(
                  ThreeLivePhotoCaptureResult(
                    revision: rev, filePath: "", width: 0, height: 0, fovDeg: fovDeg,
                    visibleNamesJson: cuesJson, error: error.localizedDescription,
                    walkPoseJson: walkPoseJson, blobId: blobHandle?.blobId ?? ""))
              }
            }
            if let completion {
              if let blobHandle {
                var out: [String: Any] = [
                  "blobId": blobHandle.blobId,
                  "mimeType": blobHandle.mimeType,
                  "byteLength": blobHandle.byteLength,
                  "width": captured.width,
                  "height": captured.height,
                  "fovDeg": fovDeg,
                  "visibleNames": cues,
                ]
                if !walkPoseJson.isEmpty,
                  let wpData = walkPoseJson.data(using: .utf8),
                  let wpObj = try? JSONSerialization.jsonObject(with: wpData) as? [String: Any]
                {
                  out["walkPose"] = wpObj
                } else {
                  out["walkPose"] = NSNull()
                }
                completion(Result { try encodeHostJSON(out) })
              } else {
                completion(
                  .failure(
                    blobError
                      ?? ThreeLiveHostError.message("Failed to register captured photo blob")))
              }
            }
          }
        }
      }
    }

    public func makeCoordinator() -> Coordinator {
      Coordinator(events: events)
    }

    public func makeUIView(context: Context) -> ARView {
      // Non-AR mode (and Simulator fallback) renders through the coordinator's orbit camera;
      // device AR mode uses the hardware camera feed when `camera` capability is granted.
      let useCameraAR =
        isInlineARActive && capabilities.camera && QuickLookHelper.isARPlacementSupported
      let arView = ARView(
        frame: .zero, cameraMode: useCameraAR ? .ar : .nonAR,
        automaticallyConfigureSession: !useCameraAR)
      arView.environment.background =
        useCameraAR ? .cameraFeed() : .color(config.backgroundColor ?? .black)
      if !useCameraAR {
        XRLiveRealityKitSession.configureStudioEnvironment(of: arView)
      }
      let coordinator = context.coordinator
      coordinator.arView = arView
      coordinator.isAR = useCameraAR
      coordinator.config = config
      coordinator.capabilities = capabilities
      coordinator.simController = sim
      coordinator.syncRegistration(
        store: stateStore,
        viewId: config.id,
        isTrusted: isTrusted,
        isMcpGuest: isMcpGuest,
        onActivateAR: onActivateAR)
      if !useCameraAR { arView.scene.addAnchor(coordinator.cameraAnchor) }
      let tap = UITapGestureRecognizer(
        target: coordinator, action: #selector(Coordinator.handleTap(_:)))
      let onPan = #selector(Coordinator.handlePan(_:))
      let pan: UIPanGestureRecognizer =
        useCameraAR
        ? XRArDragGestureRecognizer(target: coordinator, action: onPan)
        : UIPanGestureRecognizer(target: coordinator, action: onPan)
      let pinch = UIPinchGestureRecognizer(
        target: coordinator, action: #selector(Coordinator.handlePinch(_:)))
      let hold = UILongPressGestureRecognizer(
        target: coordinator, action: #selector(Coordinator.handleLongPress(_:)))
      pan.maximumNumberOfTouches = 1
      pan.delegate = coordinator
      pinch.delegate = coordinator
      for g in [tap, pan, pinch, hold] as [UIGestureRecognizer] { arView.addGestureRecognizer(g) }
      if useCameraAR {
        let twist = UIRotationGestureRecognizer(
          target: coordinator, action: #selector(Coordinator.handleTwist(_:)))
        twist.delegate = coordinator
        arView.addGestureRecognizer(twist)
      }
      coordinator.startUpdates(in: arView)
      coordinator.syncOnDeviceDetection()
      loadSceneIfNeeded(arView, coordinator: coordinator)
      return arView
    }

    public func updateUIView(_ arView: ARView, context: Context) {
      let coordinator = context.coordinator
      coordinator.events = events
      let useCameraAR =
        isInlineARActive && capabilities.camera && QuickLookHelper.isARPlacementSupported
      let prev = coordinator.config
      let cameraChanged = prev.cameraOptions != config.cameraOptions
      if !useCameraAR, prev.backgroundColor != config.backgroundColor {
        arView.environment.background = .color(config.backgroundColor ?? .black)
      }
      let previousResetKey = prev.scenarioResetKey
      let resetCamera =
        !config.cameraResetKey.isEmpty && config.cameraResetKey != coordinator.appliedCameraResetKey
      let clearMeasure =
        !config.measureClearRevision.isEmpty
        && config.measureClearRevision != "0"
        && config.measureClearRevision != coordinator.appliedMeasureClearRevision
      let runEdit =
        !config.editRevision.isEmpty && config.editRevision != coordinator.appliedEditRevision
      let runPhoto =
        !config.photoCaptureRevision.isEmpty
        && config.photoCaptureRevision != "0"
        && config.photoCaptureRevision != coordinator.appliedPhotoCaptureRevision
      coordinator.config = config
      coordinator.capabilities = capabilities
      coordinator.simController = sim
      coordinator.syncRegistration(
        store: stateStore,
        viewId: config.id,
        isTrusted: isTrusted,
        isMcpGuest: isMcpGuest,
        onActivateAR: onActivateAR)
      coordinator.updateSim(previousResetKey: previousResetKey)
      coordinator.live?.capabilities = capabilities
      coordinator.live?.handsEnabled = config.handsEnabled && capabilities.sensors
      coordinator.live?.setArSurfacePreviewEnabled(
        isInlineARActive && capabilities.camera && !useCameraAR)
      if let live = coordinator.live {
        coordinator.applyVariantIfNeeded(live: live)
      }
      if let features = coordinator.features {
        config.apply(to: features, capabilities: capabilities)
        coordinator.syncTapeMeasureState()
        if clearMeasure {
          coordinator.appliedMeasureClearRevision = config.measureClearRevision
          coordinator.tapePendingStart = nil
          features.clearMeasurements()
        }
        features.selectedNodeIndices =
          coordinator.live?.session.resolveSelectedNodeIndices(config.selectedMeshes) ?? []
      }
      coordinator.syncOnDeviceDetection()
      // Run loadSceneIfNeeded before applying camera changes so that when the
      // scene source changes, the previous scene is immediately blanked instead
      // of snapping to the new camera pose first.
      let sceneSwitched = loadSceneIfNeeded(arView, coordinator: coordinator)
      if !sceneSwitched {
        if resetCamera {
          coordinator.appliedCameraResetKey = config.cameraResetKey
          if !useCameraAR {
            coordinator.orbit = XROrbitCameraState()
            coordinator.orbit.apply(coordinator.resolvedCameraOptions())
            if let sb = coordinator.live?.session.sceneBounds {
              coordinator.orbit.setBounds(center: sb.center, radius: sb.radius)
              coordinator.syncIdealAspect()
            }
          }
        } else if cameraChanged {
          coordinator.orbit.apply(coordinator.resolvedCameraOptions())
          coordinator.syncIdealAspect()
        }
        if let live = coordinator.live {
          coordinator.applyStudioConfig(live: live, prev: prev, force: false)
        }
        coordinator.syncRoboticsConfig(store: stateStore)
        if runEdit {
          coordinator.appliedEditRevision = config.editRevision
          coordinator.triggerSceneEdit(rawPayload: config.editPayload, caps: capabilities)
        }
        if runPhoto {
          coordinator.appliedPhotoCaptureRevision = config.photoCaptureRevision
          coordinator.triggerPhotoCapture(
            revStr: config.photoCaptureRevision,
            rawOptions: config.photoCaptureOptions,
            in: arView)
        }
      }
      coordinator.updateDetections()
    }

    public static func dismantleUIView(_ arView: ARView, coordinator: Coordinator) {
      coordinator.unregisterFromRegistry()
      Task { @MainActor in
        coordinator.stop()
      }
    }

    /// Loads the scene once per source (SwiftUI calls `updateUIView` often).
    /// Returns `true` when a new scene load was initiated and the viewport was blanked.
    @MainActor
    @discardableResult
    private func loadSceneIfNeeded(_ arView: ARView, coordinator: Coordinator) -> Bool {
      let code = config.code
      let activeUrl =
        !config.iosSrc.isEmpty
        ? config.iosSrc
        : (!config.sceneSrc.isEmpty ? config.sceneSrc : config.src)
      let key =
        (code.isEmpty ? "url:\(activeUrl)" : "code:\(code.hashValue)")
        + "|caps:\(capabilities.scripts):\(capabilities.remoteContent):\(capabilities.network)"
      guard coordinator.loadedKey != key else { return false }
      coordinator.loadedKey = key
      coordinator.loadTask?.cancel()

      // Immediately blank the 3D viewport before compiling or downloading the new scene
      // so the previous scene never jumps or remains visible during scene switches.
      coordinator.clearScene(in: arView, preserveEditor: false)

      let activeCaps = capabilities
      let inlineAR = isInlineARActive
      coordinator.loadTask = Task { @MainActor in
        // Keep the GLB bytes when available so behaviors and XR traits can run.
        var glbData: Data?
        var errorMessage: String?
        var errorStage = "load"
        let entity: Entity?
        if !code.isEmpty {
          errorStage = "script"
          if !activeCaps.check(.scripts, feature: "code") {
            errorMessage = "Capability scripts required for code"
          } else {
            do {
              glbData = try await ThreeCompiler.compileGLB(code, capabilities: activeCaps)
            } catch {
              errorMessage = error.localizedDescription
            }
          }
          if let glb = glbData {
            do {
              entity = try await RealityKitHelper.loadEntity(fromGLB: glb)
            } catch {
              errorStage = "load"
              errorMessage = error.localizedDescription
              entity = nil
            }
          } else {
            if errorMessage == nil { errorMessage = "Script compilation failed" }
            entity = nil
          }
        } else if !activeUrl.isEmpty {
          if let data = await loadSceneData(from: activeUrl, capabilities: activeCaps) {
            do {
              if activeUrl.lowercased().hasSuffix(".usdz") {
                entity = try await RealityKitHelper.loadEntity(fromUSDZ: data)
              } else {
                glbData = data
                entity = try await RealityKitHelper.loadEntity(fromGLB: data)
              }
            } catch {
              errorMessage = error.localizedDescription
              entity = nil
            }
          } else {
            errorMessage = "Failed to load scene"
            entity = nil
          }
        } else {
          entity = nil
        }
        guard !Task.isCancelled else {
          if coordinator.loadedKey == key { coordinator.loadedKey = nil }
          return
        }
        guard let loadedEntity = entity else {
          // Keep `loadedKey` pinned to `key` on failure (matching Android's
          // `LaunchedEffect` and Web's `lastCode` guard) so an `onError` state
          // update or unrelated SwiftUI redraw does not re-run the same failing
          // compile/fetch. Callers retry explicitly by changing `code`, `src`,
          // or `capabilities` (e.g. toggling `code` through `""`).
          if let msg = errorMessage {
            coordinator.events.sceneError(
              msg.isEmpty ? "Failed to load scene" : msg, errorStage)
          }
          return
        }

        coordinator.installScene(
          entity: loadedEntity, glbData: glbData, activeUrl: activeUrl,
          isInlineARActive: inlineAR, in: arView, preserveEditor: false)
      }
      return true
    }
  }

  /// Fetches the bytes of a scene asset without blocking the calling thread. `http(s)` sources and
  /// server-relative paths are resolved against `RuntimeEnv.shared.baseURL` and fetched
  /// with `URLSession`; `file:` URLs are read on a background task.
  private func loadSceneData(
    from source: String,
    capabilities: ThreeLiveCapabilities = .all
  ) async -> Data? {
    let trimmed = source.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return nil }

    let isLocalBundledPath =
      (trimmed.hasPrefix("/") && !trimmed.hasPrefix("//"))
      || ThreeLiveCapabilities.isNonNetworkURL(trimmed)
    if !isLocalBundledPath && (trimmed.contains("://") || trimmed.hasPrefix("//")) {
      guard capabilities.check(.remoteContent, feature: "src", url: trimmed) else {
        return nil
      }
    }

    if let remote = RuntimeEnv.shared.resolve(trimmed) {
      guard let result = try? await URLSession.shared.data(from: remote) else {
        return nil
      }
      if let http = result.1 as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
        return nil
      }
      return result.0
    }

    if let url = URL(string: trimmed), url.isFileURL {
      return await Task.detached(priority: .userInitiated) { try? Data(contentsOf: url) }.value
    }
    return nil
  }

  private func clip(_ s: String) -> String { String(s.prefix(4096)) }

  private struct ThreeLiveContainerView: View {
    let config: ThreeLiveConfig
    let scope: NativeViewScope
    let capabilities: ThreeLiveCapabilities
    @State private var isInlineARActive: Bool = false
    @StateObject private var sim = ThreeLiveSimController()

    private var eventSink: ThreeLiveEventSink {
      ThreeLiveEventSink(
        meshClick: { index, name, hitX, hitY, hitZ, hitNX, hitNY, hitNZ in
          scope.dispatch(
            "onMeshClick",
            [
              ("mesh", .string(clip(name))),
              ("nodeIndex", .number(Double(index))),
              ("hitX", .number(Double(hitX))),
              ("hitY", .number(Double(hitY))),
              ("hitZ", .number(Double(hitZ))),
              ("hitNX", .number(Double(hitNX))),
              ("hitNY", .number(Double(hitNY))),
              ("hitNZ", .number(Double(hitNZ))),
            ])
        },
        sceneLoaded: { meta in
          scope.dispatch(
            "onSceneLoaded",
            [
              ("hasWalkable", .bool(meta.hasWalkable)),
              ("hasBookmarks", .bool(meta.hasBookmarks)),
              ("bookmarkNamesJson", .string(clip(meta.bookmarkNamesJson))),
              ("hasSolar", .bool(meta.hasSolar)),
              ("solarMetaJson", .string(clip(meta.solarMetaJson))),
              ("layerNamesJson", .string(clip(meta.layerNamesJson))),
              ("meshCount", .number(Double(meta.meshCount))),
              ("triCount", .number(Double(meta.triCount))),
              ("cameraTarget", .string(meta.cameraTarget)),
              ("threeLiveJson", .string(clip(meta.threeLiveJson))),
              ("detectedPluginsJson", .string(meta.detectedPluginsJson)),
            ])
        },
        sceneError: { message, stage in
          scope.dispatch(
            "onError",
            [
              ("message", .string(clip(message))),
              ("stage", .string(clip(stage))),
            ])
        },
        navigationChange: { mode, flying in
          scope.dispatch(
            "onNavigationChange",
            [("mode", .string(clip(mode))), ("flying", .bool(flying))])
        },
        bookmarkChange: { index, name, lensShift in
          scope.dispatch(
            "onBookmarkChange",
            [
              ("index", .number(Double(index))),
              ("name", .string(clip(name))),
              ("lensShift", .number(lensShift)),
            ])
        },
        layersChange: { layersJson, solo in
          scope.dispatch(
            "onLayersChange",
            [("layersJson", .string(clip(layersJson))), ("solo", .string(clip(solo)))])
        },
        arStatus: { status in scope.dispatch("onArStatus", [("status", .string(status))]) },
        editResult: { r in
          scope.dispatch(
            "onEditResult",
            [
              ("revision", .number(Double(r.revision))),
              ("op", .string(clip(r.op))),
              ("status", .string(clip(r.status))),
              ("applied", .bool(r.applied)),
              ("undoDepth", .number(Double(r.undoDepth))),
              ("reclaimedBytes", .number(Double(r.reclaimedBytes))),
              ("error", .string(clip(r.error))),
              ("warningsJson", .string(clip(r.warningsJson))),
            ])
        },
        photoCaptured: { p in
          scope.dispatch(
            "onPhotoCaptured",
            [
              ("revision", .number(Double(p.revision))),
              ("filePath", .string(clip(p.filePath))),
              ("blobId", .string(clip(p.blobId))),
              ("width", .number(Double(p.width))),
              ("height", .number(Double(p.height))),
              ("fovDeg", .number(p.fovDeg)),
              ("visibleNamesJson", .string(clip(p.visibleNamesJson))),
              ("walkPoseJson", .string(clip(p.walkPoseJson))),
              ("error", .string(clip(p.error))),
            ])
        },
            interactivityEvent: { id, payload in
              scope.dispatch(
                "onInteractivityEvent",
                [("event", .string(clip(id))), ("payload", .string(clip(payload)))])
            },
            cameraChange: { c, target in
              scope.dispatch(
                "onCameraChange",
                [
                  ("orbit", .string(c.orbit)), ("theta", .number(Double(c.theta))),
                  ("phi", .number(Double(c.phi))), ("distance", .number(c.distance)),
                  ("zoom", .number(c.zoom)), ("target", .string(target)),
                ])
            },
            walkPitchChange: { pitchDeg in
              scope.dispatch(
                "onCameraChange",
                [
                  ("orbit", .string("")), ("theta", .number(0)),
                  ("phi", .number(90.0 - pitchDeg)), ("distance", .number(0)),
                  ("zoom", .number(0)), ("target", .string("")),
                  ("pitchDeg", .number(pitchDeg)),
                ])
            },
            handlesChange: { mesh, scale, yaw in
              scope.dispatch(
                "onHandlesChange",
                [
                  ("mesh", .string(clip(mesh))), ("scale", .number(Double(scale))),
                  ("yawDeg", .number(Double(yaw))),
                ])
            },
            paintStroke: { index, points, length in
              scope.dispatch(
                "onPaintStroke",
                [
                  ("index", .number(Double(index))), ("points", .number(Double(points))),
                  ("lengthMeters", .number(Double(length))),
                ])
            },
            holdToAsk: { mesh, transcript, prompt in
              scope.dispatch(
                "onHoldToAsk",
                [
                  ("mesh", .string(clip(mesh))), ("transcript", .string(clip(transcript))),
                  ("prompt", .string(clip(prompt))),
                ])
            },
            transcript: { ev in
              scope.dispatch(
                "onTranscript",
                [
                  ("speaker", .string(ev.speaker.rawValue)), ("text", .string(clip(ev.text))),
                  ("isFinal", .bool(ev.isFinal)),
                ])
            },
            objectDetected: { label, x, y, z in
              scope.dispatch(
                "onObjectDetected",
                [
                  ("label", .string(clip(label))), ("x", .number(Double(x))),
                  ("y", .number(Double(y))),
                  ("z", .number(Double(z))),
                ])
            },
            gesture: { hand, gesture, confidence in
              scope.dispatch(
                "onGesture",
                [
                  ("hand", .string(clip(hand))), ("gesture", .string(clip(gesture))),
                  ("confidence", .number(confidence)),
                ])
            },
            measureStart: { pt in
              scope.dispatch(
                "onMeasureStart",
                [
                  ("x", .number(Double(pt.x))),
                  ("y", .number(Double(pt.y))),
                  ("z", .number(Double(pt.z))),
                ])
            },
            measureComplete: { start, end, dist, formatted in
              scope.dispatch(
                "onMeasureComplete",
                [
                  ("distanceMeters", .number(Double(dist))),
                  ("formatted", .string(clip(formatted))),
                  ("startX", .number(Double(start.x))),
                  ("startY", .number(Double(start.y))),
                  ("startZ", .number(Double(start.z))),
                  ("endX", .number(Double(end.x))),
                  ("endY", .number(Double(end.y))),
                  ("endZ", .number(Double(end.z))),
                ])
            },
            snap: { node, socket, mode, pos in
              scope.dispatch(
                "onSnap",
                [
                  ("node", .string(clip(node))),
                  ("socket", .string(clip(socket))),
                  ("mode", .string(clip(mode))),
                  ("x", .number(Double(pos.x))),
                  ("y", .number(Double(pos.y))),
                  ("z", .number(Double(pos.z))),
                ])
            },
            unsnap: { node, socket in
              scope.dispatch(
                "onUnsnap",
                [("node", .string(clip(node))), ("socket", .string(clip(socket)))])
            },
            gazeDwell: { node, action, pt in
              scope.dispatch(
                "onGazeDwell",
                [
                  ("node", .string(clip(node))),
                  ("action", .string(clip(action))),
                  ("x", .number(Double(pt.x))),
                  ("y", .number(Double(pt.y))),
                  ("z", .number(Double(pt.z))),
                ])
            },
            explodeChange: { factor, source in
              scope.dispatch(
                "onExplodeChange",
                [("factor", .number(Double(factor))), ("source", .string(clip(source)))])
            },
            anchorsRestored: { count, source in
              scope.dispatch(
                "onAnchorsRestored",
                [("count", .number(Double(count))), ("source", .string(clip(source)))])
            },
            teleport: { to, yawDeg in
              scope.dispatch(
                "onTeleport",
                [
                  ("x", .number(Double(to.x))),
                  ("y", .number(Double(to.y))),
                  ("z", .number(Double(to.z))),
                  ("yawDeg", .number(Double(yawDeg))),
                ])
            },
            peerJoin: { peerId, name, color in
              scope.dispatch(
                "onPeerJoin",
                [
                  ("peerId", .string(clip(peerId))),
                  ("name", .string(clip(name))),
                  ("color", .string(clip(color))),
                ])
            },
            peerLeave: { peerId, name, color in
              scope.dispatch(
                "onPeerLeave",
                [
                  ("peerId", .string(clip(peerId))),
                  ("name", .string(clip(name))),
                  ("color", .string(clip(color))),
                ])
            },
            peerSync: { peerId, nodeId in
              scope.dispatch(
                "onPeerSync",
                [("peerId", .string(clip(peerId))), ("nodeId", .string(clip(nodeId)))])
            },
            variantApplied: { variantName in
              scope.dispatch(
                "onVariantApplied",
                [("variantName", .string(clip(variantName)))])
            },
            peerRtcSignal: {
              peerId, targetPeerId, signalType, sdp, candidate, sdpMid, sdpMLineIndex in
              scope.dispatch(
                "onPeerRtcSignal",
                [
                  ("peerId", .string(clip(peerId))),
                  ("targetPeerId", .string(clip(targetPeerId))),
                  ("signalType", .string(clip(signalType))),
                  ("sdp", .string(clip(sdp))),
                  ("candidate", .string(clip(candidate))),
                  ("sdpMid", .string(clip(sdpMid))),
                  ("sdpMLineIndex", .number(Double(sdpMLineIndex))),
                ])
            },
            simEvent: { name, fields in scope.dispatch(name, fields) },
            roboticsState: { payload in
              scope.dispatch(
                "onRoboticsState",
                [
                  ("ready", .bool((payload["ready"] as? Bool) ?? false)),
                  ("robotIdsJson", .string(payload["robotIdsJson"] as? String ?? "[]")),
                  ("jointsJson", .string(payload["jointsJson"] as? String ?? "[]")),
                  ("framesJson", .string(payload["framesJson"] as? String ?? "[]")),
                  ("selectedLinkJson", .string(payload["selectedLinkJson"] as? String ?? "null")),
                  ("replayStateJson", .string(payload["replayStateJson"] as? String ?? "null")),
                ])
            },
            roboticsReplayTick: { payload in
              scope.dispatch(
                "onRoboticsReplayTick",
                [
                  ("currentTimeNs", .number((payload["currentTimeNs"] as? Double) ?? 0)),
                  ("durationNs", .number((payload["durationNs"] as? Double) ?? 0)),
                  ("playing", .bool((payload["playing"] as? Bool) ?? false)),
                  ("speed", .number((payload["speed"] as? Double) ?? 1)),
                  ("looping", .bool((payload["looping"] as? Bool) ?? false)),
                  ("overallStatus", .string(clip(payload["overallStatus"] as? String ?? "valid"))),
                  ("activeGapJson", .string(payload["activeGapJson"] as? String ?? "null")),
                  ("eePoseJson", .string(payload["eePoseJson"] as? String ?? "null")),
                ])
            },
            animationTick: { payload in
              scope.dispatch(
                "onAnimationTick",
                [
                  ("activeIndex", .number(Double((payload["activeIndex"] as? Int) ?? -1))),
                  ("activeName", .string(clip(payload["activeName"] as? String ?? ""))),
                  ("currentTimeSec", .number((payload["currentTimeSec"] as? Double) ?? 0)),
                  ("durationSec", .number((payload["durationSec"] as? Double) ?? 0)),
                  ("playing", .bool((payload["playing"] as? Bool) ?? false)),
                  ("speed", .number((payload["speed"] as? Double) ?? 1)),
                  ("looping", .bool((payload["looping"] as? Bool) ?? true)),
                ])
            }
          )
    }

    var body: some View {
      ZStack(alignment: .bottomTrailing) {
        ThreeLiveRepresentable(
          config: config,
          capabilities: capabilities,
          isInlineARActive: isInlineARActive,
          events: eventSink,
          sim: sim,
          stateStore: scope.stateStore,
          isTrusted: scope.isTrusted,
          isMcpGuest: scope.isMcpGuest,
          onActivateAR: { handleARLaunch(allowToggleOff: false) }
        )
        // Rebuild the ARView when switching camera modes on a device with AR placement support.
        .id(isInlineARActive && capabilities.camera && QuickLookHelper.isARPlacementSupported)

        // Declarative Aether overlay children (live in both 3D mode AND inline AR mode)
        scope.fallback()

        ThreeLiveSimOverlay(config: config, sim: sim)

        // Built-in AR Launch Button when ar="true" and `camera` capability is granted.
        if config.ar && config.arButton && capabilities.camera {
          Button(action: { _ = handleARLaunch() }) {
            HStack(spacing: 6) {
              Image(systemName: isInlineARActive ? "xmark.circle.fill" : "arkit")
              Text(isInlineARActive ? "Exit AR" : "View in AR")
                .font(.system(size: 13, weight: .semibold))
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(Color.black.opacity(0.82))
            .foregroundColor(.white)
            .clipShape(Capsule())
            .shadow(radius: 6)
          }
          .padding(16)
        }
      }
      .onChange(of: config.arKey) { _, _ in
        if config.ar { handleARLaunch() }
      }
    }

    @discardableResult
    private func handleARLaunch(allowToggleOff: Bool = true) -> Bool {
      if config.prefersQuickLookModal
        && QuickLookHelper.isARPlacementSupported
        && capabilities.check(.externalHandoff, feature: "QuickLook")
      {
        // Option A: Launch external Apple AR Quick Look system modal (QLPreviewController)
        guard
          let rootVC = UIApplication.shared.connectedScenes
            .compactMap({ $0 as? UIWindowScene })
            .flatMap({ $0.windows })
            .first(where: { $0.isKeyWindow })?.rootViewController
        else { return false }

        let code = config.code
        let targetUrlString = !config.iosSrc.isEmpty ? config.iosSrc : config.sceneSrc
        let activeCaps = capabilities
        Task { @MainActor in
          if !code.isEmpty {
            guard activeCaps.check(.scripts, feature: "code") else { return }
            try? await QuickLookHelper.presentAR(from: rootVC, script: code)
          } else if let data = await loadSceneData(from: targetUrlString, capabilities: activeCaps)
          {
            try? await QuickLookHelper.presentAR(from: rootVC, usdzData: data)
          }
        }
        return true
      } else if capabilities.check(.camera, feature: "ar") {
        // Option B: Enter (or toggle, when invoked from the built-in button) in-app RealityKit AR.
        isInlineARActive = allowToggleOff ? !isInlineARActive : true
        return true
      }
      return false
    }
  }

  /// On-screen joystick, jump / fire buttons and the score HUD for `xr-live-sim` scenes.
  private struct ThreeLiveSimOverlay: View {
    let config: ThreeLiveConfig
    @ObservedObject var sim: ThreeLiveSimController
    @State private var knob = CGSize.zero
    private let radius: CGFloat = 56

    private var showStick: Bool {
      let joy = config.touchJoystick.trimmingCharacters(in: .whitespaces).lowercased()
      return sim.hasCharacter && joy != "none"
    }

    var body: some View {
      ZStack {
        if !sim.hud.isEmpty {
          Text(sim.hud)
            .font(.system(size: 14, weight: .semibold))
            .foregroundColor(.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(Color(red: 0.06, green: 0.09, blue: 0.16).opacity(0.6))
            .clipShape(Capsule())
            .padding(12)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .allowsHitTesting(false)
        }
        if showStick {
          stick
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
          VStack(spacing: 12) {
            if sim.canFire { button("●", label: "Fire") { sim.fire() } }
            button("▲", label: "Jump") { sim.jump() }
          }
          .padding(24)
          // Clear the built-in AR button in the same corner.
          .padding(.bottom, config.ar ? 56 : 0)
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
      }
    }

    private var stick: some View {
      ZStack {
        Circle()
          .fill(Color(red: 0.06, green: 0.09, blue: 0.16).opacity(0.35))
          .overlay(Circle().stroke(Color.white.opacity(0.5), lineWidth: 2))
          .frame(width: radius * 2, height: radius * 2)
        Circle()
          .fill(Color.white.opacity(0.75))
          .frame(width: 48, height: 48)
          .offset(knob)
      }
      .contentShape(Circle())
      .gesture(
        DragGesture(minimumDistance: 0)
          .onChanged { v in
            var dx = v.location.x - radius
            var dy = v.location.y - radius
            let len = (dx * dx + dy * dy).squareRoot()
            if len > radius {
              dx *= radius / len
              dy *= radius / len
            }
            knob = CGSize(width: dx, height: dy)
            sim.moveX = Double(dx / radius)
            sim.moveZ = Double(-dy / radius)
          }
          .onEnded { _ in
            knob = .zero
            sim.moveX = 0
            sim.moveZ = 0
          }
      )
      .onDisappear {
        sim.moveX = 0
        sim.moveZ = 0
      }
      .accessibilityLabel("Movement joystick")
    }

    private func button(_ glyph: String, label: String, action: @escaping () -> Void) -> some View {
      Text(glyph)
        .font(.system(size: 22, weight: .semibold))
        .foregroundColor(.white)
        .frame(width: 64, height: 64)
        .background(Color(red: 0.06, green: 0.09, blue: 0.16).opacity(0.45))
        .overlay(Circle().stroke(Color.white.opacity(0.6), lineWidth: 2))
        .clipShape(Circle())
        .contentShape(Circle())
        .onTapGesture(perform: action)
        .accessibilityLabel(label)
        .accessibilityAddTraits(.isButton)
    }
  }

  private let threeLivePolicy = NativeViewPolicy(
    declaredCapabilities: [
      "scripts",
      "network",
      "remote_content",
      "camera",
      "microphone",
      "sensors",
      "storage",
      "ai",
      "external_handoff",
    ],
    untrustedAllow: ["scripts"],
    untrustedBlocked: false,
    networkSchemes: ["https", "wss"],
    gatedProps: [
      "code": ["scripts"],
      "scriptSrc": ["scripts"],
      "geminiLiveUrl": ["network", "microphone"],
      "sharedRoom": ["network"],
      "allowRemoteSplats": ["remote_content"],
      "environmentImage": ["remote_content"],
      "skyboxImage": ["remote_content"],
      "ar": ["camera"],
      "objectDetection": ["camera"],
      "geminiStreamFrames": ["camera"],
      "sharedRoomVoice": ["microphone"],
      "xrHands": ["sensors"],
      "persistentAnchors": ["storage"],
      "persistUrlHash": ["storage"],
      "arModes": ["external_handoff"],
    ],
    gatedEvents: [
      "onPeerJoin": ["network"],
      "onPeerLeave": ["network"],
      "onPeerSync": ["network"],
      "onPeerRtcSignal": ["network"],
      "onTranscript": ["microphone"],
      "onHoldToAsk": ["microphone"],
      "onGesture": ["sensors"],
      "onAnchorsRestored": ["storage"],
    ]
  )

  private func parseBloomAttr(
    _ raw: String?
  ) -> (enabled: Bool, strength: Double, explicitlyDisabled: Bool) {
    let trimmed = (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { return (false, 0.0, false) }
    switch trimmed.lowercased() {
    case "false", "off", "none":
      return (false, 0.0, true)
    case "true", "on":
      return (true, 0.35, false)
    default:
      if let v = Double(trimmed), v.isFinite, v > 0 {
        return (true, min(5.0, v), false)
      }
      return (false, 0.0, false)
    }
  }

  /// Registers `@aether/three-live` (`component: "ThreeLive"`). Called by the generated registry.
  public func registerThreeLive() {
    installHostedThreeCompilerBackend()
    registerThreeLiveHostFunctions()
    NativeViews.register("ThreeLive", policy: threeLivePolicy) { scope in
      let attrs = scope.props.raw
      let tlCaps = ThreeLiveCapabilities.parse(scope.capabilitySpec())
      let src = attrs["src"] ?? ""
      let sceneSrc = attrs["sceneSrc"] ?? attrs["scene-src"] ?? src
      let cameraOrbit =
        attrs["cameraOrbit"]
        ?? attrs["camera-orbit"]
        ?? attrs["camera"]
        ?? ""
      let exposureStr: String = {
        for key in ["exposure", "environmentIntensity", "environment-intensity"] {
          if let v = attrs[key]?.trimmingCharacters(in: .whitespacesAndNewlines), !v.isEmpty {
            return v
          }
        }
        return ""
      }()
      let exposureAuto = exposureStr.lowercased() == "auto"
      let parsedExposure: Double = {
        if let v = Double(exposureStr), v.isFinite { return max(0.0, v) }
        return 1.0
      }()
      let parseOptFiniteDouble = { (camel: String, kebab: String) -> Double? in
        for key in [camel, kebab] {
          if let raw = attrs[key]?.trimmingCharacters(in: .whitespacesAndNewlines),
            !raw.isEmpty, let v = Double(raw), v.isFinite
          {
            return v
          }
        }
        return nil
      }
      let parsedBloom = parseBloomAttr(attrs["bloom"])
      var config = ThreeLiveConfig(
        id: scope.nodeId,
        src: src,
        sceneSrc: sceneSrc,
        iosSrc: attrs["iosSrc"] ?? attrs["ios-src"] ?? "",
        scriptSrc: attrs["scriptSrc"] ?? attrs["script-src"] ?? "",
        code: attrs["code"] ?? "",
        sandbox: attrs["sandbox"] ?? "worker",
        poster: attrs["poster"] ?? "",
        scale: attrs["scale"] ?? "",
        cameraControls: (attrs["cameraControls"] as NSString?)?.boolValue
          ?? (attrs["camera-controls"] as NSString?)?.boolValue
          ?? true,
        cameraOrbit: cameraOrbit,
        cameraTarget: attrs["cameraTarget"] ?? attrs["camera-target"] ?? "",
        minCameraOrbit: attrs["minCameraOrbit"] ?? attrs["min-camera-orbit"] ?? "",
        maxCameraOrbit: attrs["maxCameraOrbit"] ?? attrs["max-camera-orbit"] ?? "",
        fieldOfView: attrs["fieldOfView"] ?? attrs["field-of-view"] ?? "",
        minFieldOfView: attrs["minFieldOfView"] ?? attrs["min-field-of-view"] ?? "",
        maxFieldOfView: attrs["maxFieldOfView"] ?? attrs["max-field-of-view"] ?? "",
        cameraLensShift: {
          let v =
            Double(attrs["cameraLensShift"] ?? attrs["camera-lens-shift"] ?? "") ?? 0.0
          return v.isFinite ? min(0.35, max(-0.35, v)) : 0.0
        }(),
        cameraAction: attrs["cameraAction"] ?? attrs["camera-action"] ?? "",
        selectedMeshes: attrs["selectedMeshes"] ?? attrs["selected-meshes"] ?? "",
        hiddenMeshes: attrs["hiddenMeshes"] ?? attrs["hidden-meshes"] ?? "",
        ar: (attrs["ar"] as NSString?)?.boolValue ?? false,
        arModes: attrs["arModes"] ?? attrs["ar-modes"] ?? "webxr scene-viewer quick-look",
        arScale: attrs["arScale"] ?? attrs["ar-scale"] ?? "auto",
        arKey: attrs["arKey"] ?? attrs["ar-key"] ?? "",
        arButton: ((attrs["arButton"] ?? attrs["ar-button"]) as NSString?)?.boolValue ?? true,
        arPlacement: attrs["arPlacement"] ?? attrs["ar-placement"] ?? "floor",
        exposure: parsedExposure,
        exposureAuto: exposureAuto,
        exposureMin: parseOptFiniteDouble("exposureMin", "exposure-min"),
        exposureMax: parseOptFiniteDouble("exposureMax", "exposure-max"),
        exposureSpeed: parseOptFiniteDouble("exposureSpeed", "exposure-speed"),
        environmentImage: attrs["environmentImage"] ?? attrs["environment-image"] ?? "",
        skyboxImage: attrs["skyboxImage"] ?? attrs["skybox-image"] ?? "",
        shadowIntensity: Double(attrs["shadowIntensity"] ?? attrs["shadow-intensity"] ?? "") ?? 0.0,
        shadowSoftness: Double(attrs["shadowSoftness"] ?? attrs["shadow-softness"] ?? "") ?? 0.5,
        screenSpaceContactShadows:
          attrs["screenSpaceContactShadows"] ?? attrs["screen-space-contact-shadows"] ?? "off",
        screenSpaceContactShadowDistance:
          Float(
            attrs["screenSpaceContactShadowDistance"]
              ?? attrs["screen-space-contact-shadow-distance"] ?? ""
          ).flatMap { $0.isFinite ? $0 : nil },
        screenSpaceContactShadowIntensity:
          Float(
            attrs["screenSpaceContactShadowIntensity"]
              ?? attrs["screen-space-contact-shadow-intensity"] ?? ""
          ).flatMap { $0.isFinite ? $0 : nil },
        toneMapping: attrs["toneMapping"] ?? attrs["tone-mapping"] ?? "neutral",
        bloom: parsedBloom.enabled,
        bloomStrength: parsedBloom.strength,
        bloomExplicitlyDisabled: parsedBloom.explicitlyDisabled,
        bloomThreshold: Double(attrs["bloomThreshold"] ?? attrs["bloom-threshold"] ?? "") ?? 0.85,
        bloomRadius: Double(attrs["bloomRadius"] ?? attrs["bloom-radius"] ?? "") ?? 0.4,
        outline: {
          let raw = (attrs["outline"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
          return !raw.isEmpty && raw != "false" && raw != "0" && raw != "none" && raw != "off"
        }(),
        outlineSpec: attrs["outline"] ?? "",
        outlineSelected: ((attrs["outlineSelected"] ?? attrs["outline-selected"]) as NSString?)?
          .boolValue ?? false,
        outlineColor: attrs["outlineColor"] ?? attrs["outline-color"] ?? "#38bdf8",
        autoplay: (attrs["autoplay"] as NSString?)?.boolValue ?? false,
        animationName: attrs["animationName"] ?? attrs["animation-name"] ?? "",
        variantName: attrs["variantName"] ?? attrs["variant-name"] ?? "",
        autoRotate: (attrs["autoRotate"] as NSString?)?.boolValue
          ?? (attrs["auto-rotate"] as NSString?)?.boolValue ?? false,
        plugins: attrs["plugins"] ?? "",
        spatialPaint: attrs["spatialPaint"] ?? attrs["spatial-paint"] ?? "",
        allowRemoteSplats: ((attrs["allowRemoteSplats"] ?? attrs["allow-remote-splats"])
          as NSString?)?
          .boolValue
          ?? false,
        geminiLiveUrl: attrs["geminiLiveUrl"] ?? attrs["gemini-live-url"] ?? "",
        geminiLiveSetup: attrs["geminiLiveSetup"] ?? attrs["gemini-live-setup"] ?? "",
        geminiStreamFrames: ((attrs["geminiStreamFrames"] ?? attrs["gemini-stream-frames"])
          as NSString?)?.boolValue
          ?? true,
        geminiFrameIntervalMs: Double(
          attrs["geminiFrameIntervalMs"] ?? attrs["gemini-frame-interval-ms"] ?? "")
          ?? 1000,
        detections: attrs["detections"] ?? "",
        objectDetection: attrs["objectDetection"] ?? attrs["object-detection"] ?? "none",
        xrHands: attrs["xrHands"] ?? attrs["xr-hands"] ?? "none",
        spatialMeasure: attrs["spatialMeasure"] ?? attrs["spatial-measure"] ?? "none",
        measureUnit: attrs["measureUnit"] ?? attrs["measure-unit"] ?? "auto",
        magneticSnap: attrs["magneticSnap"] ?? attrs["magnetic-snap"] ?? "",
        snapGrid: Double(attrs["snapGrid"] ?? attrs["snap-grid"] ?? "") ?? 0,
        snapAngle: Double(attrs["snapAngle"] ?? attrs["snap-angle"] ?? "") ?? 0,
        gazeDwell: attrs["gazeDwell"] ?? attrs["gaze-dwell"] ?? "off",
        dwellTime: Int(Double(attrs["dwellTime"] ?? attrs["dwell-time"] ?? "") ?? 1200),
        explode: Double(attrs["explode"] ?? "") ?? 0,
        explodeMode: attrs["explodeMode"] ?? attrs["explode-mode"] ?? "radial",
        explodeScale: Double(attrs["explodeScale"] ?? attrs["explode-scale"] ?? "") ?? 1.5,
        sectionPlane: attrs["sectionPlane"] ?? attrs["section-plane"] ?? "",
        persistentAnchors: attrs["persistentAnchors"] ?? attrs["persistent-anchors"] ?? "",
        locomotion: attrs["locomotion"] ?? "",
        snapTurnDeg: Double(attrs["snapTurnDeg"] ?? attrs["snap-turn-deg"] ?? "") ?? 30,
        comfortVignette: ((attrs["comfortVignette"] ?? attrs["comfort-vignette"]) as NSString?)?
          .boolValue
          ?? true,
        sharedRoom: attrs["sharedRoom"] ?? attrs["shared-room"] ?? "",
        peerName: attrs["peerName"] ?? attrs["peer-name"] ?? "",
        peerColor: attrs["peerColor"] ?? attrs["peer-color"] ?? "",
        sharedRoomVoice: ((attrs["sharedRoomVoice"] ?? attrs["shared-room-voice"]) as NSString?)?
          .boolValue ?? false,
        characterController: attrs["characterController"] ?? attrs["character-controller"] ?? "",
        characterSpeed: Double(attrs["characterSpeed"] ?? attrs["character-speed"] ?? ""),
        characterJump: Double(attrs["characterJump"] ?? attrs["character-jump"] ?? ""),
        touchJoystick: attrs["touchJoystick"] ?? attrs["touch-joystick"] ?? "auto",
        steeringAgents: ((attrs["steeringAgents"] ?? attrs["steering-agents"]) as NSString?)?
          .boolValue ?? true,
        hitZones: attrs["hitZones"] ?? attrs["hit-zones"] ?? "off",
        fireRate: Double(attrs["fireRate"] ?? attrs["fire-rate"] ?? "") ?? 4,
        projectileSpeed: Double(attrs["projectileSpeed"] ?? attrs["projectile-speed"] ?? "") ?? 14,
        projectileGravity: Double(attrs["projectileGravity"] ?? attrs["projectile-gravity"] ?? "")
          ?? 0,
        hitAmount: Double(attrs["hitAmount"] ?? attrs["hit-amount"] ?? "") ?? 25,
        objectives: (attrs["objectives"] as NSString?)?.boolValue ?? false,
        scenarioTimer: Double(attrs["scenarioTimer"] ?? attrs["scenario-timer"] ?? "") ?? 0,
        targetScore: Double(attrs["targetScore"] ?? attrs["target-score"] ?? "") ?? 0,
        attempts: (attrs["attempts"]).flatMap { Double($0) }.map { Int(max(1, min(1e6, $0))) },
        simHud: attrs["simHud"] ?? attrs["sim-hud"] ?? "auto",
        synthAudio: ((attrs["synthAudio"] ?? attrs["synth-audio"]) as NSString?)?.boolValue
          ?? false,
        synthVolume: Double(attrs["synthVolume"] ?? attrs["synth-volume"] ?? "") ?? 0.7,
        scenarioResetKey: attrs["scenarioResetKey"] ?? attrs["scenario-reset-key"] ?? "",
        backgroundColor: scope.backgroundColor.map { UIColor($0) }
      )
      applyStudioAttributes(attrs, to: &config)

      return AnyView(ThreeLiveContainerView(config: config, scope: scope, capabilities: tlCaps))
    }
  }

  private func applyStudioAttributes(_ attrs: [String: String], to config: inout ThreeLiveConfig) {
    func str(_ camel: String, _ kebab: String, fallback: String = "") -> String {
      attrs[camel] ?? attrs[kebab] ?? fallback
    }
    func bool(_ camel: String, _ kebab: String, fallback: Bool) -> Bool {
      guard let raw = attrs[camel] ?? attrs[kebab] else { return fallback }
      let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
      if trimmed.isEmpty { return fallback }
      return (trimmed as NSString).boolValue
    }
    func dbl(_ camel: String, _ kebab: String) -> Double? {
      guard let raw = attrs[camel] ?? attrs[kebab],
        let v = Double(raw.trimmingCharacters(in: .whitespacesAndNewlines)), v.isFinite
      else { return nil }
      return v
    }
    func flt(_ camel: String, _ kebab: String) -> Float? {
      dbl(camel, kebab).map { Float($0) }
    }
    func int(_ camel: String, _ kebab: String) -> Int? {
      dbl(camel, kebab).map { Int($0) }
    }

    config.timeOfDay = str("timeOfDay", "time-of-day")
    config.mood = attrs["mood"] ?? ""
    config.sunAzimuth = dbl("sunAzimuth", "sun-azimuth")
    config.daylightLamps = str("daylightLamps", "daylight-lamps")
    config.sky = attrs["sky"] ?? ""
    config.skyClouds = flt("skyClouds", "sky-clouds")
    config.iblNeutrality = flt("iblNeutrality", "ibl-neutrality")
    config.solarLatitude = dbl("solarLatitude", "solar-latitude")
    config.solarLongitude = dbl("solarLongitude", "solar-longitude")
    config.solarDate = str("solarDate", "solar-date")
    config.solarTz = dbl("solarTz", "solar-tz")
    config.northYaw = dbl("northYaw", "north-yaw")
    config.fog = attrs["fog"] ?? ""

    let nav = attrs["navigation"] ?? ""
    config.navigation = nav.isEmpty ? "orbit" : nav
    config.walkFov = str("walkFov", "walk-fov")
    config.dragLook = str("dragLook", "drag-look")
    config.hoverRing = bool("hoverRing", "hover-ring", fallback: true)
    let col = attrs["collision"] ?? ""
    config.collision = col.isEmpty ? "auto" : col
    config.collisionMaxMeshTris = int("collisionMaxMeshTris", "collision-max-mesh-tris")
    config.interactDistance = dbl("interactDistance", "interact-distance")
    config.autoOpenDoors = bool("autoOpenDoors", "auto-open-doors", fallback: false)
    config.bookmarksUi = bool("bookmarksUi", "bookmarks-ui", fallback: false)
    config.bookmarkName = str("bookmarkName", "bookmark-name")
    config.cameraResetKey = str("cameraResetKey", "camera-reset-key")

    config.layersUi = str("layersUi", "layers-ui")
    config.hiddenLayers = str("hiddenLayers", "hidden-layers")
    config.soloLayer = str("soloLayer", "solo-layer")

    config.quality = attrs["quality"] ?? ""
    config.ambientOcclusion = str("ambientOcclusion", "ambient-occlusion")
    config.ambientOcclusionIntensity = flt(
      "ambientOcclusionIntensity", "ambient-occlusion-intensity")
    config.ambientOcclusionRadius = flt("ambientOcclusionRadius", "ambient-occlusion-radius")
    config.ambientOcclusionQuality = str("ambientOcclusionQuality", "ambient-occlusion-quality")
    let rawSscs = str("screenSpaceContactShadows", "screen-space-contact-shadows")
    if !rawSscs.isEmpty { config.screenSpaceContactShadows = rawSscs }
    config.screenSpaceContactShadowDistance = flt(
      "screenSpaceContactShadowDistance", "screen-space-contact-shadow-distance")
    config.screenSpaceContactShadowIntensity = flt(
      "screenSpaceContactShadowIntensity", "screen-space-contact-shadow-intensity")
    config.shadowMapSize = int("shadowMapSize", "shadow-map-size")
    config.maxActiveLocalLights = int("maxActiveLocalLights", "max-active-local-lights")
    config.maxLocalShadowLights = int("maxLocalShadowLights", "max-local-shadow-lights")
    config.proceduralTextures = str("proceduralTextures", "procedural-textures")

    config.editPayload = str("editPayload", "edit-payload")
    config.editRevision = str("editRevision", "edit-revision")
    config.photoCaptureOptions = str("photoCaptureOptions", "photo-capture-options")
    config.photoCaptureRevision = str("photoCaptureRevision", "photo-capture-revision")
    config.roboticsUi = bool("roboticsUi", "robotics-ui", fallback: false)
    config.roboticsReplayUi = bool("roboticsReplayUi", "robotics-replay-ui", fallback: false)
    config.roboticsFrames = bool("roboticsFrames", "robotics-frames", fallback: false)
    config.roboticsRecording = str("roboticsRecording", "robotics-recording")
    config.measureClearRevision = str("measureClearRevision", "measure-clear-revision")
    config.cutaway = attrs["cutaway"] ?? ""
  }

  private func jsonBool(_ value: Any?) -> Bool? {
    guard let num = value as? NSNumber, CFGetTypeID(num) == CFBooleanGetTypeID() else {
      return nil
    }
    return num.boolValue
  }

  private func jsonDouble(_ value: Any?) -> Double? {
    guard let num = value as? NSNumber, CFGetTypeID(num) != CFBooleanGetTypeID() else {
      return nil
    }
    let d = num.doubleValue
    return d.isFinite ? d : nil
  }

  private func jsonInt(_ value: Any?) -> Int? {
    guard let d = jsonDouble(value) else { return nil }
    return Int(exactly: d)
  }

  private func isJsonTruthy(_ value: Any?) -> Bool {
    guard let value = value, !(value is NSNull) else { return false }
    if let b = jsonBool(value) { return b }
    if let d = jsonDouble(value) { return d != 0.0 }
    if let s = value as? String { return !s.isEmpty }
    return true
  }

  internal func encodeJSONString(_ obj: Any, fallback: String) -> String {
    guard JSONSerialization.isValidJSONObject(obj),
      let data = try? JSONSerialization.data(withJSONObject: obj, options: []),
      let str = String(data: data, encoding: .utf8)
    else { return fallback }
    return str
  }

  private func parseEditTransform(_ dict: [String: Any]?) -> SceneEditTransform? {
    guard let dict = dict else { return nil }
    func doubles(_ key: String) -> [Double]? {
      guard let arr = dict[key] as? [Any] else { return nil }
      var out: [Double] = []
      out.reserveCapacity(arr.count)
      for item in arr {
        guard let d = jsonDouble(item) else { return nil }
        out.append(d)
      }
      return out
    }
    if let m = doubles("matrix"), m.count == 16 { return .matrix(m) }
    let t = doubles("translation").flatMap { $0.count == 3 ? $0 : nil }
    let r = doubles("rotation").flatMap { $0.count == 4 ? $0 : nil }
    let s = doubles("scale").flatMap { $0.count == 3 ? $0 : nil }
    return (t != nil || r != nil || s != nil) ? .trs(translation: t, rotation: r, scale: s) : nil
  }

  private func isWalkableExtras(_ extras: [String: Any]?) -> Bool {
    guard let extras = extras else { return false }
    func check(_ obj: [String: Any]?) -> Bool {
      guard let obj = obj else { return false }
      for k in ["walkable", "navigable"] {
        guard let v = obj[k] else { continue }
        if jsonBool(v) == true { return true }
        if let s = v as? String,
          s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "walkable"
        {
          return true
        }
        if let sub = v as? [String: Any], let m = sub["mode"] {
          if jsonBool(m) == true { return true }
          if let ms = m as? String,
            ms.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "walkable"
          {
            return true
          }
        }
      }
      return false
    }
    return check(extras) || check(extras["xr"] as? [String: Any])
  }

  func extractSceneCueNamesFromGLB(_ data: Data, limit: Int = 32) -> [String] {
    guard let gltf = XRLiveGLB.jsonRoot(fromGLB: data) else { return [] }
    var out: [String] = []
    var seen = Set<String>()
    func add(_ raw: Any?) {
      guard out.count < limit,
        let s = (raw as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
        !s.isEmpty, !s.hasPrefix("__"), !s.hasPrefix("Batch_")
      else { return }
      if seen.insert(s).inserted { out.append(s) }
    }
    for m in gltf["materials"] as? [Any] ?? [] {
      add((m as? [String: Any])?["name"])
    }
    for n in gltf["nodes"] as? [Any] ?? [] {
      guard let nm = n as? [String: Any], nm["mesh"] != nil else { continue }
      add(nm["name"])
    }
    return out
  }

  func extractSceneMetadataFromGLB(_ data: Data) -> ThreeLiveSceneMetadata {
    guard let gltf = XRLiveGLB.jsonRoot(fromGLB: data) else { return ThreeLiveSceneMetadata() }
    let scenes = gltf["scenes"] as? [Any] ?? []
    let sceneIdx = jsonInt(gltf["scene"]) ?? 0
    let activeScene =
      ((sceneIdx >= 0 && sceneIdx < scenes.count) ? scenes[sceneIdx] : scenes.first)
      as? [String: Any]
    let nodes = gltf["nodes"] as? [Any] ?? []
    let meshes = gltf["meshes"] as? [Any] ?? []
    let accessors = gltf["accessors"] as? [Any] ?? []

    var parent = [Int](repeating: -1, count: nodes.count)
    for i in 0..<nodes.count {
      guard let nd = nodes[i] as? [String: Any], let ch = nd["children"] as? [Any] else { continue }
      for cAny in ch {
        if let c = jsonInt(cAny), c >= 0, c < nodes.count { parent[c] = i }
      }
    }

    var bookmarkNames: [String] = []
    var bookmarkSeen = Set<String>()
    func addBookmark(_ raw: Any?) {
      guard let s = (raw as? String)?.trimmingCharacters(in: .whitespacesAndNewlines), !s.isEmpty
      else { return }
      if bookmarkSeen.insert(s).inserted { bookmarkNames.append(s) }
    }
    let sceneExtras = activeScene?["extras"] as? [String: Any]
    let assetExtras = (gltf["asset"] as? [String: Any])?["extras"] as? [String: Any]
    for listAny in [sceneExtras?["bookmarks"], assetExtras?["bookmarks"]] {
      guard let list = listAny as? [Any] else { continue }
      for bm in list { addBookmark((bm as? [String: Any])?["name"]) }
    }

    var hasWalkable = false
    var layerNames: [String] = []
    var layerSeen = Set<String>()
    for i in 0..<nodes.count {
      guard let nd = nodes[i] as? [String: Any] else { continue }
      if let ex = nd["extras"] as? [String: Any] {
        if !hasWalkable && isWalkableExtras(ex) { hasWalkable = true }
        if let bm = ex["bookmark"], !(bm is NSNull), jsonBool(bm) != false {
          addBookmark((bm as? [String: Any])?["name"] ?? nd["name"])
        }
      }
      guard let meshIdx = jsonInt(nd["mesh"]), meshIdx >= 0 else { continue }
      let rawName = (nd["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      if rawName.hasPrefix("__") { continue }
      var cur = i
      var explicit: String?
      var topNamed: String?
      var guardCount = 0
      while cur >= 0 && cur < nodes.count && guardCount < 64 {
        guardCount += 1
        let cn = nodes[cur] as? [String: Any]
        let cex = cn?["extras"] as? [String: Any]
        let cxr = cex?["xr"] as? [String: Any]
        let direct = (cex?["layer"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let nested = (cxr?["layer"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let lay =
          (direct?.isEmpty == false ? direct : nil) ?? (nested?.isEmpty == false ? nested : nil)
        if let lay = lay {
          explicit = lay
          break
        }
        let n = (cn?["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !n.isEmpty && !n.hasPrefix("__") { topNamed = n }
        cur = parent[cur]
      }
      let resolved = explicit ?? topNamed ?? (rawName.isEmpty ? nil : rawName)
      if let resolved = resolved, layerSeen.insert(resolved).inserted {
        layerNames.append(resolved)
      }
    }

    let solarRaw =
      ((sceneExtras?["xr"] as? [String: Any])?["solar"]
      ?? (assetExtras?["xr"] as? [String: Any])?["solar"]) as? [String: Any]
    let hasSolar = (jsonDouble(solarRaw?["latitude"]) != nil)

    var triCount = 0
    for mAny in meshes {
      guard let prims = (mAny as? [String: Any])?["primitives"] as? [Any] else { continue }
      for pAny in prims {
        guard let p = pAny as? [String: Any] else { continue }
        if let idxAcc = jsonInt(p["indices"]), idxAcc >= 0, idxAcc < accessors.count {
          triCount += (jsonInt((accessors[idxAcc] as? [String: Any])?["count"]) ?? 0) / 3
        } else if let attrs = p["attributes"] as? [String: Any],
          let posAcc = jsonInt(attrs["POSITION"]), posAcc >= 0, posAcc < accessors.count
        {
          triCount += (jsonInt((accessors[posAcc] as? [String: Any])?["count"]) ?? 0) / 3
        }
      }
    }

    let threeLiveRaw =
      (sceneExtras?["threeLive"] ?? assetExtras?["threeLive"]) as? [String: Any]
    var threeLiveOut: [String: Any] = [:]
    if let raw = threeLiveRaw {
      for key in ["title", "subtitle"] {
        if let s = raw[key] as? String { threeLiveOut[key] = s }
      }
      for key in ["cameraOptions", "viewer"] {
        if let obj = raw[key] as? [String: Any] { threeLiveOut[key] = obj }
      }
    }

    var detectedPlugins: [[String: Any]] = []
    let pluginSceneIdx = jsonInt(gltf["scene"]) ?? 0
    let pluginActiveScene =
      (!scenes.isEmpty && pluginSceneIdx >= 0 && pluginSceneIdx < scenes.count)
      ? scenes[pluginSceneIdx] as? [String: Any] : nil
    var activeVisited = [Bool](repeating: false, count: nodes.count)
    var activeStack: [Int] = []
    if !scenes.isEmpty {
      let activeRoots = pluginActiveScene?["nodes"] as? [Any] ?? []
      for rAny in activeRoots {
        if let r = jsonInt(rAny), r >= 0, r < nodes.count { activeStack.append(r) }
      }
    } else {
      for i in 0..<nodes.count { activeStack.append(i) }
    }
    var hasRobotics = false
    var jointCount = 0
    var frameCount = 0
    var robotIds: [String] = []
    var robotIdSet: Set<String> = []
    var simBodyCount = 0
    var simHasObjectives = false
    while let ni = activeStack.popLast() {
      if activeVisited[ni] { continue }
      activeVisited[ni] = true
      guard let nd = nodes[ni] as? [String: Any] else { continue }
      if let ex = nd["extras"] as? [String: Any] {
        if let tl = ex["threeLive"] as? [String: Any],
          let rob = tl["robotics"] as? [String: Any],
          jsonInt(rob["version"]) == 1
        {
          hasRobotics = true
          if (ex["semanticType"] as? String) == "robotics.robot" {
            let sid = (ex["semanticId"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            let nm = (nd["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            let rid =
              (sid != nil && !sid!.isEmpty)
              ? sid! : ((nm != nil && !nm!.isEmpty) ? nm! : "robot_\(ni)")
            if robotIdSet.insert(rid).inserted && robotIds.count < 32 { robotIds.append(rid) }
          }
          if let j = rob["joint"] as? [String: Any], (j["kind"] as? String) != "fixed" {
            jointCount += 1
          }
          if (ex["semanticType"] as? String) == "robotics.frame" || isJsonTruthy(rob["frame"]) {
            frameCount += 1
          }
        }
        if let xr = ex["xr"] as? [String: Any] {
          if isJsonTruthy(xr["physics"]) || isJsonTruthy(xr["character"])
            || isJsonTruthy(xr["agent"]) || isJsonTruthy(xr["spawner"])
            || isJsonTruthy(xr["zone"])
          {
            simBodyCount += 1
          }
          if isJsonTruthy(xr["objective"]) { simHasObjectives = true }
        }
      }
      if let ch = nd["children"] as? [Any] {
        for cAny in ch {
          if let c = jsonInt(cAny), c >= 0, c < nodes.count, !activeVisited[c] {
            activeStack.append(c)
          }
        }
      }
    }
    if hasRobotics {
      let pluginSceneExtras = pluginActiveScene?["extras"] as? [String: Any]
      let recPtr =
        ((pluginSceneExtras?["threeLive"] as? [String: Any])?["robotics"] as? [String: Any])?[
          "recording"
        ] as? [String: Any]
      let bvs = gltf["bufferViews"] as? [Any] ?? []
      let bvIdx = jsonInt(recPtr?["bufferView"])
      let hasEmbedded =
        recPtr != nil && jsonInt(recPtr?["version"]) == 1 && bvIdx != nil
        && bvIdx! >= 0 && bvIdx! < bvs.count
      detectedPlugins.append([
        "id": "robotics",
        "version": 1,
        "jointCount": jointCount,
        "frameCount": frameCount,
        "hasEmbeddedRecording": hasEmbedded,
        "robotIds": robotIds,
      ])
    }
    if simBodyCount > 0 || simHasObjectives {
      detectedPlugins.append([
        "id": "simulation",
        "version": 1,
        "bodyCount": simBodyCount,
        "hasObjectives": simHasObjectives,
      ])
    }
    let animations = gltf["animations"] as? [Any] ?? []
    if !animations.isEmpty {
      var names: [String] = []
      for (i, a) in animations.enumerated() {
        if names.count >= 32 { break }
        let raw = ((a as? [String: Any])?["name"] as? String)?
          .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        names.append(raw.isEmpty ? "Animation \(i + 1)" : raw)
      }
      detectedPlugins.append(["id": "animations", "count": animations.count, "names": names])
    }
    let variants =
      ((gltf["extensions"] as? [String: Any])?["KHR_materials_variants"] as? [String: Any])?[
        "variants"
      ] as? [Any] ?? []
    if !variants.isEmpty {
      var names: [String] = []
      for v in variants {
        if names.count >= 32 { break }
        let raw = ((v as? [String: Any])?["name"] as? String)?
          .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !raw.isEmpty { names.append(raw) }
      }
      detectedPlugins.append(["id": "variants", "count": variants.count, "names": names])
    }

    return ThreeLiveSceneMetadata(
      hasWalkable: hasWalkable,
      hasBookmarks: !bookmarkNames.isEmpty,
      bookmarkNamesJson: encodeJSONString(bookmarkNames, fallback: "[]"),
      hasSolar: hasSolar,
      solarMetaJson: hasSolar ? encodeJSONString(solarRaw ?? [:], fallback: "{}") : "{}",
      layerNamesJson: encodeJSONString(layerNames, fallback: "[]"),
      meshCount: meshes.count,
      triCount: triCount,
      threeLiveJson: threeLiveOut.isEmpty ? "{}" : encodeJSONString(threeLiveOut, fallback: "{}"),
      detectedPluginsJson: detectedPlugins.isEmpty
        ? "[]" : encodeJSONString(detectedPlugins, fallback: "[]"),
      hasRobotics: hasRobotics)
  }
#else
  public func registerThreeLive() {
    registerThreeLiveHostFunctions()
  }
#endif
