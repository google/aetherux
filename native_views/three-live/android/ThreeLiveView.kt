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

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.view.SurfaceView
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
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
import com.google.threelive.HitZones
import com.google.threelive.MiniJson
import com.google.threelive.ObjectDetectionLoop
import com.google.threelive.Objectives
import com.google.threelive.SceneViewerHelper
import com.google.threelive.SharedRoom
import com.google.threelive.SynthAudio
import com.google.threelive.ThreeCompiler
import com.google.threelive.ThreeLiveCameraChange
import com.google.threelive.ThreeLiveCameraOptions
import com.google.threelive.ThreeLiveCapabilities
import com.google.threelive.ThreeLiveCapability
import com.google.threelive.ThreeLiveDetections
import com.google.threelive.ThreeLiveObjectDetectors
import com.google.threelive.ThreeLiveRenderer
import com.google.threelive.ThreeLiveRenderers
import com.google.threelive.ThreeLiveRuntimeBinding
import com.google.threelive.WorldUnderstanding
import com.google.threelive.XRHandGestureEvent
import com.google.threelive.XRHoldToAskTrait
import com.google.threelive.XRLiveSceneCoreHelper
import com.google.threelive.XRSimRenderBridge
import com.google.threelive.XRSimWorld
import com.google.threelive.XRSpatialFeatures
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
import java.net.HttpURLConnection
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executor
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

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
  val selectedMesh: String = "",
  val ar: Boolean = false,
  val arModes: String = "webxr scene-viewer quick-look",
  val arScale: String = "auto",
  val arPlacement: String = "floor",
  val exposure: Float = 1.0f,
  val environmentImage: String = "",
  val skyboxImage: String = "",
  val shadowIntensity: Float = 0.0f,
  val shadowSoftness: Float = 0.5f,
  val toneMapping: String = "neutral",
  val bloom: Boolean = false,
  val bloomThreshold: Float = 0.85f,
  val bloomRadius: Float = 0.4f,
  val outline: Boolean = false,
  val outlineSelected: Boolean = false,
  val outlineColor: String = "#38bdf8",
  val autoplay: Boolean = true,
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

  /** The GLB to download: `sceneSrc` (or `src`) when it is an `https:` URL that is not USDZ. */
  val sceneUrl: String
    get() {
      val url = sceneSrc.ifEmpty { src }
      val isUsdz = url.substringBefore('?').lowercase().endsWith(".usdz")
      return if (url.startsWith("https://") && !isUsdz) url else ""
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
        cameraControls = cameraControls,
        autoRotate = autoRotate,
      )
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
  NativeViews.register("ThreeLive", policy = THREE_LIVE_POLICY) { modifier ->
    AetherThreeCompilerBackend.rememberApplicationContext(LocalContext.current)
    val attrs = props.raw
    val tlCaps = ThreeLiveCapabilities.parse(capabilitySpec())
    val src = attrs["src"] ?: ""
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
        selectedMesh = attrs["selectedMesh"] ?: attrs["selected-mesh"] ?: "",
        ar = attrs["ar"]?.toBoolean() ?: false,
        arModes = attrs["arModes"] ?: attrs["ar-modes"] ?: "webxr scene-viewer quick-look",
        arScale = attrs["arScale"] ?: attrs["ar-scale"] ?: "auto",
        arPlacement = attrs["arPlacement"] ?: attrs["ar-placement"] ?: "floor",
        exposure =
          (attrs["exposure"] ?: attrs["environmentIntensity"] ?: attrs["environment-intensity"])
            ?.toFloatOrNull() ?: 1.0f,
        environmentImage = attrs["environmentImage"] ?: attrs["environment-image"] ?: "",
        skyboxImage = attrs["skyboxImage"] ?: attrs["skybox-image"] ?: "",
        shadowIntensity =
          (attrs["shadowIntensity"] ?: attrs["shadow-intensity"])?.toFloatOrNull() ?: 0.0f,
        shadowSoftness =
          (attrs["shadowSoftness"] ?: attrs["shadow-softness"])?.toFloatOrNull() ?: 0.5f,
        toneMapping = attrs["toneMapping"] ?: attrs["tone-mapping"] ?: "neutral",
        bloom = attrs["bloom"]?.toBoolean() ?: false,
        bloomThreshold =
          (attrs["bloomThreshold"] ?: attrs["bloom-threshold"])?.toFloatOrNull() ?: 0.85f,
        bloomRadius = (attrs["bloomRadius"] ?: attrs["bloom-radius"])?.toFloatOrNull() ?: 0.4f,
        outline = attrs["outline"]?.toBoolean() ?: false,
        outlineSelected =
          (attrs["outlineSelected"] ?: attrs["outline-selected"])?.toBoolean() ?: false,
        outlineColor = attrs["outlineColor"] ?: attrs["outline-color"] ?: "#38bdf8",
        autoplay = attrs["autoplay"]?.toBoolean() ?: true,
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
        backgroundRgba = backgroundColor?.let { listOf(it.red, it.green, it.blue, it.alpha) },
      )

    val androidContext = LocalContext.current
    val scope = this
    var isInlineARActive by remember { mutableStateOf(false) }

    Box(modifier = modifier.fillMaxSize()) {
      val simUi = remember { mutableStateOf(SimUi()) }
      val simInput = remember { SimInput() }
      if (isRobolectric) {
        HeadlessViewport(config, isInlineARActive)
      } else {
        ThreeLiveRendererViewport(config, scope, isInlineARActive, simUi, simInput)
      }

      // Declarative Aether overlay children (live in both 3D mode AND inline AR mode).
      Fallback(Modifier.fillMaxSize())
      SimOverlay(config, simUi.value, simInput, Modifier.fillMaxSize())

      if (config.ar && tlCaps.camera) {
        ArButton(
          active = isInlineARActive,
          modifier = Modifier.align(Alignment.BottomEnd),
          onClick = {
            if (config.prefersSceneViewerModal && !isInlineARActive) {
              if (
                !tlCaps.check(ThreeLiveCapability.EXTERNAL_HANDOFF, "SceneViewer") ||
                  !launchSceneViewer(androidContext, config)
              ) {
                if (tlCaps.check(ThreeLiveCapability.CAMERA, "ar")) {
                  isInlineARActive = true
                }
              }
            } else if (tlCaps.check(ThreeLiveCapability.CAMERA, "ar")) {
              isInlineARActive = !isInlineARActive
            }
          },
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
) {
  val context = LocalContext.current
  val scopeRef by rememberUpdatedState(scope)
  val tlCaps =
    remember(scope.capabilitySpec()) { ThreeLiveCapabilities.parse(scope.capabilitySpec()) }
  val renderer = remember { createRenderer(context) }
  val runtime = remember { ViewRuntime(context, simUi, simInput) { scopeRef } }
  DisposableEffect(renderer) {
    onDispose {
      runtime.dispose()
      renderer?.dispose()
    }
  }
  if (renderer == null) return

  // Frames to Gemini pause while the screen is not resumed (backgrounded or covered).
  val lifecycleOwner = LocalLifecycleOwner.current
  DisposableEffect(lifecycleOwner) {
    val observer = LifecycleEventObserver { _, event ->
      when (event) {
        Lifecycle.Event.ON_PAUSE -> runtime.setPaused(true)
        Lifecycle.Event.ON_RESUME -> runtime.setPaused(false)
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

  LaunchedEffect(renderer, config.cameraOptions) { renderer.setCameraOptions(config.cameraOptions) }
  LaunchedEffect(renderer, config.backgroundRgba) {
    renderer.setClearColor(config.backgroundRgba?.toFloatArray())
  }
  LaunchedEffect(renderer, isInlineARActive, tlCaps.camera) {
    renderer.setArSurfacePreviewEnabled(isInlineARActive && tlCaps.camera)
  }
  LaunchedEffect(config, tlCaps) { runtime.configure(config, tlCaps) }
  LaunchedEffect(renderer, config.code, config.sceneUrl, tlCaps) {
    runtime.clear(renderer)
    val bytes =
      try {
        withContext(Dispatchers.IO) { loadGlbBytes(config, tlCaps) }
      } catch (e: CancellationException) {
        throw e
      } catch (e: Exception) {
        null
      }
    runtime.attach(renderer, bytes, isInlineARActive && tlCaps.camera, tlCaps)
  }
  LaunchedEffect(config.detections) { runtime.setDetections(config.detections) }
  AndroidView(factory = { ctx -> renderer.createView(ctx) }, modifier = Modifier.fillMaxSize())
}

/** Holds the per-view binding, features and Gemini session; main thread only. */
private class ViewRuntime(
  private val context: Context,
  private val simUi: androidx.compose.runtime.MutableState<SimUi>,
  private val simInput: SimInput,
  private val scopeRef: () -> NativeViewScope,
) {
  private var sim: XRSimWorld? = null
  private var simBridge: XRSimRenderBridge? = null
  private var simPlayer: SynthAudio.Player? = null
  private var simArActive = false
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
  private var detectionsJson = ""
  private var detectionRetries = 0
  private var appliedVariantName = ""
  private val detectionFlush = Runnable { locateDetections() }
  private val cameraFlush = Runnable {
    pendingCamera?.let { dispatchCamera(it) }
    pendingCamera = null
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
    config = next
    capabilities = nextCaps
    renderer?.let { applyRendererPostProcess(it, next) }
    binding?.let { b ->
      b.capabilities = nextCaps
      b.handsEnabled = next.handsEnabled && nextCaps.sensors
      renderer?.let { r -> applyVariantIfNeeded(b, r, next.variantName) }
    }
    features?.let { applyFeatureConfig(it, next) }
    sim?.let {
      applySimConfig(it, next)
      if (resetSim) it.reset()
    }
    if (geminiChanged) {
      holdToAsk?.cancel()
      gemini?.release()
      gemini = null
      holdToAsk = null
    }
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

  fun setPaused(value: Boolean) {
    paused = value
    frameSource?.paused = value
    detectionLoop?.paused = value
  }

  fun clear(renderer: ThreeLiveRenderer) {
    this.renderer = renderer
    appliedVariantName = ""
    simBridge?.dispose()
    simBridge = null
    features?.dispose()
    binding?.dispose()
    features = null
    binding = null
    sim = null
    simUi.value = SimUi()
    renderer.clear()
  }

  fun attach(
    renderer: ThreeLiveRenderer,
    bytes: ByteArray?,
    isInlineARActive: Boolean,
    caps: ThreeLiveCapabilities,
  ) {
    clear(renderer)
    capabilities = caps
    applyRendererPostProcess(renderer, config)
    syncOnDeviceDetection()
    if (bytes == null) return
    val glb = ByteBuffer.allocateDirect(bytes.size).order(ByteOrder.LITTLE_ENDIAN).put(bytes)
    glb.rewind()
    try {
      renderer.setCameraOptions(config.cameraOptions)
      renderer.load(glb)
      renderer.setArSurfacePreviewEnabled(isInlineARActive)
      val b = ThreeLiveRuntimeBinding(renderer, glb)
      b.capabilities = caps
      b.handsEnabled = config.handsEnabled && caps.sensors
      b.callbacks = callbacks
      binding = b
      if (config.variantName.isNotEmpty()) {
        applyVariantIfNeeded(b, renderer, config.variantName)
      }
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
      // Like web, detections are located again for every loaded scene.
      scheduleDetections()
    } catch (e: IllegalArgumentException) {
      // Not a valid GLB: keep showing the fallback.
    }
  }

  fun dispose() {
    main.removeCallbacks(cameraFlush)
    main.removeCallbacks(detectionFlush)
    detectionLoop?.stop()
    detectionLoop = null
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

  private fun applyRendererPostProcess(r: ThreeLiveRenderer, cfg: ThreeLiveConfig) {
    try {
      r.javaClass.getMethod("setToneMapping", String::class.java).invoke(r, cfg.toneMapping)
    } catch (_: Exception) {}
    try {
      r.javaClass
        .getMethod("setBloomOptions", java.lang.Boolean.TYPE, java.lang.Float.TYPE)
        .invoke(r, cfg.bloom, cfg.bloomRadius)
    } catch (_: Exception) {}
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
    f.tapeMeasureEnabled = sm == "tape" || sm == "both"
    f.measureUnit = cfg.measureUnit.ifEmpty { "auto" }
    f.selectedNodeIndex =
      if (cfg.selectedMesh.isNotEmpty()) (binding?.session?.nodeIndexOf(cfg.selectedMesh) ?: -1)
      else -1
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
private fun createRenderer(context: Context): ThreeLiveRenderer? {
  return try {
    ThreeLiveRenderers.installDefault()?.create(context)
  } catch (e: RuntimeException) {
    null
  } catch (e: UnsatisfiedLinkError) {
    null
  }
}

/** Compiles `code` or downloads the `sceneSrc` GLB (https only, no redirects, size-capped). */
private suspend fun loadGlbBytes(
  config: ThreeLiveConfig,
  capabilities: ThreeLiveCapabilities,
): ByteArray? {
  if (config.code.isNotEmpty()) {
    if (!capabilities.check(ThreeLiveCapability.SCRIPTS, "code")) return null
    return ThreeCompiler.compile(config.code, capabilities = capabilities).use { it.toByteArray() }
  }
  val url = config.sceneUrl
  if (url.isEmpty()) return null
  if (!capabilities.check(ThreeLiveCapability.REMOTE_CONTENT, "src", url)) return null
  val conn = URL(url).openConnection() as HttpURLConnection
  conn.connectTimeout = NETWORK_TIMEOUT_MS
  conn.readTimeout = NETWORK_TIMEOUT_MS
  conn.instanceFollowRedirects = false
  try {
    if (conn.responseCode != HttpURLConnection.HTTP_OK) return null
    if (conn.contentLengthLong > MAX_GLB_BYTES) return null
    conn.inputStream.use { input ->
      val out = ByteArrayOutputStream()
      val buf = ByteArray(64 * 1024)
      while (true) {
        val n = input.read(buf)
        if (n < 0) break
        out.write(buf, 0, n)
        if (out.size() > MAX_GLB_BYTES) return null
      }
      return out.toByteArray()
    }
  } finally {
    conn.disconnect()
  }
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
