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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux.views.threelive

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.view.SurfaceView
import androidx.activity.ComponentActivity
import androidx.activity.result.ActivityResultLauncher
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.NativeViews
import com.google.aetherux.render.isRobolectric
import com.google.threelive.CapturePhotoFormat
import com.google.threelive.CapturePhotoOptions
import com.google.threelive.DaylightController
import com.google.threelive.FogOptions
import com.google.threelive.HitZones
import com.google.threelive.LayerInfo
import com.google.threelive.LayersController
import com.google.threelive.MiniJson
import com.google.threelive.ObjectDetectionLoop
import com.google.threelive.Objectives
import com.google.threelive.OrbitCameraState
import com.google.threelive.PlanarMirrorOccluderCullMode
import com.google.threelive.SceneEditOp
import com.google.threelive.SceneEditOptions
import com.google.threelive.SceneEditReceipt
import com.google.threelive.SceneEditTransform
import com.google.threelive.SceneEditor
import com.google.threelive.SceneViewerHelper
import com.google.threelive.SharedRoom
import com.google.threelive.SkyOptions
import com.google.threelive.SolarOptions
import com.google.threelive.SynthAudio
import com.google.threelive.ThreeCompiler
import com.google.threelive.ThreeLiveAr
import com.google.threelive.ThreeLiveArs
import com.google.threelive.ThreeLiveCameraChange
import com.google.threelive.ThreeLiveCameraOptions
import com.google.threelive.ThreeLiveCapabilities
import com.google.threelive.ThreeLiveCapability
import com.google.threelive.ThreeLiveDetections
import com.google.threelive.ThreeLiveObjectDetectors
import com.google.threelive.ThreeLiveRenderer
import com.google.threelive.ThreeLiveRenderers
import com.google.threelive.ThreeLiveRuntimeBinding
import com.google.threelive.WalkthroughController
import com.google.threelive.WalkthroughNavigationMode
import com.google.threelive.WorldUnderstanding
import com.google.threelive.XRHandGestureEvent
import com.google.threelive.XRHoldToAskTrait
import com.google.threelive.XRLiveSceneCoreHelper
import com.google.threelive.XRSimRenderBridge
import com.google.threelive.XRSimWorld
import com.google.threelive.XRSpatialFeatures
import com.google.threelive.XRSpatialMath
import com.google.threelive.gemini.AudioTrackPcmSink
import com.google.threelive.gemini.GeminiLiveEndpoints
import com.google.threelive.gemini.GeminiLiveOptions
import com.google.threelive.gemini.HoldToAskController
import com.google.threelive.gemini.RendererFrameSource
import com.google.threelive.gemini.TranscriptEvent
import com.google.threelive.gemini.WebSocketLiveTransport
import com.google.threelive.gemini.XRGeminiLiveController
import com.google.threelive.launchSceneViewer
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URI
import java.net.URISyntaxException
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale
import java.util.concurrent.Executor
import kotlin.coroutines.resume
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Complete cross-platform configuration model for ThreeLive Native Views on Android. */
data class ThreeLiveConfig(
  val id: String = "",
  val src: String = "",
  val sceneSrc: String = "",
  val iosSrc: String = "",
  val scriptSrc: String = "",
  val code: String = "",
  val sandbox: String = "worker",
  val poster: String = "",
  val scale: String = "",
  val cameraControls: Boolean = true,
  val cameraOrbit: String = "",
  val cameraTarget: String = "",
  val minCameraOrbit: String = "",
  val maxCameraOrbit: String = "",
  val fieldOfView: String = "",
  val minFieldOfView: String = "",
  val maxFieldOfView: String = "",
  val cameraLensShift: Float = 0.0f,
  val cameraAction: String = "",
  val selectedMeshes: String = "",
  val hiddenMeshes: String = "",
  val ar: Boolean = false,
  val arModes: String = "webxr scene-viewer quick-look",
  val arScale: String = "auto",
  val arPlacement: String = "floor",
  val arKey: String = "",
  val arButton: Boolean = true,
  val exposure: Float = 1.0f,
  val exposureAuto: Boolean = false,
  val exposureMin: Double? = null,
  val exposureMax: Double? = null,
  val exposureSpeed: Double? = null,
  val environmentImage: String = "",
  val skyboxImage: String = "",
  val shadowIntensity: Float = 0.0f,
  val shadowSoftness: Float = 0.5f,
  val screenSpaceContactShadows: String = "off",
  val screenSpaceContactShadowDistance: Float? = null,
  val screenSpaceContactShadowIntensity: Float? = null,
  val toneMapping: String = "neutral",
  val bloom: Boolean = false,
  val bloomStrength: Float = 0.0f,
  val bloomExplicitlyDisabled: Boolean = false,
  val bloomThreshold: Float = 0.85f,
  val bloomRadius: Float = 0.4f,
  val outline: Boolean = false,
  val outlineSpec: String = "",
  val outlineSelected: Boolean = false,
  val outlineColor: String = "#38bdf8",
  val autoplay: Boolean = false,
  val animationName: String = "",
  val variantName: String = "",
  val autoRotate: Boolean = false,
  val plugins: String = "",
  val spatialPaint: String = "",
  val allowRemoteSplats: Boolean = false,
  val geminiLiveUrl: String = "",
  val geminiLiveSetup: String = "",
  val geminiStreamFrames: Boolean = true,
  val geminiFrameIntervalMs: Long = 1000,
  val detections: String = "",
  /** `none`, `gemini` (Gemini Live `report_objects` tool) or `on-device`. */
  val objectDetection: String = "none",
  /** `none`, `gestures`, `joints` or `pinch`. */
  val xrHands: String = "none",
  val spatialMeasure: String = "none",
  val measureUnit: String = "auto",
  val measureClearRevision: String = "",
  val magneticSnap: String = "",
  val snapGrid: Float = 0.0f,
  val snapAngle: Float = 0.0f,
  val gazeDwell: String = "off",
  val dwellTime: Int = 1200,
  val explode: Float = 0.0f,
  val explodeMode: String = "radial",
  val explodeScale: Float = 1.5f,
  val sectionPlane: String = "",
  val persistentAnchors: String = "",
  val locomotion: String = "",
  val snapTurnDeg: Float = 30.0f,
  val comfortVignette: Boolean = true,
  val sharedRoom: String = "",
  val peerName: String = "",
  val peerColor: String = "",
  val sharedRoomVoice: Boolean = false,
  // xr-live-sim (see the manifest for semantics).
  val characterController: String = "",
  val characterSpeed: Double? = null,
  val characterJump: Double? = null,
  val touchJoystick: String = "auto",
  val steeringAgents: Boolean = true,
  val hitZones: String = "off",
  val fireRate: Double = 4.0,
  val projectileSpeed: Double = 14.0,
  val projectileGravity: Double = 0.0,
  val hitAmount: Double = 25.0,
  val objectives: Boolean = false,
  val scenarioTimer: Double = 0.0,
  val targetScore: Double = 0.0,
  val attempts: Int? = null,
  val simHud: String = "auto",
  val synthAudio: Boolean = false,
  val synthVolume: Double = 0.7,
  val scenarioResetKey: String = "",
  // Solar & daylight.
  val timeOfDay: String = "",
  val mood: String = "",
  val sunAzimuth: Double? = null,
  val daylightLamps: String = "",
  val sky: String = "",
  val skyClouds: Float? = null,
  val iblNeutrality: Float? = null,
  val solarLatitude: Double? = null,
  val solarLongitude: Double? = null,
  val solarDate: String = "",
  val solarTz: Double? = null,
  val northYaw: Double? = null,
  val fog: String = "",
  // Walkthrough & bookmarks.
  val navigation: String = "orbit",
  val walkFov: String = "",
  val dragLook: String = "",
  val hoverRing: Boolean = true,
  val collision: String = "auto",
  val collisionMaxMeshTris: Int? = null,
  val interactDistance: Double? = null,
  val autoOpenDoors: Boolean = false,
  val bookmarksUi: Boolean = false,
  val bookmarkName: String = "",
  val cameraResetKey: String = "",
  // Layers.
  val layersUi: String = "",
  val hiddenLayers: String = "",
  val soloLayer: String = "",
  // Rendering quality.
  val quality: String = "",
  val ambientOcclusion: String = "",
  val ambientOcclusionIntensity: Float? = null,
  val ambientOcclusionRadius: Float? = null,
  val ambientOcclusionQuality: String = "",
  val shadowMapSize: Int? = null,
  val maxActiveLocalLights: Int? = null,
  val maxLocalShadowLights: Int? = null,
  val proceduralTextures: String = "",
  // Fast-patch scene edit hook.
  val editPayload: String = "",
  val editRevision: String = "",
  // Photo snapshot capture hook.
  val photoCaptureOptions: String = "",
  val photoCaptureRevision: String = "",
  // Optional articulated robotics plugin hooks.
  val roboticsUi: Boolean = false,
  val roboticsReplayUi: Boolean = false,
  val roboticsFrames: Boolean = false,
  val roboticsRecording: String = "",
  val cutaway: String = "",
  /** The node's CSS `background-color` as sRGB RGBA in 0..1, or null for the default backdrop. */
  val backgroundRgba: List<Float>? = null,
) {

  /** Whether Gemini Live should expose the `report_objects` tool. */
  val geminiDetectObjects: Boolean
    get() = objectDetection == "gemini"

  /** Whether hand tracking / gesture classification is enabled. */
  val handsEnabled: Boolean
    get() = xrHands.isNotEmpty() && xrHands != "none"

  /**
   * Returns true if Option A (External Google Scene Viewer Android Intent) is prioritized over
   * Option B (Inline Filament + ARCore camera session with live Jetpack Compose overlays).
   */
  val prefersSceneViewerModal: Boolean
    get() {
      val firstMode = arModes.trim().split(Regex("\\s+")).firstOrNull()?.lowercase() ?: "webxr"
      return firstMode == "scene-viewer"
    }

  /**
   * The GLB source to load: `sceneSrc` (or `src`) when it is a non-USDZ `https://` URL, loopback
   * `http://` URL (for example an `adb reverse` local dev server), or `file://` URI.
   */
  val sceneUrl: String
    get() {
      val url = sceneSrc.ifEmpty { src }.trim()
      if (url.isEmpty() || isUsdzUrl(url)) return ""
      return if (isAllowedRemoteGlbUrl(url) || url.startsWith("file://", ignoreCase = true)) {
        url
      } else {
        ""
      }
    }

  /** Camera options in the `<three-live>` attribute grammar. */
  val cameraOptions: ThreeLiveCameraOptions
    get() =
      ThreeLiveCameraOptions(
        cameraOrbit = cameraOrbit.ifEmpty { null },
        cameraTarget = cameraTarget.ifEmpty { null },
        minCameraOrbit = minCameraOrbit.ifEmpty { null },
        maxCameraOrbit = maxCameraOrbit.ifEmpty { null },
        fieldOfView = fieldOfView.ifEmpty { null },
        minFieldOfView = minFieldOfView.ifEmpty { null },
        maxFieldOfView = maxFieldOfView.ifEmpty { null },
        cameraControls = cameraControls,
        autoRotate = autoRotate,
      )
}

internal data class ParsedBloom(
  val enabled: Boolean,
  val strength: Float,
  val explicitlyDisabled: Boolean,
)

internal fun parseBloomAttr(raw: String?): ParsedBloom {
  val trimmed = raw?.trim().orEmpty()
  if (trimmed.isEmpty()) return ParsedBloom(enabled = false, strength = 0f, explicitlyDisabled = false)
  return when (trimmed.lowercase()) {
    "false", "off", "none" ->
      ParsedBloom(enabled = false, strength = 0f, explicitlyDisabled = true)
    "true", "on" ->
      ParsedBloom(enabled = true, strength = 0.35f, explicitlyDisabled = false)
    else -> {
      val v = trimmed.toFloatOrNull()
      if (v != null && v.isFinite() && v > 0f) {
        ParsedBloom(enabled = true, strength = v.coerceIn(0f, 5f), explicitlyDisabled = false)
      } else {
        ParsedBloom(enabled = false, strength = 0f, explicitlyDisabled = false)
      }
    }
  }
}

internal fun parseOutlineAttrEnabled(raw: String?): Boolean {
  val t = raw?.trim()?.lowercase().orEmpty()
  if (t.isEmpty() || t == "false" || t == "0" || t == "none" || t == "off") return false
  return true
}

internal fun parseHexColorRgba(hex: String, fallback: FloatArray): FloatArray {
  val clean = hex.trim().removePrefix("#")
  if (clean.length == 3) {
    val r = clean[0].digitToIntOrNull(16) ?: return fallback
    val g = clean[1].digitToIntOrNull(16) ?: return fallback
    val b = clean[2].digitToIntOrNull(16) ?: return fallback
    return floatArrayOf((r * 17) / 255f, (g * 17) / 255f, (b * 17) / 255f, 1f)
  }
  if (clean.length == 6) {
    val r = clean.substring(0, 2).toIntOrNull(16) ?: return fallback
    val g = clean.substring(2, 4).toIntOrNull(16) ?: return fallback
    val b = clean.substring(4, 6).toIntOrNull(16) ?: return fallback
    return floatArrayOf(r / 255f, g / 255f, b / 255f, 1f)
  }
  return fallback
}

private val THREE_LIVE_POLICY =
  NativeViewPolicy(
    declaredCapabilities =
      setOf(
        "scripts",
        "network",
        "remote_content",
        "camera",
        "microphone",
        "sensors",
        "storage",
        "ai",
        "external_handoff",
      ),
    untrustedAllow = setOf("scripts"),
    untrustedBlocked = false,
    networkSchemes = setOf("https", "wss"),
    gatedProps =
      mapOf(
        "code" to setOf("scripts"),
        "scriptSrc" to setOf("scripts"),
        "geminiLiveUrl" to setOf("network", "microphone"),
        "sharedRoom" to setOf("network"),
        "allowRemoteSplats" to setOf("remote_content"),
        "environmentImage" to setOf("remote_content"),
        "skyboxImage" to setOf("remote_content"),
        "ar" to setOf("camera"),
        "objectDetection" to setOf("camera"),
        "geminiStreamFrames" to setOf("camera"),
        "sharedRoomVoice" to setOf("microphone"),
        "xrHands" to setOf("sensors"),
        "persistentAnchors" to setOf("storage"),
        "persistUrlHash" to setOf("storage"),
        "arModes" to setOf("external_handoff"),
      ),
    gatedEvents =
      mapOf(
        "onPeerJoin" to setOf("network"),
        "onPeerLeave" to setOf("network"),
        "onPeerSync" to setOf("network"),
        "onPeerRtcSignal" to setOf("network"),
        "onTranscript" to setOf("microphone"),
        "onHoldToAsk" to setOf("microphone"),
        "onGesture" to setOf("sensors"),
        "onAnchorsRestored" to setOf("storage"),
      ),
  )

/** Registers `@aether/three-live` (`component: "ThreeLive"`). Called by the generated registry. */
fun registerThreeLive() {
  installHostedThreeCompilerBackend()
  registerThreeLiveHostFunctions()
  NativeViews.register("ThreeLive", policy = THREE_LIVE_POLICY) { modifier ->
    AetherThreeCompilerBackend.rememberApplicationContext(LocalContext.current)
    val attrs = props.raw
    val tlCaps = ThreeLiveCapabilities.parse(capabilitySpec())
    val src = attrs["src"] ?: ""
    val parsedBloom = parseBloomAttr(attrs["bloom"])
    val rawExposure =
      attrs["exposure"]?.takeIf { it.isNotBlank() }
        ?: attrs["environmentIntensity"]?.takeIf { it.isNotBlank() }
        ?: attrs["environment-intensity"]
    val exposureAuto = rawExposure?.trim()?.equals("auto", ignoreCase = true) == true
    val parsedExposure =
      rawExposure?.trim()?.toFloatOrNull()?.takeIf { it.isFinite() }?.coerceAtLeast(0f) ?: 1.0f
    val parseOptFiniteDouble: (String, String) -> Double? = { camel, kebab ->
      val raw = attrs[camel]?.takeIf { it.isNotBlank() } ?: attrs[kebab]
      raw?.trim()?.toDoubleOrNull()?.takeIf { it.isFinite() }
    }
    val parsedExposureMin = parseOptFiniteDouble("exposureMin", "exposure-min")
    val parsedExposureMax = parseOptFiniteDouble("exposureMax", "exposure-max")
    val parsedExposureSpeed = parseOptFiniteDouble("exposureSpeed", "exposure-speed")
    val config =
      ThreeLiveConfig(
        id = nodeId,
        src = src,
        sceneSrc = attrs["sceneSrc"] ?: attrs["scene-src"] ?: src,
        iosSrc = attrs["iosSrc"] ?: attrs["ios-src"] ?: "",
        scriptSrc = attrs["scriptSrc"] ?: attrs["script-src"] ?: "",
        code = attrs["code"] ?: "",
        sandbox = attrs["sandbox"] ?: "worker",
        poster = attrs["poster"] ?: "",
        scale = attrs["scale"] ?: "",
        cameraControls =
          attrs["cameraControls"]?.toBoolean() ?: attrs["camera-controls"]?.toBoolean() ?: true,
        cameraOrbit = attrs["cameraOrbit"] ?: attrs["camera-orbit"] ?: attrs["camera"] ?: "",
        cameraTarget = attrs["cameraTarget"] ?: attrs["camera-target"] ?: "",
        minCameraOrbit = attrs["minCameraOrbit"] ?: attrs["min-camera-orbit"] ?: "",
        maxCameraOrbit = attrs["maxCameraOrbit"] ?: attrs["max-camera-orbit"] ?: "",
        fieldOfView = attrs["fieldOfView"] ?: attrs["field-of-view"] ?: "",
        minFieldOfView = attrs["minFieldOfView"] ?: attrs["min-field-of-view"] ?: "",
        maxFieldOfView = attrs["maxFieldOfView"] ?: attrs["max-field-of-view"] ?: "",
        cameraLensShift =
          ((attrs["cameraLensShift"] ?: attrs["camera-lens-shift"])?.toFloatOrNull() ?: 0.0f)
            .let { if (it.isFinite()) it.coerceIn(-0.35f, 0.35f) else 0.0f },
        cameraAction = attrs["cameraAction"] ?: attrs["camera-action"] ?: "",
        selectedMeshes = attrs["selectedMeshes"] ?: attrs["selected-meshes"] ?: "",
        hiddenMeshes = attrs["hiddenMeshes"] ?: attrs["hidden-meshes"] ?: "",
        ar = attrs["ar"]?.toBoolean() ?: false,
        arModes = attrs["arModes"] ?: attrs["ar-modes"] ?: "webxr scene-viewer quick-look",
        arScale = attrs["arScale"] ?: attrs["ar-scale"] ?: "auto",
        arPlacement = attrs["arPlacement"] ?: attrs["ar-placement"] ?: "floor",
        arKey = attrs["arKey"] ?: attrs["ar-key"] ?: "",
        arButton = (attrs["arButton"] ?: attrs["ar-button"]) != "false",
        exposure = parsedExposure,
        exposureAuto = exposureAuto,
        exposureMin = parsedExposureMin,
        exposureMax = parsedExposureMax,
        exposureSpeed = parsedExposureSpeed,
        environmentImage = attrs["environmentImage"] ?: attrs["environment-image"] ?: "",
        skyboxImage = attrs["skyboxImage"] ?: attrs["skybox-image"] ?: "",
        shadowIntensity =
          (attrs["shadowIntensity"] ?: attrs["shadow-intensity"])?.toFloatOrNull() ?: 0.0f,
        shadowSoftness =
          (attrs["shadowSoftness"] ?: attrs["shadow-softness"])?.toFloatOrNull() ?: 0.5f,
        screenSpaceContactShadows =
          attrs["screenSpaceContactShadows"] ?: attrs["screen-space-contact-shadows"] ?: "off",
        screenSpaceContactShadowDistance =
          (attrs["screenSpaceContactShadowDistance"]
              ?: attrs["screen-space-contact-shadow-distance"])
            ?.toFloatOrNull()
            ?.takeIf { it.isFinite() },
        screenSpaceContactShadowIntensity =
          (attrs["screenSpaceContactShadowIntensity"]
              ?: attrs["screen-space-contact-shadow-intensity"])
            ?.toFloatOrNull()
            ?.takeIf { it.isFinite() },
        toneMapping = attrs["toneMapping"] ?: attrs["tone-mapping"] ?: "neutral",
        bloom = parsedBloom.enabled,
        bloomStrength = parsedBloom.strength,
        bloomExplicitlyDisabled = parsedBloom.explicitlyDisabled,
        bloomThreshold =
          (attrs["bloomThreshold"] ?: attrs["bloom-threshold"])?.toFloatOrNull() ?: 0.85f,
        bloomRadius = (attrs["bloomRadius"] ?: attrs["bloom-radius"])?.toFloatOrNull() ?: 0.4f,
        outline = parseOutlineAttrEnabled(attrs["outline"]),
        outlineSpec = attrs["outline"] ?: "",
        outlineSelected =
          (attrs["outlineSelected"] ?: attrs["outline-selected"])?.toBoolean() ?: false,
        outlineColor = attrs["outlineColor"] ?: attrs["outline-color"] ?: "#38bdf8",
        autoplay = attrs["autoplay"]?.toBoolean() ?: false,
        animationName = attrs["animationName"] ?: attrs["animation-name"] ?: "",
        variantName = attrs["variantName"] ?: attrs["variant-name"] ?: "",
        autoRotate = attrs["autoRotate"]?.toBoolean() ?: attrs["auto-rotate"]?.toBoolean() ?: false,
        plugins = attrs["plugins"] ?: "",
        spatialPaint = attrs["spatialPaint"] ?: attrs["spatial-paint"] ?: "",
        allowRemoteSplats =
          (attrs["allowRemoteSplats"] ?: attrs["allow-remote-splats"])?.toBoolean() ?: false,
        geminiLiveUrl = attrs["geminiLiveUrl"] ?: attrs["gemini-live-url"] ?: "",
        geminiLiveSetup = attrs["geminiLiveSetup"] ?: attrs["gemini-live-setup"] ?: "",
        geminiStreamFrames =
          (attrs["geminiStreamFrames"] ?: attrs["gemini-stream-frames"])?.toBoolean() ?: true,
        geminiFrameIntervalMs =
          (attrs["geminiFrameIntervalMs"] ?: attrs["gemini-frame-interval-ms"])
            ?.toDoubleOrNull()
            ?.toLong() ?: 1000,
        detections = attrs["detections"] ?: "",
        objectDetection = attrs["objectDetection"] ?: attrs["object-detection"] ?: "none",
        xrHands = attrs["xrHands"] ?: attrs["xr-hands"] ?: "none",
        spatialMeasure = attrs["spatialMeasure"] ?: attrs["spatial-measure"] ?: "none",
        measureUnit = attrs["measureUnit"] ?: attrs["measure-unit"] ?: "auto",
        measureClearRevision =
          attrs["measureClearRevision"] ?: attrs["measure-clear-revision"] ?: "",
        magneticSnap = attrs["magneticSnap"] ?: attrs["magnetic-snap"] ?: "",
        snapGrid = (attrs["snapGrid"] ?: attrs["snap-grid"])?.toFloatOrNull() ?: 0.0f,
        snapAngle = (attrs["snapAngle"] ?: attrs["snap-angle"])?.toFloatOrNull() ?: 0.0f,
        gazeDwell = attrs["gazeDwell"] ?: attrs["gaze-dwell"] ?: "off",
        dwellTime = (attrs["dwellTime"] ?: attrs["dwell-time"])?.toDoubleOrNull()?.toInt() ?: 1200,
        explode = attrs["explode"]?.toFloatOrNull() ?: 0.0f,
        explodeMode = attrs["explodeMode"] ?: attrs["explode-mode"] ?: "radial",
        explodeScale = (attrs["explodeScale"] ?: attrs["explode-scale"])?.toFloatOrNull() ?: 1.5f,
        sectionPlane = attrs["sectionPlane"] ?: attrs["section-plane"] ?: "",
        persistentAnchors = attrs["persistentAnchors"] ?: attrs["persistent-anchors"] ?: "",
        locomotion = attrs["locomotion"] ?: "",
        snapTurnDeg = (attrs["snapTurnDeg"] ?: attrs["snap-turn-deg"])?.toFloatOrNull() ?: 30.0f,
        comfortVignette =
          (attrs["comfortVignette"] ?: attrs["comfort-vignette"])?.toBoolean() ?: true,
        sharedRoom = attrs["sharedRoom"] ?: attrs["shared-room"] ?: "",
        peerName = attrs["peerName"] ?: attrs["peer-name"] ?: "",
        peerColor = attrs["peerColor"] ?: attrs["peer-color"] ?: "",
        sharedRoomVoice =
          (attrs["sharedRoomVoice"] ?: attrs["shared-room-voice"])?.toBoolean() ?: false,
        characterController = attrs["characterController"] ?: attrs["character-controller"] ?: "",
        characterSpeed = (attrs["characterSpeed"] ?: attrs["character-speed"])?.toDoubleOrNull(),
        characterJump = (attrs["characterJump"] ?: attrs["character-jump"])?.toDoubleOrNull(),
        touchJoystick = attrs["touchJoystick"] ?: attrs["touch-joystick"] ?: "auto",
        steeringAgents = (attrs["steeringAgents"] ?: attrs["steering-agents"])?.toBoolean() ?: true,
        hitZones = attrs["hitZones"] ?: attrs["hit-zones"] ?: "off",
        fireRate = (attrs["fireRate"] ?: attrs["fire-rate"])?.toDoubleOrNull() ?: 4.0,
        projectileSpeed =
          (attrs["projectileSpeed"] ?: attrs["projectile-speed"])?.toDoubleOrNull() ?: 14.0,
        projectileGravity =
          (attrs["projectileGravity"] ?: attrs["projectile-gravity"])?.toDoubleOrNull() ?: 0.0,
        hitAmount = (attrs["hitAmount"] ?: attrs["hit-amount"])?.toDoubleOrNull() ?: 25.0,
        objectives = attrs["objectives"]?.toBoolean() ?: false,
        scenarioTimer =
          (attrs["scenarioTimer"] ?: attrs["scenario-timer"])?.toDoubleOrNull() ?: 0.0,
        targetScore = (attrs["targetScore"] ?: attrs["target-score"])?.toDoubleOrNull() ?: 0.0,
        attempts = attrs["attempts"]?.toDoubleOrNull()?.toInt(),
        simHud = attrs["simHud"] ?: attrs["sim-hud"] ?: "auto",
        synthAudio = (attrs["synthAudio"] ?: attrs["synth-audio"])?.toBoolean() ?: false,
        synthVolume = (attrs["synthVolume"] ?: attrs["synth-volume"])?.toDoubleOrNull() ?: 0.7,
        scenarioResetKey = attrs["scenarioResetKey"] ?: attrs["scenario-reset-key"] ?: "",
        timeOfDay = attrs["timeOfDay"] ?: attrs["time-of-day"] ?: "",
        mood = attrs["mood"] ?: "",
        sunAzimuth = (attrs["sunAzimuth"] ?: attrs["sun-azimuth"])?.toDoubleOrNull(),
        daylightLamps = attrs["daylightLamps"] ?: attrs["daylight-lamps"] ?: "",
        sky = attrs["sky"] ?: "",
        skyClouds = (attrs["skyClouds"] ?: attrs["sky-clouds"])?.toFloatOrNull(),
        iblNeutrality = (attrs["iblNeutrality"] ?: attrs["ibl-neutrality"])?.toFloatOrNull(),
        solarLatitude = (attrs["solarLatitude"] ?: attrs["solar-latitude"])?.toDoubleOrNull(),
        solarLongitude = (attrs["solarLongitude"] ?: attrs["solar-longitude"])?.toDoubleOrNull(),
        solarDate = attrs["solarDate"] ?: attrs["solar-date"] ?: "",
        solarTz = (attrs["solarTz"] ?: attrs["solar-tz"])?.toDoubleOrNull(),
        northYaw = (attrs["northYaw"] ?: attrs["north-yaw"])?.toDoubleOrNull(),
        fog = attrs["fog"] ?: "",
        navigation = (attrs["navigation"] ?: "").ifEmpty { "orbit" },
        walkFov = attrs["walkFov"] ?: attrs["walk-fov"] ?: "",
        dragLook = attrs["dragLook"] ?: attrs["drag-look"] ?: "",
        hoverRing = (attrs["hoverRing"] ?: attrs["hover-ring"])?.toBoolean() ?: true,
        collision = (attrs["collision"] ?: "").ifEmpty { "auto" },
        collisionMaxMeshTris =
          (attrs["collisionMaxMeshTris"] ?: attrs["collision-max-mesh-tris"])
            ?.toDoubleOrNull()
            ?.toInt(),
        interactDistance =
          (attrs["interactDistance"] ?: attrs["interact-distance"])?.toDoubleOrNull(),
        autoOpenDoors = (attrs["autoOpenDoors"] ?: attrs["auto-open-doors"])?.toBoolean() ?: false,
        bookmarksUi = (attrs["bookmarksUi"] ?: attrs["bookmarks-ui"])?.toBoolean() ?: false,
        bookmarkName = attrs["bookmarkName"] ?: attrs["bookmark-name"] ?: "",
        cameraResetKey = attrs["cameraResetKey"] ?: attrs["camera-reset-key"] ?: "",
        layersUi = attrs["layersUi"] ?: attrs["layers-ui"] ?: "",
        hiddenLayers = attrs["hiddenLayers"] ?: attrs["hidden-layers"] ?: "",
        soloLayer = attrs["soloLayer"] ?: attrs["solo-layer"] ?: "",
        quality = attrs["quality"] ?: "",
        ambientOcclusion = attrs["ambientOcclusion"] ?: attrs["ambient-occlusion"] ?: "",
        ambientOcclusionIntensity =
          (attrs["ambientOcclusionIntensity"] ?: attrs["ambient-occlusion-intensity"])
            ?.toFloatOrNull(),
        ambientOcclusionRadius =
          (attrs["ambientOcclusionRadius"] ?: attrs["ambient-occlusion-radius"])?.toFloatOrNull(),
        ambientOcclusionQuality =
          attrs["ambientOcclusionQuality"] ?: attrs["ambient-occlusion-quality"] ?: "",
        shadowMapSize =
          (attrs["shadowMapSize"] ?: attrs["shadow-map-size"])?.toDoubleOrNull()?.toInt(),
        maxActiveLocalLights =
          (attrs["maxActiveLocalLights"] ?: attrs["max-active-local-lights"])
            ?.toDoubleOrNull()
            ?.toInt(),
        maxLocalShadowLights =
          (attrs["maxLocalShadowLights"] ?: attrs["max-local-shadow-lights"])
            ?.toDoubleOrNull()
            ?.toInt(),
        proceduralTextures = attrs["proceduralTextures"] ?: attrs["procedural-textures"] ?: "",
        editPayload = attrs["editPayload"] ?: attrs["edit-payload"] ?: "",
        editRevision = attrs["editRevision"] ?: attrs["edit-revision"] ?: "",
        photoCaptureOptions =
          attrs["photoCaptureOptions"] ?: attrs["photo-capture-options"] ?: "",
        photoCaptureRevision =
          attrs["photoCaptureRevision"] ?: attrs["photo-capture-revision"] ?: "",
        roboticsUi = (attrs["roboticsUi"] ?: attrs["robotics-ui"])?.toBoolean() ?: false,
        roboticsReplayUi =
          (attrs["roboticsReplayUi"] ?: attrs["robotics-replay-ui"])?.toBoolean() ?: false,
        roboticsFrames =
          (attrs["roboticsFrames"] ?: attrs["robotics-frames"])?.toBoolean() ?: false,
        roboticsRecording =
          attrs["roboticsRecording"] ?: attrs["robotics-recording"] ?: "",
        cutaway = attrs["cutaway"] ?: "",
        backgroundRgba = backgroundColor?.let { listOf(it.red, it.green, it.blue, it.alpha) },
      )

    val androidContext = LocalContext.current
    val scope = this
    var isInlineARActive by remember { mutableStateOf(false) }
    val arScope = rememberCoroutineScope()
    // Returns whether AR is on, starting, or handed to Scene Viewer.
    val triggerAr: (Boolean) -> Boolean = { allowToggleOff ->
      if (isInlineARActive) {
        if (allowToggleOff) isInlineARActive = false
        true
      } else if (
        config.prefersSceneViewerModal &&
          tlCaps.check(ThreeLiveCapability.EXTERNAL_HANDOFF, "SceneViewer") &&
          launchSceneViewer(androidContext, config)
      ) {
        true
      } else if (tlCaps.check(ThreeLiveCapability.CAMERA, "ar")) {
        arScope.launch {
          if (requestCameraPermission(androidContext)) {
            isInlineARActive = true
          } else {
            scope.dispatch("onError", "message" to "AR needs the camera", "stage" to "ar")
          }
        }
        true
      } else {
        false
      }
    }
    var lastArKey by remember { mutableStateOf(config.arKey) }
    LaunchedEffect(config.arKey) {
      if (config.arKey != lastArKey) {
        lastArKey = config.arKey
        if (config.ar) triggerAr(true)
      }
    }

    Box(modifier = modifier.fillMaxSize()) {
      val simUi = remember { mutableStateOf(SimUi()) }
      val simInput = remember { SimInput() }
      if (isRobolectric) {
        HeadlessViewport(config, isInlineARActive)
      } else {
        ThreeLiveRendererViewport(
          config,
          scope,
          isInlineARActive,
          simUi,
          simInput,
          onActivateAr = { triggerAr(false) },
          onArEnded = { isInlineARActive = false },
        )
      }

      // Declarative Aether overlay children (live in both 3D mode AND inline AR mode).
      Fallback(Modifier.fillMaxSize())
      SimOverlay(config, simUi.value, simInput, Modifier.fillMaxSize())

      if (config.ar && config.arButton && tlCaps.camera) {
        ArButton(
          active = isInlineARActive,
          modifier = Modifier.align(Alignment.BottomEnd),
          onClick = { triggerAr(true) },
        )
      }
    }
  }
}

/**
 * The 3D viewport: creates the registered [ThreeLiveRenderer] (installing the Filament renderer
 * when the app registered none), loads the compiled `code` or the `sceneSrc` GLB, and runs the
 * behavior runtime, spatial plugin features, and Gemini Live with web-compatible events.
 */
@Composable
private fun ThreeLiveRendererViewport(
  config: ThreeLiveConfig,
  scope: NativeViewScope,
  isInlineARActive: Boolean,
  simUi: androidx.compose.runtime.MutableState<SimUi>,
  simInput: SimInput,
  onActivateAr: () -> Boolean,
  onArEnded: () -> Unit,
) {
  val context = LocalContext.current
  val scopeRef by rememberUpdatedState(scope)
  val activateArRef by rememberUpdatedState(onActivateAr)
  val tlCaps =
    remember(scope.capabilitySpec()) { ThreeLiveCapabilities.parse(scope.capabilitySpec()) }
  val renderer = remember { createRenderer(context) }
  val runtime =
    remember { ViewRuntime(context, simUi, simInput, { scopeRef }, { activateArRef() }) }
  val ownerStore = scope.stateStore
  DisposableEffect(ownerStore, runtime) {
    if (ownerStore != null) ThreeLiveViewRegistry.register(ownerStore, runtime)
    onDispose {
      if (ownerStore != null) ThreeLiveViewRegistry.unregister(ownerStore, runtime)
    }
  }
  DisposableEffect(renderer) {
    onDispose {
      runtime.dispose()
      renderer?.dispose()
    }
  }
  if (renderer == null) return

  val viewId = scope.nodeId
  // Placed after `DisposableEffect(renderer)` so Compose's LIFO disposal unregisters and
  // closes the spatial bridge before `renderer.dispose()` runs.
  DisposableEffect(ownerStore, viewId, renderer) {
    val spatialReg =
      if (ownerStore != null) ThreeLiveSpatialHostBridge.register(ownerStore, viewId, renderer)
      else null
    onDispose { spatialReg?.close() }
  }

  val arSession = remember { mutableStateOf<ThreeLiveAr?>(null) }
  // Counts loaded scenes: AR starts, and starts over, with the scene it is showing.
  var loadedScenes by remember(renderer) { mutableIntStateOf(0) }

  // Frames to Gemini pause while the screen is not resumed (backgrounded or covered).
  val lifecycleOwner = LocalLifecycleOwner.current
  DisposableEffect(lifecycleOwner) {
    val observer = LifecycleEventObserver { _, event ->
      when (event) {
        Lifecycle.Event.ON_PAUSE -> {
          runtime.setPaused(true)
          arSession.value?.pause()
        }
        Lifecycle.Event.ON_RESUME -> {
          runtime.setPaused(false)
          arSession.value?.resume()
        }
        else -> {}
      }
    }
    lifecycleOwner.lifecycle.addObserver(observer)
    onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
  }

  // Synchronously blank the 3D viewport when the scene source changes so the previous scene
  // never jumps or resizes if `cameraOptions` and `code`/`sceneUrl` update in the same frame.
  var loadedSceneKey by remember(renderer) { mutableStateOf<Pair<String, String>?>(null) }
  val nextSceneKey = config.code to config.sceneUrl
  if (loadedSceneKey != nextSceneKey) {
    loadedSceneKey = nextSceneKey
    runtime.clear(renderer)
  }

  LaunchedEffect(renderer, config.cameraOptions) {
    renderer.setCameraOptions(runtime.effectiveCameraOptions(config.cameraOptions))
  }
  LaunchedEffect(renderer, config.backgroundRgba) {
    renderer.setClearColor(config.backgroundRgba?.toFloatArray())
  }
  LaunchedEffect(config, tlCaps) { runtime.configure(config, tlCaps) }
  LaunchedEffect(renderer, config.code, config.sceneUrl, tlCaps) {
    runtime.clear(renderer)
    var loadError: Pair<String, String>? = null
    val bytes =
      try {
        withContext(Dispatchers.IO) { loadGlbBytes(config, tlCaps, context) }
      } catch (e: CancellationException) {
        throw e
      } catch (e: Exception) {
        val stage = if (config.code.isNotEmpty()) "script" else "load"
        loadError = (e.message?.takeIf { it.isNotBlank() } ?: "Failed to load scene") to stage
        null
      }
    val err = loadError
    if (err != null) {
      runtime.dispatchError(err.first, err.second)
    } else if (bytes == null && (config.code.isNotEmpty() || config.sceneUrl.isNotEmpty())) {
      val stage = if (config.code.isNotEmpty()) "script" else "load"
      val msg =
        if (config.code.isNotEmpty()) "Capability scripts required for code"
        else "Failed to load scene"
      runtime.dispatchError(msg, stage)
    }
    runtime.attach(renderer, bytes, isInlineARActive && tlCaps.camera, tlCaps)
    if (bytes != null) loadedScenes++
  }
  LaunchedEffect(config.detections) { runtime.setDetections(config.detections) }

  val wantsAr = isInlineARActive && tlCaps.camera && loadedScenes > 0
  val currentOnArEnded by rememberUpdatedState(onArEnded)
  DisposableEffect(renderer, wantsAr, loadedScenes) {
    if (wantsAr) {
      arSession.value = startAr(context, renderer, config, scopeRef) { currentOnArEnded() }
      if (arSession.value == null) currentOnArEnded()
      runtime.setArActive(arSession.value != null)
    }
    onDispose {
      arSession.value?.let {
        it.stop()
        scopeRef.dispatch("onArStatus", "status" to "off")
      }
      arSession.value = null
      runtime.setArActive(false)
    }
  }
  AndroidView(factory = { ctx -> renderer.createView(ctx) }, modifier = Modifier.fillMaxSize())
}

/** Holds the per-view binding, features and Gemini session; main thread only. */
private class ViewRuntime(
  private val context: Context,
  private val simUi: androidx.compose.runtime.MutableState<SimUi>,
  private val simInput: SimInput,
  private val scopeRef: () -> NativeViewScope,
  private val onActivateAr: () -> Boolean = { false },
) : ThreeLiveViewHandle {
  private var lastGlbBytes: ByteArray? = null
  private var lastSceneThreeLive: Map<String, Any?>? = null
  private var sim: XRSimWorld? = null
  private var simBridge: XRSimRenderBridge? = null
  private var simPlayer: SynthAudio.Player? = null
  private var simArActive = false
  private val roboticsBridge =
    ThreeLiveRoboticsBridge(
      onState = { payload ->
        scopeRef()
          .dispatch(
            "onRoboticsState",
            "ready" to (payload["ready"] == true),
            "robotIdsJson" to (payload["robotIdsJson"] as? String ?: "[]"),
            "jointsJson" to (payload["jointsJson"] as? String ?: "[]"),
            "framesJson" to (payload["framesJson"] as? String ?: "[]"),
            "selectedLinkJson" to (payload["selectedLinkJson"] as? String ?: "null"),
            "replayStateJson" to (payload["replayStateJson"] as? String ?: "null"),
          )
      },
      onReplayTick = { payload ->
        scopeRef()
          .dispatch(
            "onRoboticsReplayTick",
            "currentTimeNs" to ((payload["currentTimeNs"] as? Number)?.toDouble() ?: 0.0),
            "durationNs" to ((payload["durationNs"] as? Number)?.toDouble() ?: 0.0),
            "playing" to (payload["playing"] == true),
            "speed" to ((payload["speed"] as? Number)?.toDouble() ?: 1.0),
            "looping" to (payload["looping"] == true),
            "overallStatus" to clip(payload["overallStatus"] as? String ?: "valid"),
            "activeGapJson" to (payload["activeGapJson"] as? String ?: "null"),
            "eePoseJson" to (payload["eePoseJson"] as? String ?: "null"),
          )
      },
    )
  private val animationBridge =
    ThreeLiveAnimationBridge(
      onTick = { payload ->
        scopeRef()
          .dispatch(
            "onAnimationTick",
            "activeIndex" to ((payload["activeIndex"] as? Number)?.toInt() ?: -1),
            "activeName" to clip(payload["activeName"] as? String ?: ""),
            "currentTimeSec" to ((payload["currentTimeSec"] as? Number)?.toDouble() ?: 0.0),
            "durationSec" to ((payload["durationSec"] as? Number)?.toDouble() ?: 0.0),
            "playing" to (payload["playing"] == true),
            "speed" to ((payload["speed"] as? Number)?.toDouble() ?: 1.0),
            "looping" to (payload["looping"] == true),
          )
      },
    )
  private val main = Handler(Looper.getMainLooper())
  private var binding: ThreeLiveRuntimeBinding? = null
  private var features: XRSpatialFeatures? = null
  private var config = ThreeLiveConfig()
  private var capabilities: ThreeLiveCapabilities = ThreeLiveCapabilities.NONE
  private var gemini: XRGeminiLiveController? = null
  private var renderer: ThreeLiveRenderer? = null
  private var frameSource: RendererFrameSource? = null
  private var detectionLoop: ObjectDetectionLoop? = null
  private var paused = false
  private var holdToAsk: HoldToAskController? = null
  private var pendingCamera: ThreeLiveCameraChange? = null
  private var pendingWalkPitch: Double? = null
  private var lastWalkPitchDeg: Double = Double.NaN
  private var stepAutoExposureRenderer: ThreeLiveRenderer? = null
  private var stepAutoExposureMethod: java.lang.reflect.Method? = null
  private var detectionsJson = ""
  private var detectionRetries = 0
  private var appliedVariantName = ""
  private var layers: LayersController? = null
  private var walkthrough: WalkthroughController? = null
  private var walkthroughFrameListener: ((Double, FloatArray) -> Unit)? = null
  private var editor: SceneEditor? = null
  private val editScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
  private var editJob: Job? = null
  private var appliedHiddenLayers = ""
  private var appliedSoloLayer = ""
  private var appliedBookmarkName = ""
  private var appliedCameraResetKey = ""
  private var appliedEditRevision = ""
  private var appliedPhotoCaptureRevision = ""
  private var appliedMeasureClearRevision = ""
  private var appliedCameraActionRev = ""
  private var appliedHiddenMeshesRaw = ""
  private val appliedHiddenMeshIndices = mutableSetOf<Int>()
  private var appliedSelectionOutlineKey = ""
  private val fallbackSelectionMeshIds = mutableListOf<Int>()
  private var lastSceneCueNames: List<String> = emptyList()
  private var appliedNavMode = WalkthroughNavigationMode.ORBIT
  private var appliedNavFlying = false
  private var inlineArActive = false
  private var tapeMeasureActive = false
  private var tapePendingStart: DoubleArray? = null
  private val detectionFlush = Runnable { locateDetections() }
  private val cameraFlush = Runnable {
    pendingCamera?.let { dispatchCamera(it) }
    pendingCamera = null
  }
  private val walkPitchFlush = Runnable {
    val p = pendingWalkPitch ?: return@Runnable
    pendingWalkPitch = null
    scopeRef()
      .dispatch(
        "onCameraChange",
        "orbit" to "",
        "theta" to 0.0,
        "phi" to (90.0 - p),
        "distance" to 0.0,
        "zoom" to 0.0,
        "target" to "",
        "pitchDeg" to p,
      )
  }

  fun configure(next: ThreeLiveConfig, nextCaps: ThreeLiveCapabilities) {
    val geminiChanged =
      next.geminiLiveUrl != config.geminiLiveUrl ||
        next.geminiLiveSetup != config.geminiLiveSetup ||
        next.geminiStreamFrames != config.geminiStreamFrames ||
        next.geminiFrameIntervalMs != config.geminiFrameIntervalMs ||
        next.geminiDetectObjects != config.geminiDetectObjects ||
        nextCaps != capabilities
    val resetSim = next.scenarioResetKey != config.scenarioResetKey
    val resetCamera =
      next.cameraResetKey.isNotEmpty() && next.cameraResetKey != appliedCameraResetKey
    val clearMeasure =
      next.measureClearRevision.isNotEmpty() &&
        next.measureClearRevision != "0" &&
        next.measureClearRevision != appliedMeasureClearRevision
    val runEdit = next.editRevision.isNotEmpty() && next.editRevision != appliedEditRevision
    val runPhoto =
      next.photoCaptureRevision.isNotEmpty() &&
        next.photoCaptureRevision != "0" &&
        next.photoCaptureRevision != appliedPhotoCaptureRevision
    val prev = config
    config = next
    capabilities = nextCaps
    renderer?.let { r ->
      applyRendererPostProcess(r, next, prev, force = false)
      if (resetCamera) {
        appliedCameraResetKey = next.cameraResetKey
        if (!invokeOptionalNoArgBool(r, "resetCamera")) {
          val opts = next.cameraOptions
          val effective =
            if (opts.cameraOrbit.isNullOrBlank()) opts.copy(cameraOrbit = "auto auto auto")
            else opts
          r.setCameraOptions(effective)
        }
      }
    }
    binding?.let { b ->
      b.capabilities = nextCaps
      b.handsEnabled = next.handsEnabled && nextCaps.sensors
      renderer?.let { r ->
        applyVariantIfNeeded(b, r, next.variantName)
        applyStudioConfig(b, r, next, prev, force = false)
        applySelectionAndOutline(b, r, next, force = false)
      }
    }
    features?.let { f ->
      applyFeatureConfig(f, next)
      if (clearMeasure) {
        appliedMeasureClearRevision = next.measureClearRevision
        tapePendingStart = null
        f.clearMeasurements()
      }
    }
    sim?.let {
      applySimConfig(it, next)
      if (resetSim) it.reset()
    }
    if (runEdit) {
      appliedEditRevision = next.editRevision
      triggerSceneEdit(next.editPayload, nextCaps)
    }
    if (runPhoto) {
      appliedPhotoCaptureRevision = next.photoCaptureRevision
      triggerPhotoCapture(next.photoCaptureRevision, next.photoCaptureOptions)
    }
    if (geminiChanged) {
      holdToAsk?.cancel()
      gemini?.release()
      gemini = null
      holdToAsk = null
    }
    roboticsBridge.syncConfig(
      nextFramesVisible = next.roboticsFrames,
      nextRecording = next.roboticsRecording,
      nextCaps = nextCaps,
      store = scopeRef().stateStore,
    )
    animationBridge.syncConfig(
      autoplay = next.autoplay,
      animationName = next.animationName,
    )
    syncOnDeviceDetection()
  }

  private fun syncOnDeviceDetection() {
    val r = renderer
    val detector = ThreeLiveObjectDetectors.current()
    if (
      config.objectDetection != "on-device" ||
        r == null ||
        detector == null ||
        !capabilities.check(ThreeLiveCapability.CAMERA, "objectDetection")
    ) {
      detectionLoop?.stop()
      detectionLoop = null
      return
    }
    if (detectionLoop != null) return
    val loop =
      ObjectDetectionLoop(r, detector) { located -> main.post { dispatchDetections(located) } }
    loop.paused = paused
    loop.start()
    detectionLoop = loop
  }

  /** Locates the `detections` prop in 3D and fires `onObjectDetected` per object. */
  fun setDetections(json: String) {
    if (json == detectionsJson) return
    detectionsJson = json
    scheduleDetections()
  }

  private fun scheduleDetections() {
    main.removeCallbacks(detectionFlush)
    detectionRetries = 0
    if (detectionsJson.isNotEmpty()) main.post(detectionFlush)
  }

  private fun locateDetections() {
    val b = binding ?: return
    val boxes = ThreeLiveDetections.parse(detectionsJson)
    if (boxes.isEmpty()) return
    val located = b.detect(boxes)
    if (located.isEmpty()) {
      // No camera until the first frame renders; retry for about a second.
      if (detectionRetries++ < DETECTION_RETRIES)
        main.postDelayed(detectionFlush, DETECTION_RETRY_MS)
      return
    }
    dispatchDetections(located)
  }

  private fun dispatchDetections(located: List<WorldUnderstanding.Detection3D>) {
    for (d in located) {
      scopeRef()
        .dispatch("onObjectDetected", "label" to clip(d.label), "x" to d.x, "y" to d.y, "z" to d.z)
    }
  }

  /** Tells the behavior runtime whether AR is showing the scene. */
  fun setArActive(active: Boolean) {
    inlineArActive = active
    simArActive = active
  }

  fun setPaused(value: Boolean) {
    paused = value
    frameSource?.paused = value
    detectionLoop?.paused = value
    animationBridge.setLifecyclePaused(value)
  }

  fun clear(renderer: ThreeLiveRenderer, preserveEditor: Boolean = false) {
    this.renderer = renderer
    appliedVariantName = ""
    appliedHiddenLayers = ""
    appliedSoloLayer = ""
    appliedHiddenMeshesRaw = ""
    appliedHiddenMeshIndices.clear()
    appliedCameraActionRev = ""
    appliedBookmarkName = ""
    appliedNavMode = WalkthroughNavigationMode.ORBIT
    appliedNavFlying = false
    lastWalkPitchDeg = Double.NaN
    pendingWalkPitch = null
    stepAutoExposureRenderer = null
    stepAutoExposureMethod = null
    main.removeCallbacks(walkPitchFlush)
    layers = null
    walkthrough = null
    walkthroughFrameListener = null
    if (!preserveEditor) {
      editJob?.cancel()
      editJob = null
      editor = null
    }
    simBridge?.dispose()
    simBridge = null
    roboticsBridge.detach()
    animationBridge.detach(emitReset = true)
    clearFallbackSelectionOutlines(renderer)
    appliedSelectionOutlineKey = ""
    tapePendingStart = null
    features?.dispose()
    binding?.dispose()
    features = null
    binding = null
    sim = null
    simUi.value = SimUi()
    lastGlbBytes = null
    lastSceneThreeLive = null
    renderer.clear()
  }

  fun effectiveCameraOptions(opts: ThreeLiveCameraOptions): ThreeLiveCameraOptions {
    val wt = walkthrough
    if (wt != null && wt.mode != WalkthroughNavigationMode.ORBIT && !wt.inheritsOrbitFov) {
      val fov = wt.walkFov
      if (fov.isFinite() && fov > 0.0) {
        return opts.copy(fieldOfView = "${fov}deg", maxFieldOfView = "110deg")
      }
    }
    return opts
  }

  fun attach(
    renderer: ThreeLiveRenderer,
    bytes: ByteArray?,
    isInlineARActive: Boolean,
    caps: ThreeLiveCapabilities,
    preserveEditor: Boolean = false,
  ) {
    clear(renderer, preserveEditor = preserveEditor)
    inlineArActive = isInlineARActive
    capabilities = caps
    applyRendererPostProcess(renderer, config, prev = null, force = true)
    syncOnDeviceDetection()
    if (bytes == null) return
    lastGlbBytes = bytes
    val glb = ByteBuffer.allocateDirect(bytes.size).order(ByteOrder.LITTLE_ENDIAN).put(bytes)
    glb.rewind()
    try {
      renderer.setCameraOptions(config.cameraOptions)
      renderer.load(glb)
      applyRendererPostProcess(renderer, config, prev = null, force = true)
      val b = ThreeLiveRuntimeBinding(renderer, glb)
      b.capabilities = caps
      b.handsEnabled = config.handsEnabled && caps.sensors
      b.callbacks = callbacks
      binding = b
      if (config.variantName.isNotEmpty()) {
        applyVariantIfNeeded(b, renderer, config.variantName)
      }
      layers =
        LayersController(b.session).also { lc ->
          lc.onChange = { infos -> dispatchLayersChange(infos, config.soloLayer) }
        }
      walkthrough =
        WalkthroughController(b.session).also { wt ->
          wt.onWalkFovChanged = { fov ->
            val opts =
              if (fov != null && fov.isFinite()) {
                config.cameraOptions.copy(fieldOfView = "${fov}deg", maxFieldOfView = "110deg")
              } else {
                config.cameraOptions
              }
            renderer.setCameraOptions(opts)
          }
          runCatching {
            val setter =
              wt.javaClass.methods.firstOrNull {
                it.name == "setOnLensShiftChanged" && it.parameterCount == 1
              }
            if (setter != null) {
              val cb: (Double) -> Unit = { shift ->
                val clamped = if (shift.isFinite()) shift.coerceIn(-0.35, 0.35) else 0.0
                invokeOptional(renderer, "setCameraLensShift", java.lang.Float.TYPE, clamped.toFloat())
              }
              setter.invoke(wt, cb)
            }
          }
          wt.setBookmarks(b.session.cameraBookmarks)
          wt.applyAttributes(mapOf("navigation" to "orbit"))
        }
      val wtListener: (Double, FloatArray) -> Unit = { dt, cameraWorld ->
        val wt = walkthrough
        var autoExpCamPos: FloatArray? = null
        if (wt != null && wt.mode != WalkthroughNavigationMode.ORBIT) {
          wt.step(dt)
          val p = wt.pose.pitchDeg
          if (p.isFinite() && (lastWalkPitchDeg.isNaN() || kotlin.math.abs(p - lastWalkPitchDeg) > 0.25)) {
            lastWalkPitchDeg = p
            pendingWalkPitch = p
            main.removeCallbacks(walkPitchFlush)
            main.postDelayed(walkPitchFlush, CAMERA_SETTLE_MS)
          }
          val eye = wt.pose.eyePosition()
          val fwd = wt.pose.forwardVector()
          if (config.exposureAuto) {
            autoExpCamPos = floatArrayOf(eye[0].toFloat(), eye[1].toFloat(), eye[2].toFloat())
          }
          renderer.setCameraFollow(
            doubleArrayOf(eye[0] + fwd[0], eye[1] + fwd[1], eye[2] + fwd[2]),
            90.0 - wt.pose.pitchDeg,
            1.0,
            false,
            wt.pose.yawDeg,
          )
        } else {
          if (!lastWalkPitchDeg.isNaN()) {
            lastWalkPitchDeg = Double.NaN
            pendingWalkPitch = null
            main.removeCallbacks(walkPitchFlush)
          }
          if (
            config.exposureAuto &&
              cameraWorld.size >= 16 &&
              cameraWorld[15] != 0f &&
              cameraWorld[12].isFinite() &&
              cameraWorld[13].isFinite() &&
              cameraWorld[14].isFinite()
          ) {
            autoExpCamPos = floatArrayOf(cameraWorld[12], cameraWorld[13], cameraWorld[14])
          }
        }
        if (config.exposureAuto) {
          stepRendererAutoExposure(renderer, dt, autoExpCamPos)
        }
      }
      walkthroughFrameListener = wtListener
      b.frameListeners.add(wtListener)
      if (!preserveEditor) {
        editor =
          SceneEditor(bytes).also { ed ->
            ed.onApplyModel = { updated ->
              main.post {
                val r = this.renderer ?: return@post
                attach(r, updated, inlineArActive, capabilities, preserveEditor = true)
              }
            }
          }
      }
      applyStudioConfig(b, renderer, config, ThreeLiveConfig(), force = true)
      applySelectionAndOutline(b, renderer, config, force = true)
      features =
        XRSpatialFeatures(
            b,
            renderer,
            baseUrl = config.sceneUrl.ifEmpty { null },
            allowRemoteSplats = config.allowRemoteSplats && caps.remoteContent,
            capabilities = caps,
          )
          .also {
            it.listener = featureListener
            applyFeatureConfig(it, config)
            if (config.persistentAnchors.isNotEmpty() && caps.storage) {
              it.restorePersistedAnchors()
            }
          }
      attachSim(b, bytes, isInlineARActive)
      lastSceneCueNames = extractSceneCueNamesFromGlb(bytes)
      val sceneMeta = extractSceneMetadataFromGlb(bytes)
      if (!preserveEditor) {
        dispatchSceneLoaded(sceneMeta)
        if (config.editRevision.isNotEmpty() && config.editRevision != appliedEditRevision) {
          appliedEditRevision = config.editRevision
          triggerSceneEdit(config.editPayload, caps)
        }
      }
      roboticsBridge.attach(
        runtimeSession = b.session,
        bytes = bytes,
        hasRoboticsPlugin = sceneMeta.hasRobotics,
        initialFramesVisible = config.roboticsFrames,
        caps = caps,
        initialRecording = config.roboticsRecording,
        store = scopeRef().stateStore,
      )
      if (sceneMeta.hasRobotics && roboticsBridge.isReady) {
        b.frameListeners.add { dt, _ ->
          if (binding !== b) return@add
          roboticsBridge.stepFrame(dt)
        }
      }
      animationBridge.attach(
        renderer = renderer,
        glbBytes = bytes,
        autoplay = config.autoplay,
        animationName = config.animationName,
        runtimeSession = b.session,
      )
      if (animationBridge.hasClips) {
        b.frameListeners.add { dt, _ ->
          if (binding !== b) return@add
          animationBridge.stepFrame(dt)
        }
      }
      // Like web, detections are located again for every loaded scene.
      scheduleDetections()
    } catch (e: IllegalArgumentException) {
      // Not a valid GLB: report error and keep showing the fallback.
      dispatchError(e.message?.takeIf { it.isNotBlank() } ?: "Invalid GLB scene", "load")
    }
  }

  fun dispose() {
    lastGlbBytes = null
    lastSceneThreeLive = null
    main.removeCallbacks(cameraFlush)
    main.removeCallbacks(walkPitchFlush)
    pendingWalkPitch = null
    lastWalkPitchDeg = Double.NaN
    stepAutoExposureRenderer = null
    stepAutoExposureMethod = null
    main.removeCallbacks(detectionFlush)
    editScope.cancel()
    editJob = null
    editor = null
    layers = null
    walkthrough = null
    walkthroughFrameListener = null
    detectionLoop?.stop()
    detectionLoop = null
    renderer?.let { clearFallbackSelectionOutlines(it) }
    appliedSelectionOutlineKey = ""
    tapePendingStart = null
    features?.dispose()
    binding?.dispose()
    holdToAsk?.cancel()
    gemini?.release()
    features = null
    binding = null
    gemini = null
    holdToAsk = null
    simBridge?.dispose()
    simBridge = null
    sim = null
    roboticsBridge.dispose()
    animationBridge.dispose()
  }

  /** Creates the `xr-live-sim` world when the scene has sim traits and steps it every frame. */
  private fun attachSim(b: ThreeLiveRuntimeBinding, bytes: ByteArray, isInlineARActive: Boolean) {
    val json =
      XRLiveSceneCoreHelper.extractGlbJsonChunk(
        ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
      ) ?: return
    val world = XRSimWorld(b.session, json)
    if (world.bodies.isEmpty()) return
    world.listener = simListener
    applySimConfig(world, config)
    simArActive = isInlineARActive
    sim = world
    val bridge = renderer?.let { XRSimRenderBridge(world, it, b.scene) }
    simBridge = bridge
    b.frameListeners.add { dt, cameraWorld ->
      if (sim !== world) return@add
      world.moveX = simInput.x
      world.moveZ = simInput.z
      if (simInput.takeJump()) world.jump()
      if (simInput.takeFire()) world.fire()
      world.step(dt, b.headPoseOf(cameraWorld), simArActive)
      bridge?.sync()
      publishSimUi(world)
    }
    publishSimUi(world)
  }

  private fun applySimConfig(w: XRSimWorld, cfg: ThreeLiveConfig) {
    w.characterMode = cfg.characterController.ifEmpty { null }
    w.characterSpeed = cfg.characterSpeed
    w.characterJump = cfg.characterJump
    w.steeringEnabled = cfg.steeringAgents
    w.hitMode = cfg.hitZones
    w.fireRate = cfg.fireRate
    w.projectileSpeed = cfg.projectileSpeed
    w.projectileGravity = cfg.projectileGravity
    w.hitAmount = cfg.hitAmount
    w.objectivesEnabled = cfg.objectives
    w.scenarioTimerSec = cfg.scenarioTimer
    w.targetScore = cfg.targetScore
    w.attempts = cfg.attempts
    w.audioEnabled = cfg.synthAudio
  }

  private fun publishSimUi(w: XRSimWorld) {
    val sc = Objectives.scenario(w)
    val hud =
      if (sc == null || config.simHud == "none") ""
      else simHudText(sc, minimal = config.simHud == "minimal")
    val next =
      SimUi(
        hasCharacter = w.character != null,
        canFire = HitZones.mode(w).let { it == "projectile" || it == "hitscan" },
        hud = hud,
      )
    if (next != simUi.value) simUi.value = next
  }

  private val simListener =
    object : XRSimWorld.Listener {
      override fun onSimEvent(type: String, detail: Map<String, Any?>) {
        dispatchSimEvent(type, detail)
      }

      override fun onCharacterClip(clipName: String) {
        val idx = binding?.scene?.animationNames?.indexOf(clipName) ?: -1
        if (idx >= 0) renderer?.playAnimation(idx)
      }

      override fun onInstancePose(
        instanceId: String,
        templateNodeIndex: Int,
        position: DoubleArray,
        quaternion: DoubleArray,
        visible: Boolean,
      ) {
        simBridge?.onInstancePose(instanceId, templateNodeIndex, position, quaternion, visible)
      }

      override fun onInstanceRemoved(instanceId: String) {
        simBridge?.onInstanceRemoved(instanceId)
      }

      override fun onAudioCue(cue: String, pan: Double, gain: Double, pitch: Double) {
        if (!config.synthAudio) return
        val player = simPlayer ?: SynthAudio.Player().also { simPlayer = it }
        player.play(cue, pan, gain * config.synthVolume.coerceIn(0.0, 1.0), pitch)
      }
    }

  private fun dispatchSimEvent(type: String, d: Map<String, Any?>) {
    fun s(k: String) = clip(d[k]?.toString() ?: "")
    fun n(k: String) = (d[k] as? Number)?.toDouble()?.takeIf { it.isFinite() } ?: 0.0
    fun p(k: String, i: Int) = ((d[k] as? List<*>)?.getOrNull(i) as? Number)?.toDouble() ?: 0.0
    val scope = scopeRef()
    when (type) {
      "characterjump" ->
        scope.dispatch(
          "onCharacterJump",
          "node" to s("nodeId"),
          "x" to p("position", 0),
          "y" to p("position", 1),
          "z" to p("position", 2),
        )
      "characterland" ->
        scope.dispatch("onCharacterLand", "node" to s("nodeId"), "fallSpeed" to n("fallSpeed"))
      "agentstatechange" ->
        scope.dispatch(
          "onAgentStateChange",
          "node" to s("nodeId"),
          "state" to s("state"),
          "target" to s("targetId"),
        )
      "agentreach" ->
        scope.dispatch("onAgentReach", "agent" to s("agentId"), "target" to s("targetId"))
      "xrhit" ->
        scope.dispatch(
          "onHit",
          "target" to s("targetId"),
          "source" to s("sourceId"),
          "amount" to n("amount"),
          "remaining" to n("remaining"),
        )
      "xrdepleted" ->
        scope.dispatch(
          "onDepleted",
          "target" to s("targetId"),
          "group" to s("group"),
          "scoreValue" to n("scoreValue"),
        )
      "xrzoneenter",
      "xrzoneexit" ->
        scope.dispatch(
          if (type == "xrzoneenter") "onZoneEnter" else "onZoneExit",
          "zone" to s("zoneId"),
          "node" to s("nodeId"),
          "group" to s("group"),
        )
      "xrspawn" ->
        scope.dispatch(
          "onSpawn",
          "spawner" to s("spawnerId"),
          "instance" to s("instanceId"),
          "index" to n("index").toInt(),
        )
      "xrobjective" ->
        scope.dispatch(
          "onObjective",
          "node" to s("nodeId"),
          "tag" to s("tag"),
          "type" to s("type"),
          "amount" to n("amount"),
          "totalScore" to n("totalScore"),
          "remainingRequired" to n("remainingRequired").toInt(),
          "outOfOrder" to (d["outOfOrder"] == true),
        )
      "xrscorechange" ->
        scope.dispatch(
          "onScoreChange",
          "score" to n("score"),
          "delta" to n("delta"),
          "attemptsLeft" to ((d["attemptsLeft"] as? Number)?.toInt() ?: -1),
          "timeRemaining" to ((d["timeRemaining"] as? Number)?.toDouble() ?: -1.0),
        )
      "xrscenarioend" ->
        scope.dispatch(
          "onScenarioEnd",
          "outcome" to s("outcome"),
          "finalScore" to n("finalScore"),
          "elapsedSec" to n("elapsedSec"),
        )
    }
  }

  private val callbacks =
    object : ThreeLiveRuntimeBinding.Callbacks {
      override fun onMeshClick(
        nodeIndex: Int,
        nodeName: String?,
        meshName: String?,
        point: FloatArray?,
      ) {
        if (tapeMeasureActive) {
          val f = features ?: return
          val pt = refineTapeSurfacePoint(nodeIndex, point) ?: return
          if (tapePendingStart == null) {
            tapePendingStart = pt
            f.beginTape(pt)
            scopeRef().dispatch("onMeasureStart", "x" to pt[0], "y" to pt[1], "z" to pt[2])
          } else {
            tapePendingStart = null
            f.updateTape(pt)
            f.endTape()
          }
          return
        }
        ensureGemini()
        sim?.select(
          nodeIndex,
          point?.let { doubleArrayOf(it[0].toDouble(), it[1].toDouble(), it[2].toDouble()) },
        )
        scopeRef()
          .dispatch(
            "onMeshClick",
            "mesh" to clip(meshName ?: nodeName ?: ""),
            "nodeIndex" to nodeIndex,
            "hitX" to (point?.getOrNull(0)?.toDouble() ?: 0.0),
            "hitY" to (point?.getOrNull(1)?.toDouble() ?: 0.0),
            "hitZ" to (point?.getOrNull(2)?.toDouble() ?: 0.0),
            "hitNX" to 0.0,
            "hitNY" to 0.0,
            "hitNZ" to 0.0,
          )
      }

      override fun onInstanceClick(instanceId: Int, point: FloatArray?) {
        val name = simBridge?.instanceName(instanceId) ?: return
        sim?.selectInstance(
          name,
          point?.let { doubleArrayOf(it[0].toDouble(), it[1].toDouble(), it[2].toDouble()) },
        )
      }

      override fun onCameraChange(change: ThreeLiveCameraChange) {
        // Report once the camera settles, like the web view (150 ms).
        pendingCamera = change
        main.removeCallbacks(cameraFlush)
        main.postDelayed(cameraFlush, CAMERA_SETTLE_MS)
      }

      override fun onInteractivityEvent(eventId: String, payloadJson: String) {
        scopeRef()
          .dispatch(
            "onInteractivityEvent",
            "event" to clip(eventId),
            "payload" to clip(payloadJson),
          )
      }

      override fun onGesture(event: XRHandGestureEvent) {
        scopeRef()
          .dispatch(
            "onGesture",
            "hand" to event.hand,
            "gesture" to event.gesture.wireName,
            "confidence" to event.confidence,
          )
      }

      override fun onLongPress(
        nodeIndex: Int,
        nodeName: String?,
        meshName: String?,
        pressed: Boolean,
      ) {
        val trait = holdToAskTrait(nodeIndex) ?: return
        val controller = ensureGemini() ?: return
        val hold = holdToAsk ?: createHoldToAsk(controller)
        if (pressed) {
          hold.begin(meshName ?: nodeName, trait)
        } else {
          hold.end()
        }
      }
    }

  private fun applyRendererPostProcess(
    r: ThreeLiveRenderer,
    cfg: ThreeLiveConfig,
    prev: ThreeLiveConfig?,
    force: Boolean,
  ) {
    if (force || prev == null || cfg.toneMapping != prev.toneMapping) {
      r.setToneMapping(cfg.toneMapping)
    }
    val bloomChanged =
      prev == null ||
        cfg.bloom != prev.bloom ||
        cfg.bloomStrength != prev.bloomStrength ||
        cfg.bloomExplicitlyDisabled != prev.bloomExplicitlyDisabled
    if ((force && (cfg.bloom || cfg.bloomExplicitlyDisabled)) || (!force && bloomChanged)) {
      try {
        r.javaClass
          .getMethod("setBloomOptions", java.lang.Boolean.TYPE, java.lang.Float.TYPE)
          .invoke(r, cfg.bloom, cfg.bloomStrength)
      } catch (_: Exception) {}
    }
    val autoExposureChanged =
      prev == null ||
        cfg.exposureAuto != prev.exposureAuto ||
        cfg.exposureMin != prev.exposureMin ||
        cfg.exposureMax != prev.exposureMax ||
        cfg.exposureSpeed != prev.exposureSpeed
    if (force || autoExposureChanged) {
      try {
        r.javaClass
          .getMethod(
            "setAutoExposure",
            java.lang.Boolean.TYPE,
            Double::class.javaObjectType,
            Double::class.javaObjectType,
            Double::class.javaObjectType,
          )
          .invoke(
            r,
            cfg.exposureAuto,
            cfg.exposureMin ?: 0.35,
            cfg.exposureMax ?: 2.5,
            cfg.exposureSpeed ?: 1.5,
          )
      } catch (_: Exception) {}
    }
    if (
      !cfg.exposureAuto &&
        (force || prev == null || cfg.exposure != prev.exposure || prev.exposureAuto)
    ) {
      try {
        val ctrl = r.javaClass.getMethod("getAdaptiveExposureController").invoke(r)
        ctrl?.javaClass
          ?.getMethod("setFixedExposure", java.lang.Double.TYPE)
          ?.invoke(ctrl, cfg.exposure.toDouble())
      } catch (_: Exception) {}
      if (
        !invokeOptionalBool(r, "setExposure", java.lang.Float.TYPE, cfg.exposure) &&
          prev?.exposureAuto == true
      ) {
        invokeOptionalNoArg(r, "applyDaylight")
      }
    }
    if (force || prev == null || cfg.cameraLensShift != prev.cameraLensShift) {
      invokeOptional(r, "setCameraLensShift", java.lang.Float.TYPE, cfg.cameraLensShift)
    }
    if (
      force ||
        prev == null ||
        cfg.shadowIntensity != prev.shadowIntensity ||
        cfg.shadowSoftness != prev.shadowSoftness
    ) {
      // The renderer has no setShadow(Float, Float) yet; call it by name so one that does gets it.
      try {
        r.javaClass
          .getMethod("setShadow", java.lang.Float.TYPE, java.lang.Float.TYPE)
          .invoke(r, cfg.shadowIntensity, cfg.shadowSoftness)
      } catch (_: Exception) {}
    }
    val contactShadowsChanged =
      prev != null &&
        (cfg.screenSpaceContactShadows != prev.screenSpaceContactShadows ||
          cfg.screenSpaceContactShadowDistance != prev.screenSpaceContactShadowDistance ||
          cfg.screenSpaceContactShadowIntensity != prev.screenSpaceContactShadowIntensity)
    if (
      contactShadowsChanged ||
        ((force || prev == null) && cfg.screenSpaceContactShadows !in setOf("", "off"))
    ) {
      r.setScreenSpaceContactShadows(
        mode = cfg.screenSpaceContactShadows.ifEmpty { "off" },
        distance = cfg.screenSpaceContactShadowDistance ?: 0.3f,
        intensity = cfg.screenSpaceContactShadowIntensity ?: 0.55f,
      )
    }
    val aoChanged =
      prev == null ||
        cfg.ambientOcclusion != prev.ambientOcclusion ||
        cfg.ambientOcclusionIntensity != prev.ambientOcclusionIntensity ||
        cfg.ambientOcclusionRadius != prev.ambientOcclusionRadius ||
        cfg.ambientOcclusionQuality != prev.ambientOcclusionQuality
    if (cfg.ambientOcclusion.isNotEmpty() && (force || aoChanged)) {
      r.setAmbientOcclusion(
        mode = cfg.ambientOcclusion,
        intensity = cfg.ambientOcclusionIntensity ?: 1.0f,
        radius = cfg.ambientOcclusionRadius ?: 0.3f,
        quality = cfg.ambientOcclusionQuality,
      )
    }
  }

  private fun stepRendererAutoExposure(r: ThreeLiveRenderer, dt: Double, camPos: FloatArray?) {
    if (stepAutoExposureRenderer !== r) {
      stepAutoExposureRenderer = r
      stepAutoExposureMethod =
        try {
          r.javaClass.getMethod(
            "stepAdaptiveExposure",
            java.lang.Double.TYPE,
            FloatArray::class.java,
          )
        } catch (_: Exception) {
          null
        }
    }
    try {
      stepAutoExposureMethod?.invoke(r, dt, camPos)
    } catch (_: Exception) {}
  }

  private fun invokeOptional(target: Any, name: String, paramType: Class<*>, arg: Any?) {
    invokeOptionalBool(target, name, paramType, arg)
  }

  private fun invokeOptionalBool(
    target: Any,
    name: String,
    paramType: Class<*>,
    arg: Any?,
  ): Boolean {
    return try {
      target.javaClass.getMethod(name, paramType).invoke(target, arg)
      true
    } catch (_: Exception) {
      false
    }
  }

  private fun invokeOptionalNoArg(target: Any, name: String) {
    try {
      target.javaClass.getMethod(name).invoke(target)
    } catch (_: Exception) {}
  }

  private fun invokeOptionalNoArgBool(target: Any, name: String): Boolean {
    return try {
      target.javaClass.getMethod(name).invoke(target)
      true
    } catch (_: Exception) {
      false
    }
  }

  private fun clearFallbackSelectionOutlines(r: ThreeLiveRenderer) {
    for (id in fallbackSelectionMeshIds) {
      r.removeDynamicMesh(id)
    }
    fallbackSelectionMeshIds.clear()
  }

  private fun applySelectionAndOutline(
    b: ThreeLiveRuntimeBinding,
    r: ThreeLiveRenderer,
    cfg: ThreeLiveConfig,
    force: Boolean,
  ) {
    val outlineSpec =
      cfg.outlineSpec.ifEmpty { if (cfg.outline) "true" else "" }
    val key = "${cfg.selectedMeshes}|$outlineSpec|${cfg.outlineSelected}|${cfg.outlineColor}"
    if (!force && key == appliedSelectionOutlineKey) return
    appliedSelectionOutlineKey = key
    val indices = b.session.resolveSelectedNodeIndices(cfg.selectedMeshes).sorted().toIntArray()
    val nativeHandled =
      try {
        r.javaClass
          .getMethod("setSelectedNodes", IntArray::class.java)
          .invoke(r, indices)
        r.javaClass
          .getMethod(
            "setOutlineOptions",
            String::class.java,
            java.lang.Boolean.TYPE,
            String::class.java,
          )
          .invoke(r, outlineSpec, cfg.outlineSelected, cfg.outlineColor)
        true
      } catch (_: Exception) {
        false
      }
    clearFallbackSelectionOutlines(r)
    if (nativeHandled || indices.isEmpty()) return
    val lowerOutline = outlineSpec.trim().lowercase()
    if (lowerOutline == "false" || lowerOutline == "0" || lowerOutline == "none") return
    val colorHex =
      Regex("#[0-9a-fA-F]{3,6}").find(outlineSpec)?.value ?: cfg.outlineColor
    val rgba = parseHexColorRgba(colorHex, floatArrayOf(0.22f, 0.74f, 0.97f, 1f))
    val world = DoubleArray(16)
    val corners = Array(8) { DoubleArray(3) }
    val edges =
      intArrayOf(
        0, 1, 1, 3, 3, 2, 2, 0,
        4, 5, 5, 7, 7, 6, 6, 4,
        0, 4, 1, 5, 2, 6, 3, 7,
      )
    for (nodeIdx in indices) {
      val meshIdx = b.scene.nodeMesh.getOrNull(nodeIdx) ?: continue
      val mb = b.scene.meshBounds.getOrNull(meshIdx) ?: continue
      if (mb.size < 6 || !b.session.nodeWorldMatrix(nodeIdx, world)) continue
      var ci = 0
      for (dx in 0..1) {
        val x = if (dx == 0) mb[0] else mb[3]
        for (dy in 0..1) {
          val y = if (dy == 0) mb[1] else mb[4]
          for (dz in 0..1) {
            val z = if (dz == 0) mb[2] else mb[5]
            XRSpatialMath.transformPoint(world, x, y, z, corners[ci++])
          }
        }
      }
      val diag =
        Math.sqrt(
          (corners[7][0] - corners[0][0]).let { it * it } +
            (corners[7][1] - corners[0][1]).let { it * it } +
            (corners[7][2] - corners[0][2]).let { it * it }
        )
      val halfW = (diag * 0.008).coerceIn(0.004, 0.04)
      val pos = FloatArray(12 * 8 * 3)
      val idxArr = IntArray(12 * 36)
      var vp = 0
      var ip = 0
      for (e in 0 until 12) {
        val a = corners[edges[e * 2]]
        val c = corners[edges[e * 2 + 1]]
        val ex = c[0] - a[0]
        val ey = c[1] - a[1]
        val ez = c[2] - a[2]
        val elen = Math.sqrt(ex * ex + ey * ey + ez * ez)
        if (elen < 1e-6) continue
        val ux = ex / elen
        val uy = ey / elen
        val uz = ez / elen
        var rx = -uz
        var ry = 0.0
        var rz = ux
        var rlen = Math.sqrt(rx * rx + rz * rz)
        if (rlen < 1e-4) {
          rx = 1.0
          ry = 0.0
          rz = 0.0
          rlen = 1.0
        }
        rx = (rx / rlen) * halfW
        rz = (rz / rlen) * halfW
        val bx = (uy * rz - uz * ry)
        val by = (uz * rx - ux * rz)
        val bz = (ux * ry - uy * rx)
        val blen = Math.sqrt(bx * bx + by * by + bz * bz).coerceAtLeast(1e-6)
        val sx = (bx / blen) * halfW
        val sy = (by / blen) * halfW
        val sz = (bz / blen) * halfW
        val baseV = vp / 3
        val endPts = arrayOf(a, c)
        val signs = arrayOf(doubleArrayOf(-1.0, -1.0), doubleArrayOf(1.0, -1.0), doubleArrayOf(1.0, 1.0), doubleArrayOf(-1.0, 1.0))
        for (ep in endPts) {
          for (sg in signs) {
            pos[vp++] = (ep[0] + rx * sg[0] + sx * sg[1]).toFloat()
            pos[vp++] = (ep[1] + ry * sg[0] + sy * sg[1]).toFloat()
            pos[vp++] = (ep[2] + rz * sg[0] + sz * sg[1]).toFloat()
          }
        }
        val tris =
          intArrayOf(
            0, 1, 5, 0, 5, 4,
            1, 2, 6, 1, 6, 5,
            2, 3, 7, 2, 7, 6,
            3, 0, 4, 3, 4, 7,
            0, 3, 2, 0, 2, 1,
            4, 5, 6, 4, 6, 7,
          )
        for (t in tris) idxArr[ip++] = baseV + t
      }
      if (ip > 0) {
        val meshId = r.addDynamicMesh(pos.copyOf(vp), null, idxArr.copyOf(ip), rgba)
        if (meshId >= 0) fallbackSelectionMeshIds.add(meshId)
      }
    }
  }

  private fun applyStudioConfig(
    b: ThreeLiveRuntimeBinding,
    r: ThreeLiveRenderer,
    cfg: ThreeLiveConfig,
    prev: ThreeLiveConfig,
    force: Boolean,
  ) {
    if (force || cfg.quality != prev.quality) {
      if (cfg.quality.isNotEmpty()) {
        b.session.setQualityPreset(cfg.quality)
        invokeOptional(r, "setQualityPreset", String::class.java, cfg.quality)
      }
    }
    if (force || cfg.maxLocalShadowLights != prev.maxLocalShadowLights) {
      cfg.maxLocalShadowLights?.let {
        b.session.setMaxLocalShadowLights(it)
        invokeOptional(r, "setMaxLocalShadowLights", java.lang.Integer.TYPE, it)
      }
    }
    if (force || cfg.maxActiveLocalLights != prev.maxActiveLocalLights) {
      if (cfg.maxActiveLocalLights != null || !force) {
        b.session.setMaxActiveLocalLights(cfg.maxActiveLocalLights)
      }
    }
    val daylightChanged =
      force ||
        cfg.timeOfDay != prev.timeOfDay ||
        cfg.mood != prev.mood ||
        cfg.sunAzimuth != prev.sunAzimuth ||
        cfg.daylightLamps != prev.daylightLamps ||
        cfg.sky != prev.sky ||
        cfg.skyClouds != prev.skyClouds ||
        cfg.iblNeutrality != prev.iblNeutrality ||
        cfg.solarLatitude != prev.solarLatitude ||
        cfg.solarLongitude != prev.solarLongitude ||
        cfg.solarDate != prev.solarDate ||
        cfg.solarTz != prev.solarTz ||
        cfg.northYaw != prev.northYaw ||
        cfg.fog != prev.fog
    if (daylightChanged) {
      if (force && cfg.timeOfDay.isNotEmpty() || cfg.timeOfDay != prev.timeOfDay) {
        invokeOptional(r, "setTimeOfDay", String::class.java, cfg.timeOfDay.ifEmpty { null })
      }
      if (force && cfg.mood.isNotEmpty() || cfg.mood != prev.mood) {
        invokeOptional(r, "setMood", String::class.java, cfg.mood.ifEmpty { null })
      }
      cfg.sunAzimuth?.let {
        if (force || cfg.sunAzimuth != prev.sunAzimuth) {
          invokeOptional(r, "setSunAzimuth", java.lang.Double.TYPE, it)
        }
      }
      if (force && cfg.daylightLamps.isNotEmpty() || cfg.daylightLamps != prev.daylightLamps) {
        invokeOptional(
          r,
          "setDaylightLamps",
          String::class.java,
          cfg.daylightLamps.ifEmpty { null },
        )
      }
      val hasSkyOverride =
        cfg.sky.isNotEmpty() || cfg.skyClouds != null || cfg.iblNeutrality != null
      if (hasSkyOverride || (!force && (prev.sky.isNotEmpty() || prev.skyClouds != null || prev.iblNeutrality != null))) {
        val baseSky = b.scene.sceneSky
        val skyOpts =
          if (cfg.sky.equals("none", ignoreCase = true)) {
            null
          } else if (hasSkyOverride) {
            val mode =
              DaylightController.parseSkyMode(cfg.sky.ifEmpty { null })
                ?: baseSky?.mode
                ?: com.google.threelive.SkyMode.ATMOSPHERIC
            SkyOptions(
              mode = mode,
              clouds = cfg.skyClouds ?: baseSky?.clouds,
              iblNeutrality = cfg.iblNeutrality ?: baseSky?.iblNeutrality,
              iblGroundLift = baseSky?.iblGroundLift,
            )
          } else {
            baseSky
          }
        invokeOptional(r, "setSkyOptions", SkyOptions::class.java, skyOpts)
      }
      val hasSolarOverride =
        cfg.solarLatitude != null ||
          cfg.solarLongitude != null ||
          cfg.solarDate.isNotEmpty() ||
          cfg.solarTz != null ||
          cfg.northYaw != null
      if (hasSolarOverride) {
        val baseSolar = b.scene.sceneSolar
        val lat = cfg.solarLatitude ?: baseSolar?.latitude
        if (lat != null) {
          val solarOpts =
            SolarOptions(
              latitude = lat,
              longitude = cfg.solarLongitude ?: baseSolar?.longitude,
              date = cfg.solarDate.ifEmpty { baseSolar?.date },
              timeOfDay = baseSolar?.timeOfDay,
              tzOffsetHours = cfg.solarTz ?: baseSolar?.tzOffsetHours,
              northYawDeg = cfg.northYaw ?: baseSolar?.northYawDeg,
              timeOfDayEvent = baseSolar?.timeOfDayEvent,
            )
          invokeOptional(r, "setSolarOptions", SolarOptions::class.java, solarOpts)
        }
      }
      if (force && cfg.fog.isNotEmpty() || cfg.fog != prev.fog) {
        val fogOpts =
          if (cfg.fog.equals("off", ignoreCase = true) || cfg.fog.isEmpty()) null
          else DaylightController.parseFog(cfg.fog)
        invokeOptional(r, "setFogOptions", FogOptions::class.java, fogOpts)
      }
      if (
        !force ||
          cfg.timeOfDay.isNotEmpty() ||
          cfg.mood.isNotEmpty() ||
          hasSkyOverride ||
          hasSolarOverride ||
          cfg.fog.isNotEmpty()
      ) {
        invokeOptionalNoArg(r, "applyDaylight")
      }
    }
    if (force || cfg.cutaway != prev.cutaway) {
      val cut = cfg.cutaway.trim().lowercase()
      val enabled = cut != "off" && cut != "false" && cut != "none"
      b.session.cutawayEnabled = enabled
    }
    var layersChanged = false
    layers?.let { lc ->
      if (
        cfg.hiddenLayers != appliedHiddenLayers ||
          cfg.soloLayer != appliedSoloLayer ||
          (force && (cfg.hiddenLayers.isNotEmpty() || cfg.soloLayer.isNotEmpty()))
      ) {
        appliedHiddenLayers = cfg.hiddenLayers
        appliedSoloLayer = cfg.soloLayer
        lc.applyAttributes(hiddenLayers = cfg.hiddenLayers, soloLayer = cfg.soloLayer)
        layersChanged = true
      }
    }
    applyHiddenMeshes(b, cfg.hiddenMeshes, force || layersChanged)
    walkthrough?.let { wt ->
      val wtChanged =
        force ||
          cfg.navigation != prev.navigation ||
          cfg.walkFov != prev.walkFov ||
          cfg.collision != prev.collision ||
          cfg.collisionMaxMeshTris != prev.collisionMaxMeshTris ||
          cfg.interactDistance != prev.interactDistance ||
          cfg.autoOpenDoors != prev.autoOpenDoors ||
          cfg.bookmarksUi != prev.bookmarksUi
      if (wtChanged) {
        val attrs = HashMap<String, String?>()
        attrs["navigation"] = cfg.navigation.ifEmpty { "orbit" }
        if (cfg.walkFov.isNotEmpty()) attrs["walk-fov"] = cfg.walkFov
        attrs["collision"] = cfg.collision.ifEmpty { "auto" }
        cfg.collisionMaxMeshTris?.let { attrs["collision-max-mesh-tris"] = it.toString() }
        cfg.interactDistance?.let { attrs["interact-distance"] = it.toString() }
        attrs["auto-open-doors"] = cfg.autoOpenDoors.toString()
        attrs["bookmarks-ui"] = cfg.bookmarksUi.toString()
        val wasOrbit = wt.mode == WalkthroughNavigationMode.ORBIT
        wt.applyAttributes(attrs)
        if (!wasOrbit && wt.mode == WalkthroughNavigationMode.ORBIT) {
          r.setCameraFollow(null, 0.0, 0.0, false)
        }
        val flying = wt.mode == WalkthroughNavigationMode.FLY
        if (wt.mode != appliedNavMode || flying != appliedNavFlying) {
          appliedNavMode = wt.mode
          appliedNavFlying = flying
          scopeRef()
            .dispatch(
              "onNavigationChange",
              "mode" to wt.mode.name.lowercase(),
              "flying" to flying,
            )
        }
      }
      if (cfg.bookmarkName.isNotEmpty() && cfg.bookmarkName != appliedBookmarkName) {
        appliedBookmarkName = cfg.bookmarkName
        if (wt.goToBookmark(cfg.bookmarkName)) {
          val bms = wt.getBookmarks()
          val idx = bms.indexOfFirst { it.name.equals(cfg.bookmarkName, ignoreCase = true) }
          val resolvedName = if (idx >= 0) bms[idx].name else cfg.bookmarkName
          val bmShift =
            if (idx >= 0) {
              runCatching {
                val getter =
                  bms[idx].javaClass.methods.firstOrNull {
                    it.name == "getLensShift" && it.parameterCount == 0
                  }
                (getter?.invoke(bms[idx]) as? Number)?.toDouble()?.takeIf { it.isFinite() }
              }.getOrNull()?.coerceIn(-0.35, 0.35) ?: 0.0
            } else {
              0.0
            }
          invokeOptional(r, "setCameraLensShift", java.lang.Float.TYPE, bmShift.toFloat())
          scopeRef()
            .dispatch(
              "onBookmarkChange",
              "index" to idx,
              "name" to clip(resolvedName),
              "lensShift" to bmShift,
            )
        }
      }
    }
    applyCameraAction(r, cfg, cfg.cameraAction)
  }

  private fun applyHiddenMeshes(b: ThreeLiveRuntimeBinding, raw: String, force: Boolean) {
    val trimmed = raw.trim()
    if (!force && trimmed == appliedHiddenMeshesRaw) return
    appliedHiddenMeshesRaw = trimmed
    val next =
      if (trimmed.isEmpty() || trimmed == "[]") emptySet()
      else b.session.resolveSelectedNodeIndices(trimmed)
    var restoredAny = false
    for (idx in appliedHiddenMeshIndices) {
      if (idx !in next) {
        b.session.setNodeVisible(idx, true)
        restoredAny = true
      }
    }
    if (restoredAny) {
      layers?.applyAttributes(hiddenLayers = config.hiddenLayers, soloLayer = config.soloLayer)
    }
    val kept = mutableSetOf<Int>()
    for (idx in next) {
      if (idx in appliedHiddenMeshIndices) {
        b.session.setNodeVisible(idx, false)
        kept.add(idx)
      } else if (b.session.isNodeVisible(idx)) {
        b.session.setNodeVisible(idx, false)
        kept.add(idx)
      }
    }
    appliedHiddenMeshIndices.clear()
    appliedHiddenMeshIndices.addAll(kept)
  }

  private fun applyCameraAction(r: ThreeLiveRenderer, cfg: ThreeLiveConfig, raw: String) {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return
    val obj =
      try {
        JSONObject(trimmed)
      } catch (_: Exception) {
        return
      }
    val rev = obj.opt("rev")?.takeUnless { it == JSONObject.NULL }?.toString() ?: ""
    if (rev.isEmpty() || rev == appliedCameraActionRev) return
    appliedCameraActionRev = rev
    val wt = walkthrough
    val eyeHeight =
      if (obj.has("eyeHeight") && !obj.isNull("eyeHeight")) {
        obj.optDouble("eyeHeight", Double.NaN).takeIf { it.isFinite() }?.coerceIn(0.4, 4.0)
      } else {
        null
      }
    if (eyeHeight != null && wt != null) {
      wt.applyAttributes(mapOf("eye-height" to "${eyeHeight}m"))
    }
    val orbitStr = obj.optString("orbit", "").trim()
    val targetStr = obj.optString("target", "").trim()
    if (orbitStr.isNotEmpty() || targetStr.isNotEmpty()) {
      var opts = cfg.cameraOptions
      if (orbitStr.isNotEmpty()) opts = opts.copy(cameraOrbit = orbitStr)
      if (targetStr.isNotEmpty()) opts = opts.copy(cameraTarget = targetStr)
      r.setCameraOptions(effectiveCameraOptions(opts))
    }
    val eyeArr = obj.optJSONArray("eyePosition")
    val level = obj.optBoolean("level", false)
    if (eyeArr != null && eyeArr.length() >= 3 && wt != null) {
      val ex = eyeArr.optDouble(0, Double.NaN)
      val ey = eyeArr.optDouble(1, Double.NaN)
      val ez = eyeArr.optDouble(2, Double.NaN)
      if (ex.isFinite() && ey.isFinite() && ez.isFinite()) {
        val eh = eyeHeight ?: wt.config.eyeHeight
        val yaw =
          if (obj.has("yawDeg") && !obj.isNull("yawDeg")) {
            obj.optDouble("yawDeg", Double.NaN).takeIf { it.isFinite() }
          } else {
            null
          }
        val pitch =
          if (obj.has("pitchDeg") && !obj.isNull("pitchDeg")) {
            obj.optDouble("pitchDeg", Double.NaN).takeIf { it.isFinite() }
          } else {
            null
          }
        wt.teleportTo(ex, ey - eh, ez, yaw, pitch)
        if (level) wt.levelPitch()
      }
    } else if (level && wt != null && wt.mode != WalkthroughNavigationMode.ORBIT) {
      wt.levelPitch()
    }
    if (obj.optBoolean("jump", false)) {
      invokeOptionalNoArg(r, "jumpCameraToGoal")
    }
  }

  private fun readOrbitTarget(r: Any?): String {
    if (r == null) return ""
    return try {
      val orbit = r.javaClass.getMethod("getOrbit").invoke(r) ?: return ""
      val buf = DoubleArray(3)
      val out =
        orbit.javaClass.getMethod("target", DoubleArray::class.java).invoke(orbit, buf)
          as? DoubleArray ?: buf
      if (out.size < 3 || !out[0].isFinite() || !out[1].isFinite() || !out[2].isFinite()) ""
      else String.format(java.util.Locale.US, "%.4fm %.4fm %.4fm", out[0], out[1], out[2])
    } catch (_: Exception) {
      ""
    }
  }

  fun dispatchError(message: String, stage: String) {
    scopeRef()
      .dispatch(
        "onError",
        "message" to clip(message.ifBlank { "Failed to load scene" }),
        "stage" to clip(stage.ifBlank { "load" }),
      )
  }

  private fun dispatchSceneLoaded(meta: ThreeLiveSceneMetadata) {
    if (meta.threeLiveJson.isNotEmpty() && meta.threeLiveJson != "{}") {
      lastSceneThreeLive = MiniJson.parseObjectOrNull(meta.threeLiveJson)
    } else {
      lastSceneThreeLive = null
    }
    scopeRef()
      .dispatch(
        "onSceneLoaded",
        "hasWalkable" to meta.hasWalkable,
        "hasBookmarks" to meta.hasBookmarks,
        "bookmarkNamesJson" to clip(meta.bookmarkNamesJson),
        "hasSolar" to meta.hasSolar,
        "solarMetaJson" to clip(meta.solarMetaJson),
        "layerNamesJson" to clip(meta.layerNamesJson),
        "meshCount" to meta.meshCount,
        "triCount" to meta.triCount,
        "cameraTarget" to readOrbitTarget(renderer),
        "threeLiveJson" to clip(meta.threeLiveJson),
        "detectedPluginsJson" to meta.detectedPluginsJson,
      )
  }

  private fun dispatchLayersChange(infos: List<LayerInfo>, solo: String) {
    val payload =
      infos.map { mapOf("name" to it.name, "visible" to it.visible, "meshCount" to it.meshCount) }
    scopeRef()
      .dispatch(
        "onLayersChange",
        "layersJson" to clip(MiniJson.stringify(payload)),
        "solo" to clip(solo),
      )
  }

  private fun dispatchEditResult(
    fallbackOp: String,
    receipt: SceneEditReceipt?,
    error: String = "",
  ) {
    if (receipt == null) {
      scopeRef()
        .dispatch(
          "onEditResult",
          "revision" to -1,
          "op" to clip(fallbackOp),
          "status" to "error",
          "applied" to false,
          "undoDepth" to 0,
          "reclaimedBytes" to 0,
          "error" to clip(error),
          "warningsJson" to "[]",
        )
      return
    }
    scopeRef()
      .dispatch(
        "onEditResult",
        "revision" to receipt.revision,
        "op" to clip(receipt.op.name.lowercase()),
        "status" to clip(receipt.status.name.lowercase()),
        "applied" to receipt.applied,
        "undoDepth" to receipt.undoDepth,
        "reclaimedBytes" to (receipt.reclaimedBytes ?: 0),
        "error" to clip(receipt.errors.joinToString("; ")),
        "warningsJson" to clip(MiniJson.stringify(receipt.warnings)),
      )
  }

  private fun triggerPhotoCapture(
    revStr: String,
    rawOptions: String,
    emitEvent: Boolean = true,
    explicitStore: com.google.aetherux.render.StateStore? = null,
    onResult: ((Result<Map<String, Any?>>) -> Unit)? = null,
  ) {
    val rev = revStr.toDoubleOrNull()?.toInt() ?: 0
    val r = renderer
    if (r == null) {
      if (emitEvent) {
        dispatchPhotoCaptured(rev, "", "", 0, 0, 30.0, emptyList(), "3D renderer is not ready")
      }
      onResult?.invoke(Result.failure(IllegalStateException("3D renderer is not ready")))
      return
    }
    val parsed = if (rawOptions.isNotBlank()) MiniJson.parseObjectOrNull(rawOptions) else null
    val scale = (parsed?.get("scale") as? Number)?.toDouble()?.takeIf { it > 0.0 } ?: 2.0
    val maxDim = (parsed?.get("maxDimension") as? Number)?.toInt()?.takeIf { it > 0 } ?: 2048
    val opts =
      CapturePhotoOptions(
        scale = scale,
        maxDimension = maxDim,
        format = CapturePhotoFormat.PNG,
      )
    val fovDeg =
      finiteDouble(
        if (appliedNavMode != WalkthroughNavigationMode.ORBIT) {
          config.walkFov.removeSuffix("deg").trim().toDoubleOrNull() ?: 70.0
        } else {
          readOrbitFov(r)
            ?: (config.fieldOfView.removeSuffix("deg").trim().toDoubleOrNull() ?: 30.0)
        },
        if (appliedNavMode != WalkthroughNavigationMode.ORBIT) 70.0 else 30.0,
      )
    val hidden =
      config.hiddenLayers
        .split(",")
        .map { it.trim() }
        .filter { it.isNotEmpty() }
        .toSet()
    val cues =
      if (hidden.isEmpty()) lastSceneCueNames
      else lastSceneCueNames.filterNot { it in hidden }
    val walkPoseMap: Map<String, Any?>? =
      walkthrough?.takeIf { it.mode != WalkthroughNavigationMode.ORBIT }?.let { wt ->
        val eye = wt.pose.eyePosition()
        linkedMapOf(
          "eyePosition" to
            listOf(
              finiteDouble(eye[0], 0.0),
              finiteDouble(eye[1], 0.0),
              finiteDouble(eye[2], 0.0),
            ),
          "yawDeg" to finiteDouble(wt.pose.yawDeg, 0.0),
          "pitchDeg" to finiteDouble(wt.pose.pitchDeg, 0.0),
          "eyeHeight" to finiteDouble(wt.config.eyeHeight, 0.0),
        )
      }
    val walkPoseJson = if (walkPoseMap != null) MiniJson.stringify(walkPoseMap) else ""
    val scopeSnapshot = scopeRef()
    val blobStore =
      explicitStore
        ?: if (
          scopeSnapshot.isTrusted &&
            !scopeSnapshot.isMcpGuest &&
            scopeSnapshot.viewportState?.sessionOrigin == null
        ) {
          scopeSnapshot.stateStore
        } else {
          null
        }
    r.capturePhoto(opts) { photo ->
      if (photo == null || photo.bytes.isEmpty()) {
        main.post {
          if (emitEvent) {
            dispatchPhotoCaptured(
              rev,
              "",
              "",
              0,
              0,
              fovDeg,
              cues,
              "Photo capture unavailable",
              walkPoseJson,
            )
          }
          onResult?.invoke(Result.failure(IllegalStateException("Photo capture unavailable")))
        }
        return@capturePhoto
      }
      val blobResult =
        if (blobStore != null) {
          runCatching {
            com.google.aetherux.render.AetherBlobRegistry.register(
              store = blobStore,
              data = photo.bytes,
              mimeType = "image/png",
              name = "photo.png",
              context = context.applicationContext ?: context,
              owner =
                com.google.aetherux.render.BlobOwner(
                  isTrusted = true,
                  isMcpGuest = false,
                  sessionOrigin = null,
                ),
            )
          }
        } else {
          null
        }
      val pathResult =
        if (emitEvent) {
          runCatching {
            val dir = java.io.File(context.cacheDir, "studio_photos").apply { mkdirs() }
            val out = java.io.File(dir, "photo_${System.currentTimeMillis()}_$rev.png")
            out.writeBytes(photo.bytes)
            out.absolutePath
          }
        } else {
          null
        }
      main.post {
        val blobHandle = blobResult?.getOrNull()
        if (emitEvent && pathResult != null) {
          pathResult
            .onSuccess { path ->
              dispatchPhotoCaptured(
                rev,
                path,
                blobHandle?.blobId ?: "",
                photo.width,
                photo.height,
                fovDeg,
                cues,
                "",
                walkPoseJson,
              )
            }
            .onFailure { err ->
              dispatchPhotoCaptured(
                rev,
                "",
                blobHandle?.blobId ?: "",
                0,
                0,
                fovDeg,
                cues,
                err.message ?: "Failed to save captured photo",
                walkPoseJson,
              )
            }
        }
        if (onResult != null) {
          if (blobHandle != null) {
            onResult(
              Result.success(
                linkedMapOf(
                  "blobId" to blobHandle.blobId,
                  "mimeType" to blobHandle.mimeType,
                  "byteLength" to blobHandle.byteLength,
                  "width" to photo.width,
                  "height" to photo.height,
                  "fovDeg" to fovDeg,
                  "visibleNames" to cues,
                  "walkPose" to walkPoseMap,
                )
              )
            )
          } else {
            val err =
              blobResult?.exceptionOrNull()
                ?: IllegalStateException("Failed to register captured photo blob")
            onResult(Result.failure(err))
          }
        }
      }
    }
  }

  private fun dispatchPhotoCaptured(
    revision: Int,
    filePath: String,
    blobId: String,
    width: Int,
    height: Int,
    fovDeg: Double,
    visibleNames: List<String>,
    error: String,
    walkPoseJson: String = "",
  ) {
    scopeRef()
      .dispatch(
        "onPhotoCaptured",
        "revision" to revision,
        "filePath" to clip(filePath),
        "blobId" to clip(blobId),
        "width" to width,
        "height" to height,
        "fovDeg" to fovDeg,
        "visibleNamesJson" to clip(MiniJson.stringify(visibleNames)),
        "walkPoseJson" to clip(walkPoseJson),
        "error" to clip(error),
      )
  }

  override val viewId: String
    get() = config.id

  override val appContext: Context?
    get() = context.applicationContext ?: context

  private fun finiteDouble(v: Double, fallback: Double): Double = if (v.isFinite()) v else fallback

  private fun readOrbitState(r: Any?): OrbitCameraState? {
    if (r == null) return null
    return try {
      r.javaClass.getMethod("getOrbit").invoke(r) as? OrbitCameraState
    } catch (_: Exception) {
      null
    }
  }

  private fun readOrbitFov(r: Any?): Double? =
    readOrbitState(r)?.fieldOfViewDeg?.takeIf { it.isFinite() }

  private fun fmtOrbitNum(v: Double): String {
    val rounded = Math.rint(v * 10000.0) / 10000.0
    val clean = if (rounded == 0.0) 0.0 else rounded
    return if (clean == Math.floor(clean) && Math.abs(clean) < 1e9) {
      clean.toLong().toString()
    } else {
      String.format(java.util.Locale.ROOT, "%.4f", clean).trimEnd('0').trimEnd('.')
    }
  }

  override fun readCamera(): Map<String, Any?> {
    val r = renderer
    var orbitStr = "0deg 90deg 3m"
    val defaultFov = if (appliedNavMode != WalkthroughNavigationMode.ORBIT) 70.0 else 30.0
    var fovDeg =
      finiteDouble(
        if (appliedNavMode != WalkthroughNavigationMode.ORBIT) {
          config.walkFov.removeSuffix("deg").trim().toDoubleOrNull() ?: 70.0
        } else {
          config.fieldOfView.removeSuffix("deg").trim().toDoubleOrNull() ?: 30.0
        },
        defaultFov,
      )
    val orbit = readOrbitState(r)
    if (orbit != null) {
      val theta = orbit.theta
      val phi = orbit.phi
      val dist = orbit.distance
      if (theta.isFinite() && phi.isFinite() && dist.isFinite()) {
        val thetaDeg = ((theta * 180.0 / Math.PI) % 360.0 + 360.0) % 360.0
        val phiDeg = 90.0 - phi * 180.0 / Math.PI
        orbitStr = "${fmtOrbitNum(thetaDeg)}deg ${fmtOrbitNum(phiDeg)}deg ${fmtOrbitNum(dist)}m"
      }
      if (appliedNavMode == WalkthroughNavigationMode.ORBIT && orbit.fieldOfViewDeg.isFinite()) {
        fovDeg = orbit.fieldOfViewDeg
      }
    }
    val target = readOrbitTarget(r).ifEmpty { "0.0000m 0.0000m 0.0000m" }
    val navMode = appliedNavMode.name.lowercase(java.util.Locale.ROOT)
    val out = linkedMapOf<String, Any?>(
      "orbit" to orbitStr,
      "target" to target,
      "fovDeg" to finiteDouble(fovDeg, defaultFov),
      "lensShift" to finiteDouble(config.cameraLensShift.toDouble(), 0.0),
      "navigationMode" to navMode,
    )
    walkthrough?.takeIf { it.mode != WalkthroughNavigationMode.ORBIT }?.let { wt ->
      val eye = wt.pose.eyePosition()
      out["walkPose"] = linkedMapOf(
        "eyePosition" to
          listOf(
            finiteDouble(eye[0], 0.0),
            finiteDouble(eye[1], 0.0),
            finiteDouble(eye[2], 0.0),
          ),
        "yawDeg" to finiteDouble(wt.pose.yawDeg, 0.0),
        "pitchDeg" to finiteDouble(wt.pose.pitchDeg, 0.0),
        "eyeHeight" to finiteDouble(wt.config.eyeHeight, 0.0),
      )
    }
    lastSceneThreeLive?.let { out["sceneThreeLive"] = it }
    return out
  }

  override fun getBounds(meshes: Set<String>?): Map<String, Any?> {
    val b = binding ?: throw IllegalStateException("No loaded scene bounds available")
    val scene = b.scene
    val session = b.session
    var minX = Double.POSITIVE_INFINITY
    var minY = Double.POSITIVE_INFINITY
    var minZ = Double.POSITIVE_INFINITY
    var maxX = Double.NEGATIVE_INFINITY
    var maxY = Double.NEGATIVE_INFINITY
    var maxZ = Double.NEGATIVE_INFINITY
    var found = false
    val world = DoubleArray(16)
    val pt = DoubleArray(3)
    for (nodeIdx in 0 until scene.nodeCount) {
      val meshIdx = scene.nodeMesh.getOrNull(nodeIdx) ?: continue
      if (meshIdx < 0) continue
      if (meshes != null) {
        val nodeName = scene.nodeNames.getOrNull(nodeIdx)
        val meshName = scene.meshNames.getOrNull(meshIdx)
        if ((nodeName == null || nodeName !in meshes) &&
          (meshName == null || meshName !in meshes)
        ) {
          continue
        }
      } else if (!session.isEffectivelyVisible(nodeIdx)) {
        continue
      }
      val mb = scene.meshBounds.getOrNull(meshIdx) ?: continue
      if (mb.size < 6 || !session.nodeWorldMatrix(nodeIdx, world)) continue
      for (mask in 0 until 8) {
        val lx = if ((mask and 1) != 0) mb[3] else mb[0]
        val ly = if ((mask and 2) != 0) mb[4] else mb[1]
        val lz = if ((mask and 4) != 0) mb[5] else mb[2]
        XRSpatialMath.transformPoint(world, lx, ly, lz, pt)
        if (pt[0].isFinite() && pt[1].isFinite() && pt[2].isFinite()) {
          if (pt[0] < minX) minX = pt[0]
          if (pt[1] < minY) minY = pt[1]
          if (pt[2] < minZ) minZ = pt[2]
          if (pt[0] > maxX) maxX = pt[0]
          if (pt[1] > maxY) maxY = pt[1]
          if (pt[2] > maxZ) maxZ = pt[2]
          found = true
        }
      }
    }
    if (!found) {
      throw IllegalStateException(
        if (meshes != null) "No matching meshes found for getBounds"
        else "No loaded scene bounds available"
      )
    }
    val sx = maxX - minX
    val sy = maxY - minY
    val sz = maxZ - minZ
    val cx = (minX + maxX) / 2.0
    val cy = (minY + maxY) / 2.0
    val cz = (minZ + maxZ) / 2.0
    val radius = Math.sqrt(sx * sx + sy * sy + sz * sz) / 2.0
    if (!sx.isFinite() || !sy.isFinite() || !sz.isFinite() ||
      !cx.isFinite() || !cy.isFinite() || !cz.isFinite() || !radius.isFinite()
    ) {
      throw IllegalStateException("Scene bounds overflow finite range")
    }
    return linkedMapOf(
      "min" to listOf(minX, minY, minZ),
      "max" to listOf(maxX, maxY, maxZ),
      "center" to listOf(cx, cy, cz),
      "size" to listOf(sx, sy, sz),
      "radius" to radius,
    )
  }

  override fun capturePhoto(
    optionsJson: String,
    store: com.google.aetherux.render.StateStore,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  ) {
    triggerPhotoCapture("0", optionsJson, emitEvent = false, explicitStore = store, onResult = onDone)
  }

  override fun activateAR(): Map<String, Any?> {
    if (!capabilities.camera) {
      throw SecurityException("SecurityError: Capability camera required for activateAR")
    }
    val activated = onActivateAr()
    return linkedMapOf("supported" to activated, "activated" to activated)
  }

  override fun currentGlbBytes(): ByteArray? = editor?.currentGlb ?: lastGlbBytes

  override fun roboticsOp(
    args: Map<String, Any?>,
    store: com.google.aetherux.render.StateStore,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  ) {
    roboticsBridge.handleOp(args, store, onDone)
  }

  override fun animationOp(args: Map<String, Any?>, allowStringCoercion: Boolean): Map<String, Any?> =
    animationBridge.handleOp(args, allowStringCoercion)

  private fun triggerSceneEdit(rawPayload: String, caps: ThreeLiveCapabilities) {
    editJob?.cancel()
    editJob =
      editScope.launch {
        val parsed = MiniJson.parseObjectOrNull(rawPayload)
        if (parsed == null) {
          dispatchEditResult("", null, "Invalid editPayload JSON")
          return@launch
        }
        val opStr = (parsed["op"] as? String ?: "replace").trim().lowercase()
        val ed = editor
        if (ed == null) {
          dispatchEditResult(opStr, null, "No loaded scene to edit")
          return@launch
        }
        try {
          val receipt: SceneEditReceipt =
            when (opStr) {
              "accept" -> ed.acceptNodeEdit()
              "reject" -> ed.rejectNodeEdit()
              "undo" -> ed.undoNodeEdit()
              "compact" -> ed.compact()
              "replace",
              "append",
              "remove" -> {
                val op =
                  when (opStr) {
                    "append" -> SceneEditOp.APPEND
                    "remove" -> SceneEditOp.REMOVE
                    else -> SceneEditOp.REPLACE
                  }
                val replacement: ByteArray? =
                  if (op == SceneEditOp.REMOVE) {
                    null
                  } else {
                    val b64 = parsed["glbBase64"] as? String
                    val url = parsed["glbUrl"] as? String
                    val code = parsed["code"] as? String
                    when {
                      !b64.isNullOrEmpty() -> Base64.decode(b64, Base64.DEFAULT)
                      !url.isNullOrBlank() -> {
                        if (!caps.remoteContent || !caps.network) {
                          throw IllegalStateException(
                            "Capability remote_content and network required for glbUrl edit"
                          )
                        }
                        withContext(Dispatchers.IO) { downloadGlbUrl(url.trim()) }
                          ?: throw IllegalStateException("Failed to fetch edit glbUrl")
                      }
                      !code.isNullOrBlank() -> {
                        if (!caps.scripts) {
                          throw IllegalStateException("Capability scripts required for code edit")
                        }
                        withContext(Dispatchers.IO) {
                          ThreeCompiler.compile(code, capabilities = caps).use { it.toByteArray() }
                        }
                      }
                      else ->
                        throw IllegalArgumentException(
                          "$opStr edit requires glbBase64, glbUrl, or code"
                        )
                    }
                  }
                val targetList = ArrayList<String>()
                when (val rawTarget = parsed["target"]) {
                  is String -> if (rawTarget.isNotEmpty()) targetList.add(rawTarget)
                  is List<*> -> rawTarget.mapNotNullTo(targetList) { it as? String }
                }
                (parsed["targets"] as? List<*>)?.mapNotNullTo(targetList) { it as? String }
                val singleTarget = targetList.firstOrNull() ?: ""
                val extraTargets = if (targetList.size > 1) targetList.drop(1) else emptyList()
                val transform = parseEditTransform(parsed["transform"] as? Map<*, *>)
                val opts =
                  SceneEditOptions(
                    target = singleTarget,
                    replacementTarget = parsed["replacementTarget"] as? String,
                    preserveTransform = (parsed["preserveTransform"] as? Boolean) ?: true,
                    preserveTargetName = (parsed["preserveTargetName"] as? Boolean) ?: true,
                    op = op,
                    parent = parsed["parent"] as? String,
                    transform = transform,
                    copyMaterialFrom = parsed["copyMaterialFrom"] as? String,
                    targets = extraTargets,
                  )
                var rc = ed.previewNodeEdit(replacement, opts)
                if (parsed["autoAccept"] == true && rc.applied) {
                  rc = ed.acceptNodeEdit()
                }
                rc
              }
              else -> throw IllegalArgumentException("Unsupported edit op: $opStr")
            }
          dispatchEditResult(opStr, receipt)
        } catch (e: CancellationException) {
          throw e
        } catch (e: Exception) {
          dispatchEditResult(opStr, null, e.message ?: e.javaClass.simpleName)
        }
      }
  }

  private fun applyVariantIfNeeded(
    b: ThreeLiveRuntimeBinding,
    r: ThreeLiveRenderer,
    variantName: String,
  ) {
    if (variantName == appliedVariantName) return
    appliedVariantName = variantName
    if (b.session.selectVariant(variantName.ifEmpty { null })) {
      for (mi in 0 until b.scene.meshNames.size) {
        val m = b.session.meshPrimitiveMaterial(mi, 0)
        if (m >= 0) {
          val bc = b.session.materialColor(m) ?: continue
          val em = b.session.materialEmissive(m) ?: floatArrayOf(0f, 0f, 0f)
          r.setMaterialFactors(
            m,
            bc,
            em,
            b.session.materialMetallic(m),
            b.session.materialRoughness(m),
          )
        }
      }
      scopeRef()
        .dispatch("onVariantApplied", "variantName" to clip(b.session.activeVariantName ?: ""))
    }
  }

  private fun applyFeatureConfig(f: XRSpatialFeatures, cfg: ThreeLiveConfig) {
    f.paintColor = parseColor(cfg.spatialPaint)
    val sm = cfg.spatialMeasure.trim().lowercase()
    f.measureBoundsEnabled = sm == "bounds" || sm == "true" || sm == "both"
    // Keep 1-finger orbit unlocked by handling two-tap surface picking in onMeshClick instead of
    // letting v2.0.1 pointerDown capture ACTION_DOWN drags.
    f.tapeMeasureEnabled = false
    val nextTape = sm == "tape" || sm == "both"
    if (!nextTape && (tapeMeasureActive || tapePendingStart != null)) {
      tapePendingStart = null
      f.clearMeasurements()
    }
    tapeMeasureActive = nextTape
    f.measureUnit = cfg.measureUnit.ifEmpty { "auto" }
    f.selectedNodeIndices =
      binding?.session?.resolveSelectedNodeIndices(cfg.selectedMeshes) ?: emptySet()
    f.gazeDwellMode =
      when (cfg.gazeDwell.trim().lowercase()) {
        "true",
        "on" -> "on"
        "auto" -> "auto"
        else -> "off"
      }
    f.defaultDwellMs = cfg.dwellTime.coerceIn(250, 10_000)
    f.explodeMode = cfg.explodeMode.ifEmpty { "radial" }
    f.explodeScale = cfg.explodeScale.toDouble().coerceIn(0.0, 10.0)
    f.sectionPlaneSpec = cfg.sectionPlane.ifEmpty { "none" }
    f.setExplode(cfg.explode.toDouble())
    f.persistentAnchorsNamespace =
      if (capabilities.storage) cfg.persistentAnchors.ifEmpty { null } else null
    val loc = cfg.locomotion.trim().lowercase()
    f.locomotionEnabled = loc.isNotEmpty() && loc != "none" && loc != "false"
    f.snapTurnDeg = cfg.snapTurnDeg.toDouble().coerceIn(15.0, 90.0)
    f.comfortVignetteEnabled = cfg.comfortVignette
    if (cfg.peerName.isNotEmpty()) f.peerName = cfg.peerName
    if (cfg.peerColor.isNotEmpty()) f.peerColor = cfg.peerColor
  }

  private fun refineTapeSurfacePoint(pickedNode: Int, rawPoint: FloatArray?): DoubleArray? {
    val fallback =
      if (
        rawPoint != null &&
          rawPoint.size >= 3 &&
          rawPoint[0].isFinite() &&
          rawPoint[1].isFinite() &&
          rawPoint[2].isFinite()
      ) {
        doubleArrayOf(rawPoint[0].toDouble(), rawPoint[1].toDouble(), rawPoint[2].toDouble())
      } else {
        null
      }
    val b = binding ?: return fallback
    val r = renderer ?: return fallback
    if (fallback == null) return null
    val camWorld = FloatArray(16)
    val camProj = FloatArray(16)
    if (!r.cameraMatrices(camWorld, camProj)) return fallback
    val origin =
      doubleArrayOf(camWorld[12].toDouble(), camWorld[13].toDouble(), camWorld[14].toDouble())
    val dir =
      XRSpatialMath.normalizeRayDir(
        doubleArrayOf(
          fallback[0] - origin[0],
          fallback[1] - origin[1],
          fallback[2] - origin[2],
        )
      ) ?: return fallback
    val scene = b.scene
    val session = b.session
    val world = DoubleArray(16)
    val invWorld = DoubleArray(16)
    var bestT = Double.POSITIVE_INFINITY
    var bestPoint: DoubleArray? = null

    fun testNode(node: Int) {
      if (node !in 0 until scene.nodeCount) return
      val bvh = scene.collisionBvhForNode(node) ?: return
      if (!session.isEffectivelyVisible(node) || !session.nodeWorldMatrix(node, world)) return
      if (!XRSpatialMath.mat4Invert(world, invWorld)) return
      val lo =
        XRSpatialMath.transformPoint(invWorld, origin[0], origin[1], origin[2], DoubleArray(3))
      val lf =
        XRSpatialMath.transformPoint(
          invWorld,
          origin[0] + dir[0],
          origin[1] + dir[1],
          origin[2] + dir[2],
          DoubleArray(3),
        )
      val hit =
        bvh.raycastClosest(
          lo[0],
          lo[1],
          lo[2],
          lf[0] - lo[0],
          lf[1] - lo[1],
          lf[2] - lo[2],
          tMin = 1e-4,
          tMax = if (bestT.isFinite()) bestT else 200.0,
          cull = PlanarMirrorOccluderCullMode.DOUBLE,
        ) ?: return
      if (hit.distance < bestT) {
        bestT = hit.distance
        bestPoint =
          doubleArrayOf(
            origin[0] + dir[0] * bestT,
            origin[1] + dir[1] * bestT,
            origin[2] + dir[2] * bestT,
          )
      }
    }

    if (pickedNode in 0 until scene.nodeCount) {
      testNode(pickedNode)
    }
    if (bestPoint == null) {
      for (n in 0 until scene.nodeCount) {
        if (n != pickedNode) testNode(n)
      }
    }
    return bestPoint ?: fallback
  }

  private fun nodeLabel(nodeIndex: Int?): String {
    if (nodeIndex == null || nodeIndex < 0) return ""
    return clip(binding?.scene?.nodeNames?.getOrNull(nodeIndex) ?: "node_$nodeIndex")
  }

  private val featureListener =
    object : XRSpatialFeatures.Listener {
      override fun onHandlesChange(mesh: String, scale: Double, yawDeg: Double) {
        scopeRef()
          .dispatch("onHandlesChange", "mesh" to clip(mesh), "scale" to scale, "yawDeg" to yawDeg)
      }

      override fun onPaintStroke(index: Int, points: Int, lengthMeters: Double) {
        scopeRef()
          .dispatch(
            "onPaintStroke",
            "index" to index,
            "points" to points,
            "lengthMeters" to lengthMeters,
          )
      }

      override fun onMeasureComplete(
        start: DoubleArray,
        end: DoubleArray,
        distanceMeters: Double,
        formatted: String,
      ) {
        scopeRef()
          .dispatch(
            "onMeasureComplete",
            "distanceMeters" to distanceMeters,
            "formatted" to clip(formatted),
            "startX" to start.getOrElse(0) { 0.0 },
            "startY" to start.getOrElse(1) { 0.0 },
            "startZ" to start.getOrElse(2) { 0.0 },
            "endX" to end.getOrElse(0) { 0.0 },
            "endY" to end.getOrElse(1) { 0.0 },
            "endZ" to end.getOrElse(2) { 0.0 },
          )
      }

      override fun onSnap(
        nodeIndex: Int,
        socketNodeIndex: Int?,
        position: DoubleArray,
        quaternion: DoubleArray,
        mode: String,
      ) {
        scopeRef()
          .dispatch(
            "onSnap",
            "node" to nodeLabel(nodeIndex),
            "socket" to nodeLabel(socketNodeIndex),
            "mode" to clip(mode),
            "x" to position.getOrElse(0) { 0.0 },
            "y" to position.getOrElse(1) { 0.0 },
            "z" to position.getOrElse(2) { 0.0 },
          )
      }

      override fun onUnsnap(nodeIndex: Int, socketNodeIndex: Int?) {
        scopeRef()
          .dispatch(
            "onUnsnap",
            "node" to nodeLabel(nodeIndex),
            "socket" to nodeLabel(socketNodeIndex),
          )
      }

      override fun onGazeDwell(nodeIndex: Int, action: String, point: DoubleArray) {
        scopeRef()
          .dispatch(
            "onGazeDwell",
            "node" to nodeLabel(nodeIndex),
            "action" to clip(action),
            "x" to point.getOrElse(0) { 0.0 },
            "y" to point.getOrElse(1) { 0.0 },
            "z" to point.getOrElse(2) { 0.0 },
          )
      }

      override fun onExplodeChange(factor: Double, source: String) {
        scopeRef().dispatch("onExplodeChange", "factor" to factor, "source" to clip(source))
      }

      override fun onAnchorsRestored(count: Int, source: String) {
        scopeRef().dispatch("onAnchorsRestored", "count" to count, "source" to clip(source))
      }

      override fun onTeleport(from: DoubleArray, to: DoubleArray, yawDeg: Double) {
        scopeRef()
          .dispatch(
            "onTeleport",
            "x" to to.getOrElse(0) { 0.0 },
            "y" to to.getOrElse(1) { 0.0 },
            "z" to to.getOrElse(2) { 0.0 },
            "yawDeg" to yawDeg,
          )
      }

      override fun onPeerJoin(peerId: String, name: String, color: String) {
        scopeRef()
          .dispatch(
            "onPeerJoin",
            "peerId" to clip(peerId),
            "name" to clip(name),
            "color" to clip(color),
          )
      }

      override fun onPeerLeave(peerId: String, name: String, color: String) {
        scopeRef()
          .dispatch(
            "onPeerLeave",
            "peerId" to clip(peerId),
            "name" to clip(name),
            "color" to clip(color),
          )
      }

      override fun onPeerSync(peerId: String, nodeId: String) {
        scopeRef().dispatch("onPeerSync", "peerId" to clip(peerId), "nodeId" to clip(nodeId))
      }

      override fun onPeerRtcSignal(msg: SharedRoom.WireMessage.Rtc) {
        scopeRef()
          .dispatch(
            "onPeerRtcSignal",
            "peerId" to clip(msg.peerId),
            "targetPeerId" to clip(msg.targetPeerId),
            "signalType" to clip(msg.signalType),
            "sdp" to clip(msg.sdp ?: ""),
            "candidate" to clip(msg.candidate ?: ""),
            "sdpMid" to clip(msg.sdpMid ?: ""),
            "sdpMLineIndex" to (msg.sdpMLineIndex ?: -1),
          )
      }
    }

  private fun createHoldToAsk(controller: XRGeminiLiveController): HoldToAskController {
    val h = HoldToAskController(context, controller)
    h.listener = HoldToAskController.Listener { mesh, transcript, prompt ->
      scopeRef()
        .dispatch(
          "onHoldToAsk",
          "mesh" to clip(mesh),
          "transcript" to clip(transcript),
          "prompt" to clip(prompt),
        )
    }
    holdToAsk = h
    return h
  }

  private fun dispatchCamera(c: ThreeLiveCameraChange) {
    scopeRef()
      .dispatch(
        "onCameraChange",
        "orbit" to c.orbit,
        "theta" to c.theta.toDouble(),
        "phi" to c.phi.toDouble(),
        "distance" to c.distance,
        "zoom" to c.zoom,
        "target" to readOrbitTarget(renderer),
      )
  }

  /** The `holdToAsk` trait of [nodeIndex] or its nearest ancestor. */
  private fun holdToAskTrait(nodeIndex: Int): XRHoldToAskTrait? {
    val b = binding ?: return null
    var node = nodeIndex
    var depth = 0
    while (node >= 0 && depth < MAX_ANCESTORS) {
      val n = node
      b.session.traits
        .firstOrNull { it.nodeIndex == n }
        ?.holdToAsk
        ?.let {
          return it
        }
      node = b.scene.parents.getOrElse(node) { -1 }
      depth++
    }
    return null
  }

  /** Connects Gemini Live on the first user interaction (never at load). */
  private fun ensureGemini(): XRGeminiLiveController? {
    gemini?.let {
      return it
    }
    val url = config.geminiLiveUrl
    if (url.isBlank()) return null
    if (!capabilities.check(ThreeLiveCapability.NETWORK, "geminiLiveUrl", url)) return null
    if (!capabilities.check(ThreeLiveCapability.MICROPHONE, "geminiLiveUrl")) return null
    if (!GeminiLiveEndpoints.isAllowedLiveUrl(url)) return null
    val canStreamFrames =
      config.geminiStreamFrames &&
        capabilities.check(ThreeLiveCapability.CAMERA, "geminiStreamFrames")
    val frames =
      renderer
        ?.takeIf { canStreamFrames }
        ?.let { r -> RendererFrameSource(r).also { it.paused = paused } }
    frameSource = frames
    val controller =
      XRGeminiLiveController(
        frameSource = frames,
        audioSink = AudioTrackPcmSink(),
        callbackExecutor = Executor { Handler(Looper.getMainLooper()).post(it) },
      )
    controller.listener =
      object : XRGeminiLiveController.Listener {
        override fun onTranscript(event: TranscriptEvent) {
          scopeRef()
            .dispatch(
              "onTranscript",
              "speaker" to event.speaker.wireName,
              "text" to clip(event.text),
              "isFinal" to event.isFinal,
            )
        }

        override fun onObjectsReported(boxes: List<ThreeLiveDetections.Box>) {
          // Locate against the camera of the frame the model saw (current camera without frames).
          val located = frames?.locate(boxes) ?: binding?.detect(boxes).orEmpty()
          dispatchDetections(located)
        }
      }
    val setup =
      config.geminiLiveSetup.takeIf { it.isNotBlank() }?.let { MiniJson.parseObjectOrNull(it) }
    try {
      controller.connect(
        WebSocketLiveTransport(url),
        GeminiLiveOptions(
          setup = setup,
          streamFrames = frames != null,
          frameIntervalMs = config.geminiFrameIntervalMs,
          detectObjects = config.geminiDetectObjects,
        ),
      )
    } catch (e: IllegalArgumentException) {
      controller.release()
      return null
    }
    gemini = controller
    return controller
  }

  private companion object {
    const val CAMERA_SETTLE_MS = 150L
    const val DETECTION_RETRIES = 30
    const val DETECTION_RETRY_MS = 33L
    const val MAX_ANCESTORS = 256
  }
}

/** Creates the registered renderer, installing the default Filament renderer if none is set. */
/** Starts AR for the loaded scene, or reports why it can't and returns `null`. */
private fun startAr(
  context: Context,
  renderer: ThreeLiveRenderer,
  config: ThreeLiveConfig,
  scope: NativeViewScope,
  onEnded: () -> Unit,
): ThreeLiveAr? {
  val fail = { message: String ->
    scope.dispatch("onError", "message" to message, "stage" to "ar")
    null
  }
  val activity = findActivity(context) ?: return fail("AR needs an activity")
  val factory = ThreeLiveArs.installDefault()
  if (factory == null || !factory.isSupported(context, renderer)) {
    return fail("This phone does not support AR")
  }
  val listener =
    object : ThreeLiveAr.Listener {
      override fun onStatus(status: ThreeLiveAr.Status) {
        val name =
          when (status) {
            ThreeLiveAr.Status.SEARCHING -> "searching"
            ThreeLiveAr.Status.READY_TO_PLACE -> "ready"
            ThreeLiveAr.Status.PLACED -> "placed"
          }
        scope.dispatch("onArStatus", "status" to name)
      }

      override fun onError(message: String) {
        fail(message)
        onEnded()
      }
    }
  return try {
    factory.start(activity, renderer, listener, fixedScale = config.arScale == "fixed")
      ?: fail("Try again once Google Play Services for AR is installed")
  } catch (e: Exception) {
    fail(e.message?.takeIf { it.isNotBlank() } ?: "AR could not start")
  }
}

private tailrec fun findActivity(context: Context): Activity? =
  when (context) {
    is Activity -> context
    is ContextWrapper -> findActivity(context.baseContext)
    else -> null
  }

/** Whether the app may use the camera, after asking if needed. */
private suspend fun requestCameraPermission(context: Context): Boolean {
  if (context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
    return true
  }
  val activity = findActivity(context) as? ComponentActivity ?: return false
  return suspendCancellableCoroutine { cont ->
    var launcher: ActivityResultLauncher<String>? = null
    launcher =
      activity.activityResultRegistry.register(
        "three_live_camera_${System.nanoTime()}",
        ActivityResultContracts.RequestPermission(),
      ) { granted ->
        launcher?.unregister()
        if (cont.isActive) cont.resume(granted)
      }
    cont.invokeOnCancellation { launcher.unregister() }
    launcher.launch(Manifest.permission.CAMERA)
  }
}

private fun createRenderer(context: Context): ThreeLiveRenderer? {
  return try {
    ThreeLiveRenderers.installDefault()?.create(context)
  } catch (e: RuntimeException) {
    null
  } catch (e: UnsatisfiedLinkError) {
    null
  }
}

private fun isUsdzUrl(url: String): Boolean =
  url.substringBefore('#').substringBefore('?').lowercase(Locale.ROOT).endsWith(".usdz")

/**
 * True when [url] is an `http://` URL targeting loopback (`localhost`, `127.0.0.1`, `::1`, or
 * `[::1]`) with no userinfo, matching `ThreeLiveCapabilities.isNetworkUrlPermitted`.
 */
internal fun isLoopbackGlbUrl(url: String): Boolean {
  val uri =
    try {
      URI(url.trim())
    } catch (_: URISyntaxException) {
      return false
    }
  if (!uri.scheme.equals("http", ignoreCase = true)) return false
  if (uri.rawUserInfo != null) return false
  val host = uri.host?.lowercase(Locale.ROOT) ?: return false
  return host == "localhost" || host == "127.0.0.1" || host == "::1" || host == "[::1]"
}

/** True when [url] is a non-USDZ `https://` URL or loopback `http://` URL. */
internal fun isAllowedRemoteGlbUrl(url: String): Boolean {
  val trimmed = url.trim()
  if (trimmed.isEmpty() || isUsdzUrl(trimmed)) return false
  return trimmed.startsWith("https://", ignoreCase = true) || isLoopbackGlbUrl(trimmed)
}

/**
 * Resolves a `file://` URI to a readable regular non-USDZ file strictly inside [context]'s
 * `cacheDir` or `filesDir` (after canonicalizing symlinks and `..` segments), or `null` when
 * outside app storage, malformed, missing, or larger than [maxBytes].
 */
internal fun resolveAppLocalGlbFile(
  rawUrl: String,
  context: Context,
  maxBytes: Long = MAX_GLB_BYTES,
): File? {
  val uri =
    try {
      URI(rawUrl.trim())
    } catch (_: URISyntaxException) {
      return null
    }
  if (!uri.scheme.equals("file", ignoreCase = true)) return null
  if (!uri.rawAuthority.isNullOrEmpty()) return null
  val path = uri.path ?: return null
  if (path.isEmpty() || '\u0000' in path) return null
  return try {
    val candidate = File(path).canonicalFile
    if (candidate.name.lowercase(Locale.ROOT).endsWith(".usdz")) return null
    val roots =
      listOfNotNull(
        context.cacheDir?.canonicalFile,
        context.filesDir?.canonicalFile,
      )
    val insideAppDir =
      roots.any { root ->
        val rootPath = root.path
        val prefix = if (rootPath.endsWith(File.separator)) rootPath else rootPath + File.separator
        candidate.path.startsWith(prefix)
      }
    if (!insideAppDir || !candidate.isFile || !candidate.canRead()) return null
    if (candidate.length() > maxBytes) return null
    candidate
  } catch (_: IOException) {
    null
  } catch (_: SecurityException) {
    null
  }
}

internal fun readAppLocalGlbBytes(
  rawUrl: String,
  context: Context,
  maxBytes: Long = MAX_GLB_BYTES,
): ByteArray? {
  val file = resolveAppLocalGlbFile(rawUrl, context, maxBytes) ?: return null
  return try {
    file.inputStream().use { readCapped(it, maxBytes) }
  } catch (_: IOException) {
    null
  } catch (_: SecurityException) {
    null
  }
}

private fun readCapped(input: InputStream, maxBytes: Long): ByteArray? {
  val out = ByteArrayOutputStream()
  val buf = ByteArray(64 * 1024)
  while (true) {
    val n = input.read(buf)
    if (n < 0) break
    out.write(buf, 0, n)
    if (out.size() > maxBytes) return null
  }
  return out.toByteArray()
}

/**
 * Compiles `code` or loads the `sceneSrc` GLB: app-local `file://` URIs (strictly inside
 * `cacheDir` or `filesDir`, gated on `storage`) or `https://` / loopback `http://` URLs (gated on
 * `remote_content`, no redirects, size-capped).
 */
internal suspend fun loadGlbBytes(
  config: ThreeLiveConfig,
  capabilities: ThreeLiveCapabilities,
  context: Context,
): ByteArray? {
  if (config.code.isNotEmpty()) {
    if (!capabilities.check(ThreeLiveCapability.SCRIPTS, "code")) return null
    return ThreeCompiler.compile(config.code, capabilities = capabilities).use { it.toByteArray() }
  }
  val url = config.sceneUrl
  if (url.isEmpty()) return null
  if (url.startsWith("file://", ignoreCase = true)) {
    // Gate app-local reads on `storage` (withheld on untrusted routes) because
    // `ThreeLiveCapabilities.check(REMOTE_CONTENT, ...)` treats non-network URLs as always allowed.
    if (!capabilities.check(ThreeLiveCapability.STORAGE, "src", url)) return null
    return readAppLocalGlbBytes(url, context)
  }
  if (!capabilities.check(ThreeLiveCapability.REMOTE_CONTENT, "src", url)) return null
  return downloadGlbUrl(url)
}

private fun downloadGlbUrl(url: String): ByteArray? {
  val trimmed = url.trim()
  if (!isAllowedRemoteGlbUrl(trimmed)) return null
  val conn = URL(trimmed).openConnection() as HttpURLConnection
  conn.connectTimeout = NETWORK_TIMEOUT_MS
  conn.readTimeout = NETWORK_TIMEOUT_MS
  conn.instanceFollowRedirects = false
  try {
    if (conn.responseCode != HttpURLConnection.HTTP_OK) return null
    if (conn.contentLengthLong > MAX_GLB_BYTES) return null
    return conn.inputStream.use { readCapped(it, MAX_GLB_BYTES) }
  } finally {
    conn.disconnect()
  }
}

private fun parseEditTransform(map: Map<*, *>?): SceneEditTransform? {
  if (map == null) return null
  fun doubles(key: String): DoubleArray? {
    val list = map[key] as? List<*> ?: return null
    val out = DoubleArray(list.size)
    for (i in list.indices) {
      out[i] = (list[i] as? Number)?.toDouble() ?: return null
    }
    return out
  }
  doubles("matrix")?.let { if (it.size == 16) return SceneEditTransform.Matrix(it) }
  val t = doubles("translation")?.takeIf { it.size == 3 }
  val r = doubles("rotation")?.takeIf { it.size == 4 }
  val s = doubles("scale")?.takeIf { it.size == 3 }
  return if (t != null || r != null || s != null) SceneEditTransform.Trs(t, r, s) else null
}

internal data class ThreeLiveSceneMetadata(
  val hasWalkable: Boolean = false,
  val hasBookmarks: Boolean = false,
  val bookmarkNamesJson: String = "[]",
  val hasSolar: Boolean = false,
  val solarMetaJson: String = "{}",
  val layerNamesJson: String = "[]",
  val meshCount: Int = 0,
  val triCount: Int = 0,
  val threeLiveJson: String = "{}",
  val detectedPluginsJson: String = "[]",
  val hasRobotics: Boolean = false,
)

private fun isWalkableExtras(extras: Map<*, *>?): Boolean {
  if (extras == null) return false
  fun check(obj: Map<*, *>?): Boolean {
    if (obj == null) return false
    for (k in arrayOf("walkable", "navigable")) {
      when (val v = obj[k]) {
        is Boolean -> if (v) return true
        is String -> if (v.trim().equals("walkable", ignoreCase = true)) return true
        is Map<*, *> -> {
          val m = v["mode"]
          if (m == true || (m is String && m.trim().equals("walkable", ignoreCase = true))) {
            return true
          }
        }
      }
    }
    return false
  }
  return check(extras) || check(extras["xr"] as? Map<*, *>)
}

internal fun extractSceneCueNamesFromGlb(bytes: ByteArray, limit: Int = 32): List<String> {
  if (bytes.size < 20) return emptyList()
  val bb = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
  if (bb.getInt(0) != 0x46546c67) return emptyList()
  val jsonLen = bb.getInt(12)
  if (jsonLen <= 0 || bb.getInt(16) != 0x4e4f534a || 20L + jsonLen > bytes.size) return emptyList()
  val gltf =
    MiniJson.parseObjectOrNull(String(bytes, 20, jsonLen, Charsets.UTF_8)) ?: return emptyList()
  val out = ArrayList<String>()
  val seen = HashSet<String>()
  fun add(raw: Any?) {
    if (out.size >= limit) return
    val s = (raw as? String)?.trim() ?: return
    if (s.isEmpty() || s.startsWith("__") || s.startsWith("Batch_")) return
    if (seen.add(s)) out.add(s)
  }
  val materials = gltf["materials"] as? List<*> ?: emptyList<Any?>()
  for (m in materials) add((m as? Map<*, *>)?.get("name"))
  val nodes = gltf["nodes"] as? List<*> ?: emptyList<Any?>()
  for (n in nodes) {
    val nm = n as? Map<*, *> ?: continue
    if (nm["mesh"] != null) add(nm["name"])
  }
  return out
}

internal fun extractSceneMetadataFromGlb(bytes: ByteArray): ThreeLiveSceneMetadata {
  if (bytes.size < 20) return ThreeLiveSceneMetadata()
  val bb = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
  if (bb.getInt(0) != 0x46546c67) return ThreeLiveSceneMetadata()
  val jsonLen = bb.getInt(12)
  if (jsonLen <= 0 || bb.getInt(16) != 0x4e4f534a || 20L + jsonLen > bytes.size) {
    return ThreeLiveSceneMetadata()
  }
  val gltf =
    MiniJson.parseObjectOrNull(String(bytes, 20, jsonLen, Charsets.UTF_8))
      ?: return ThreeLiveSceneMetadata()
  val scenes = gltf["scenes"] as? List<*> ?: emptyList<Any?>()
  val sceneIdx = (gltf["scene"] as? Number)?.toInt() ?: 0
  val activeScene = (scenes.getOrNull(sceneIdx) ?: scenes.firstOrNull()) as? Map<*, *>
  val nodes = gltf["nodes"] as? List<*> ?: emptyList<Any?>()
  val meshes = gltf["meshes"] as? List<*> ?: emptyList<Any?>()
  val accessors = gltf["accessors"] as? List<*> ?: emptyList<Any?>()

  val parent = IntArray(nodes.size) { -1 }
  for (i in nodes.indices) {
    val ch = (nodes[i] as? Map<*, *>)?.get("children") as? List<*> ?: continue
    for (cAny in ch) {
      val c = (cAny as? Number)?.toInt() ?: continue
      if (c in nodes.indices) parent[c] = i
    }
  }

  val bookmarkNames = ArrayList<String>()
  val bookmarkSeen = HashSet<String>()
  fun addBookmark(raw: Any?) {
    val s = (raw as? String)?.trim() ?: return
    if (s.isNotEmpty() && bookmarkSeen.add(s)) bookmarkNames.add(s)
  }
  val assetExtras = (gltf["asset"] as? Map<*, *>)?.get("extras") as? Map<*, *>
  val sceneExtras = activeScene?.get("extras") as? Map<*, *>
  for (listAny in listOf(sceneExtras?.get("bookmarks"), assetExtras?.get("bookmarks"))) {
    val list = listAny as? List<*> ?: continue
    for (bm in list) addBookmark((bm as? Map<*, *>)?.get("name"))
  }

  var hasWalkable = false
  val layerNames = ArrayList<String>()
  val layerSeen = HashSet<String>()
  for (i in nodes.indices) {
    val nd = nodes[i] as? Map<*, *> ?: continue
    val ex = nd["extras"] as? Map<*, *>
    if (ex != null) {
      if (!hasWalkable && isWalkableExtras(ex)) hasWalkable = true
      val bm = ex["bookmark"]
      if (bm != null && bm != false) addBookmark((bm as? Map<*, *>)?.get("name") ?: nd["name"])
    }
    val meshIdx = (nd["mesh"] as? Number)?.toInt()
    if (meshIdx == null || meshIdx < 0) continue
    val rawName = (nd["name"] as? String)?.trim() ?: ""
    if (rawName.startsWith("__")) continue
    var cur = i
    var explicit: String? = null
    var topNamed: String? = null
    var guard = 0
    while (cur in nodes.indices && guard < 64) {
      guard++
      val cn = nodes[cur] as? Map<*, *>
      val cex = cn?.get("extras") as? Map<*, *>
      val cxr = cex?.get("xr") as? Map<*, *>
      val lay =
        (cex?.get("layer") as? String)?.trim()?.ifEmpty { null }
          ?: (cxr?.get("layer") as? String)?.trim()?.ifEmpty { null }
      if (lay != null) {
        explicit = lay
        break
      }
      val n = (cn?.get("name") as? String)?.trim() ?: ""
      if (n.isNotEmpty() && !n.startsWith("__")) topNamed = n
      cur = parent[cur]
    }
    val resolved = explicit ?: topNamed ?: rawName.ifEmpty { null }
    if (resolved != null && layerSeen.add(resolved)) layerNames.add(resolved)
  }

  val solarRaw =
    ((sceneExtras?.get("xr") as? Map<*, *>)?.get("solar")
      ?: (assetExtras?.get("xr") as? Map<*, *>)?.get("solar")) as? Map<*, *>
  val lat = (solarRaw?.get("latitude") as? Number)?.toDouble()
  val hasSolar = lat != null && lat.isFinite()

  var triCount = 0
  for (mAny in meshes) {
    val prims = (mAny as? Map<*, *>)?.get("primitives") as? List<*> ?: continue
    for (pAny in prims) {
      val p = pAny as? Map<*, *> ?: continue
      val idxAcc = (p["indices"] as? Number)?.toInt()
      if (idxAcc != null && idxAcc in accessors.indices) {
        val cnt = ((accessors[idxAcc] as? Map<*, *>)?.get("count") as? Number)?.toInt() ?: 0
        triCount += cnt / 3
      } else {
        val posAcc = ((p["attributes"] as? Map<*, *>)?.get("POSITION") as? Number)?.toInt()
        if (posAcc != null && posAcc in accessors.indices) {
          val cnt = ((accessors[posAcc] as? Map<*, *>)?.get("count") as? Number)?.toInt() ?: 0
          triCount += cnt / 3
        }
      }
    }
  }

  val threeLiveRaw =
    (sceneExtras?.get("threeLive") ?: assetExtras?.get("threeLive")) as? Map<*, *>
  val threeLiveOut = LinkedHashMap<String, Any?>()
  if (threeLiveRaw != null) {
    for (key in arrayOf("title", "subtitle")) {
      val v = threeLiveRaw[key]
      if (v is String) threeLiveOut[key] = v
    }
    for (key in arrayOf("cameraOptions", "viewer")) {
      val v = threeLiveRaw[key]
      if (v is Map<*, *>) threeLiveOut[key] = v
    }
  }

  fun exactJsonInt(v: Any?): Int? =
    when (v) {
      is Int -> v
      is Long -> if (v in Int.MIN_VALUE..Int.MAX_VALUE) v.toInt() else null
      is Number -> {
        val d = v.toDouble()
        if (d.isFinite() && d == kotlin.math.floor(d) && d >= Int.MIN_VALUE && d <= Int.MAX_VALUE) {
          d.toInt()
        } else {
          null
        }
      }
      else -> null
    }
  fun isJsonTruthy(v: Any?): Boolean =
    when (v) {
      null -> false
      is Boolean -> v
      is Number -> {
        val d = v.toDouble()
        d.isFinite() && d != 0.0
      }
      is String -> v.isNotEmpty()
      else -> true
    }

  val detectedPlugins = ArrayList<Map<String, Any?>>()
  val pluginSceneIdx = exactJsonInt(gltf["scene"]) ?: 0
  val pluginActiveScene =
    if (scenes.isNotEmpty()) scenes.getOrNull(pluginSceneIdx) as? Map<*, *> else null
  val activeVisited = BooleanArray(nodes.size)
  val activeStack = ArrayDeque<Int>()
  if (scenes.isNotEmpty()) {
    val activeRoots = pluginActiveScene?.get("nodes") as? List<*> ?: emptyList<Any?>()
    for (rAny in activeRoots) {
      val r = exactJsonInt(rAny) ?: continue
      if (r in nodes.indices) activeStack.addLast(r)
    }
  } else {
    for (i in nodes.indices) activeStack.addLast(i)
  }
  var hasRobotics = false
  var jointCount = 0
  var frameCount = 0
  val robotIds = ArrayList<String>()
  val robotIdSet = HashSet<String>()
  var simBodyCount = 0
  var simHasObjectives = false
  while (activeStack.isNotEmpty()) {
    val ni = activeStack.removeLast()
    if (activeVisited[ni]) continue
    activeVisited[ni] = true
    val nd = nodes[ni] as? Map<*, *> ?: continue
    val ex = nd["extras"] as? Map<*, *>
    if (ex != null) {
      val rob = (ex["threeLive"] as? Map<*, *>)?.get("robotics") as? Map<*, *>
      if (rob != null && exactJsonInt(rob["version"]) == 1) {
        hasRobotics = true
        if (ex["semanticType"] == "robotics.robot") {
          val rid =
            (ex["semanticId"] as? String)?.trim()?.ifEmpty { null }
              ?: (nd["name"] as? String)?.trim()?.ifEmpty { null }
              ?: "robot_$ni"
          if (robotIdSet.add(rid) && robotIds.size < 32) robotIds.add(rid)
        }
        val j = rob["joint"] as? Map<*, *>
        if (j != null && j["kind"] != "fixed") jointCount++
        if (ex["semanticType"] == "robotics.frame" || isJsonTruthy(rob["frame"])) frameCount++
      }
      val xr = ex["xr"] as? Map<*, *>
      if (xr != null) {
        if (isJsonTruthy(xr["physics"]) || isJsonTruthy(xr["character"]) ||
          isJsonTruthy(xr["agent"]) || isJsonTruthy(xr["spawner"]) || isJsonTruthy(xr["zone"])
        ) {
          simBodyCount++
        }
        if (isJsonTruthy(xr["objective"])) simHasObjectives = true
      }
    }
    val ch = nd["children"] as? List<*> ?: continue
    for (cAny in ch) {
      val c = exactJsonInt(cAny) ?: continue
      if (c in nodes.indices && !activeVisited[c]) activeStack.addLast(c)
    }
  }
  if (hasRobotics) {
    val pluginSceneExtras = pluginActiveScene?.get("extras") as? Map<*, *>
    val recPtr =
      ((pluginSceneExtras?.get("threeLive") as? Map<*, *>)?.get("robotics") as? Map<*, *>)
        ?.get("recording") as? Map<*, *>
    val bvs = gltf["bufferViews"] as? List<*> ?: emptyList<Any?>()
    val bvIdx = exactJsonInt(recPtr?.get("bufferView"))
    val hasEmbedded =
      recPtr != null &&
        exactJsonInt(recPtr["version"]) == 1 &&
        bvIdx != null &&
        bvIdx in bvs.indices
    detectedPlugins.add(
      linkedMapOf(
        "id" to "robotics",
        "version" to 1,
        "jointCount" to jointCount,
        "frameCount" to frameCount,
        "hasEmbeddedRecording" to hasEmbedded,
        "robotIds" to robotIds,
      )
    )
  }
  if (simBodyCount > 0 || simHasObjectives) {
    detectedPlugins.add(
      linkedMapOf(
        "id" to "simulation",
        "version" to 1,
        "bodyCount" to simBodyCount,
        "hasObjectives" to simHasObjectives,
      )
    )
  }
  val animations = gltf["animations"] as? List<*> ?: emptyList<Any?>()
  if (animations.isNotEmpty()) {
    val names = ArrayList<String>()
    for (i in animations.indices) {
      if (names.size >= 32) break
      val n = ((animations[i] as? Map<*, *>)?.get("name") as? String)?.trim().orEmpty()
      names.add(n.ifEmpty { "Animation ${i + 1}" })
    }
    detectedPlugins.add(
      linkedMapOf("id" to "animations", "count" to animations.size, "names" to names)
    )
  }
  val variants =
    ((gltf["extensions"] as? Map<*, *>)?.get("KHR_materials_variants") as? Map<*, *>)
      ?.get("variants") as? List<*> ?: emptyList<Any?>()
  if (variants.isNotEmpty()) {
    val names = ArrayList<String>()
    for (v in variants) {
      if (names.size >= 32) break
      val n = ((v as? Map<*, *>)?.get("name") as? String)?.trim().orEmpty()
      if (n.isNotEmpty()) names.add(n)
    }
    detectedPlugins.add(
      linkedMapOf("id" to "variants", "count" to variants.size, "names" to names)
    )
  }

  return ThreeLiveSceneMetadata(
    hasWalkable = hasWalkable,
    hasBookmarks = bookmarkNames.isNotEmpty(),
    bookmarkNamesJson = MiniJson.stringify(bookmarkNames),
    hasSolar = hasSolar,
    solarMetaJson = if (hasSolar) MiniJson.stringify(solarRaw) else "{}",
    layerNamesJson = MiniJson.stringify(layerNames),
    meshCount = meshes.size,
    triCount = triCount,
    threeLiveJson = if (threeLiveOut.isNotEmpty()) MiniJson.stringify(threeLiveOut) else "{}",
    detectedPluginsJson =
      if (detectedPlugins.isNotEmpty()) MiniJson.stringify(detectedPlugins) else "[]",
    hasRobotics = hasRobotics,
  )
}

/**
 * Option A: hands the `sceneSrc` URL (`https://` or `content://`) to Google Scene Viewer when
 * ARCore is installed. Returns `true` if the external viewer was launched, or `false` when the
 * viewport should fall back to in-app AR surface preview.
 */
private fun launchSceneViewer(context: Context, config: ThreeLiveConfig): Boolean {
  val rawUri = config.sceneUrl.ifEmpty { config.sceneSrc.ifEmpty { config.src } }.trim()
  if (
    !rawUri.startsWith("https://", ignoreCase = true) &&
      !rawUri.startsWith("content://", ignoreCase = true)
  ) {
    return false
  }
  return try {
    SceneViewerHelper.launchSceneViewer(
      context = context,
      contentUri = Uri.parse(rawUri),
      mode = "ar_only",
      resizable = config.arScale != "fixed",
    )
  } catch (e: IllegalArgumentException) {
    false
  }
}

/** `xr-live-sim` state the Compose overlay renders. */
private data class SimUi(
  val hasCharacter: Boolean = false,
  val canFire: Boolean = false,
  val hud: String = "",
)

/** Joystick and button input shared between the overlay and the frame loop (main thread). */
private class SimInput {
  var x = 0.0
  var z = 0.0
  private var jump = false
  private var fire = false

  fun pressJump() {
    jump = true
  }

  fun pressFire() {
    fire = true
  }

  fun takeJump(): Boolean = jump.also { jump = false }

  fun takeFire(): Boolean = fire.also { fire = false }
}

/** HUD text matching the web `sim-hud` (`Score 30 · 0:42 · Attempts 2`). */
private fun simHudText(sc: Objectives.Scenario, minimal: Boolean): String {
  val score = sc.score.let { if (it == Math.floor(it)) it.toLong().toString() else it.toString() }
  val parts = ArrayList<String>()
  parts += if (minimal) score else "Score $score"
  sc.timeRemainingSec?.let {
    val secs = Math.ceil(it).toLong().coerceAtLeast(0)
    parts += "${secs / 60}:${(secs % 60).toString().padStart(2, '0')}"
  }
  if (!minimal) sc.attemptsLeft?.let { parts += "Attempts $it" }
  when (sc.status) {
    "pass" -> parts += "Pass"
    "fail" -> parts += "Fail"
    "timeout" -> parts += "Time"
  }
  return parts.joinToString(" · ")
}

/** On-screen joystick, jump / fire buttons, and the score HUD for `xr-live-sim` scenes. */
@Composable
private fun SimOverlay(config: ThreeLiveConfig, ui: SimUi, input: SimInput, modifier: Modifier) {
  val showStick =
    ui.hasCharacter && config.touchJoystick != "none" && config.characterController != "none"
  Box(modifier) {
    if (ui.hud.isNotEmpty()) {
      Text(
        ui.hud,
        color = Color.White,
        fontSize = 14.sp,
        fontWeight = FontWeight.SemiBold,
        modifier =
          Modifier.align(Alignment.TopStart)
            .padding(12.dp)
            .clip(RoundedCornerShape(50))
            .background(Color(0x990F172A))
            .padding(horizontal = 12.dp, vertical = 6.dp),
      )
    }
    if (showStick) {
      var knob by remember { mutableStateOf(IntOffset.Zero) }
      val radiusPx = 120f
      Box(
        Modifier.align(Alignment.BottomStart)
          .padding(24.dp)
          .size(112.dp)
          .clip(CircleShape)
          .background(Color(0x590F172A))
          .border(2.dp, Color(0x80FFFFFF), CircleShape)
          .pointerInput(Unit) {
            var acc = androidx.compose.ui.geometry.Offset.Zero
            detectDragGestures(
              onDragEnd = {
                acc = androidx.compose.ui.geometry.Offset.Zero
                knob = IntOffset.Zero
                input.x = 0.0
                input.z = 0.0
              },
              onDragCancel = {
                acc = androidx.compose.ui.geometry.Offset.Zero
                knob = IntOffset.Zero
                input.x = 0.0
                input.z = 0.0
              },
            ) { change, drag ->
              change.consume()
              acc += drag
              val len = acc.getDistance()
              val clamped = if (len > radiusPx) acc * (radiusPx / len) else acc
              knob = IntOffset(clamped.x.toInt() / 3, clamped.y.toInt() / 3)
              input.x = (clamped.x / radiusPx).toDouble()
              input.z = (-clamped.y / radiusPx).toDouble()
            }
          },
        contentAlignment = Alignment.Center,
      ) {
        Box(Modifier.offset { knob }.size(48.dp).clip(CircleShape).background(Color(0xBFFFFFFF)))
      }
      // Clear the built-in AR button in the same corner.
      val bottom = if (config.ar) 80.dp else 24.dp
      SimButton("▲", Modifier.align(Alignment.BottomEnd).padding(end = 24.dp, bottom = bottom)) {
        input.pressJump()
      }
      if (ui.canFire) {
        SimButton(
          "●",
          Modifier.align(Alignment.BottomEnd).padding(end = 24.dp, bottom = bottom + 76.dp),
        ) {
          input.pressFire()
        }
      }
    }
  }
}

@Composable
private fun SimButton(glyph: String, modifier: Modifier, onPress: () -> Unit) {
  Box(
    modifier
      .size(64.dp)
      .clip(CircleShape)
      .background(Color(0x730F172A))
      .border(2.dp, Color(0x99FFFFFF), CircleShape)
      .pointerInput(Unit) { detectTapGestures(onPress = { onPress() }) },
    contentAlignment = Alignment.Center,
  ) {
    Text(glyph, color = Color.White, fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
  }
}

@Composable
private fun ArButton(active: Boolean, modifier: Modifier, onClick: () -> Unit) {
  Box(
    modifier =
      modifier
        .padding(16.dp)
        .clip(CircleShape)
        .background(Color(0xD90F172A))
        .border(1.dp, Color(0x26FFFFFF), CircleShape)
        .clickable(onClick = onClick)
        .padding(horizontal = 16.dp, vertical = 8.dp)
  ) {
    Row(verticalAlignment = Alignment.CenterVertically) {
      Text(
        text = if (active) "✕ Exit AR" else "🧊 View in AR",
        color = Color.White,
        fontSize = 13.sp,
        fontWeight = FontWeight.SemiBold,
      )
    }
  }
}

/** Robolectric / headless placeholder (no GL surface in JVM tests). */
@Composable
private fun HeadlessViewport(config: ThreeLiveConfig, isInlineARActive: Boolean) {
  val activeScene = config.sceneSrc.ifEmpty { config.src }
  Box(
    modifier =
      Modifier.fillMaxWidth()
        .height(220.dp)
        .clip(RoundedCornerShape(12.dp))
        .background(Color(0xFF0F172A))
        .border(1.dp, Color(0xFF334155), RoundedCornerShape(12.dp))
        .padding(16.dp),
    contentAlignment = Alignment.Center,
  ) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
      Text(
        "🧊 ThreeLive 3D Viewport (Headless Test Mode)",
        fontWeight = FontWeight.Bold,
        color = Color(0xFF38BDF8),
        fontSize = 13.sp,
      )
      Text(
        "Scene: ${if (activeScene.isNotEmpty()) activeScene else "Procedural Script"} | AR: $isInlineARActive",
        color = Color(0xFF94A3B8),
        fontSize = 11.sp,
      )
    }
  }
}

/**
 * Pre-1.2.0 bridge for host-supplied renderers.
 *
 * Since 1.2.0 the view renders through the `ThreeLiveRenderer` registered with `ThreeLiveRenderers`
 * (the Filament renderer by default), which receives runtime changes and reports picks directly.
 * This object is no longer called by the view.
 */
@Deprecated(
  "Implement com.google.threelive.ThreeLiveRenderer and register it with ThreeLiveRenderers."
)
object ThreeLiveRenderBridge {
  /** Receives runtime changes to apply to the rendered scene. */
  interface RuntimeObserver {
    fun onNodeTransform(
      nodeIndex: Int,
      translation: FloatArray,
      rotation: FloatArray,
      scale: FloatArray,
    ) {}

    fun onVisibility(nodeIndex: Int, visible: Boolean) {}

    fun onMaterial(materialIndex: Int, baseColor: FloatArray, emissive: FloatArray) {}
  }

  /** No-op since 1.2.0. */
  fun setObserver(nodeId: String, observer: RuntimeObserver?) {}

  /** No-op since 1.2.0. */
  fun onNodePicked(surface: SurfaceView, nodeIndex: Int) {}
}

/**
 * Parses `#rrggbb` (any other non-empty value → default pink) to RGBA; empty / `false` disables.
 */
internal fun parseColor(value: String): FloatArray? {
  val v = value.trim()
  if (v.isEmpty() || v == "false") return null
  val hex = v.removePrefix("#")
  if (hex.length == 6 && hex.all { it.isDigit() || it.lowercaseChar() in 'a'..'f' }) {
    val n = hex.toInt(16)
    return floatArrayOf(
      ((n shr 16) and 0xFF) / 255f,
      ((n shr 8) and 0xFF) / 255f,
      (n and 0xFF) / 255f,
      1f,
    )
  }
  return floatArrayOf(1f, 0.2f, 0.4f, 1f)
}

/** Caps strings forwarded into Aether `$event` payloads. */
private fun clip(s: String): String = s.take(MAX_EVENT_FIELD_CHARS)

private const val MAX_EVENT_FIELD_CHARS = 4096
private const val MAX_GLB_BYTES = 64L * 1024 * 1024
private const val NETWORK_TIMEOUT_MS = 15_000
