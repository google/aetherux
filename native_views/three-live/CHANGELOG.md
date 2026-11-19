# Changelog — `@aether/three-live`

## Unreleased

*   Native view contract 3: `"contract": "^3"`. The per-instance fallback is the
    `fallback={…}` prop (the web template's `${fallback}`); the view takes no
    children.
*   Web: a view whose XR props are bound to state boots as `<xr-live>` even
    when every bound prop starts at its "off" value (`sectionPlane="none"`,
    `explode={0}`, ...), so later updates reach the spatial plugins instead of
    a `<three-live>` without them. An XR value that still reaches a
    `<three-live>` logs a warning.
*   Web: reactive props whose reactive name is their attribute name
    (`explode`, `locomotion`, `objectives`, `attempts`, `bloom`, `outline`)
    no longer re-trigger their own update, and boolean ones (`objectives`) are
    no longer dropped when set.

## 1.2.2

*   Aligned `@aether/three-live` package version and Android Maven dependencies
    to `com.google.threelive:compiler:1.2.2` and
    `com.google.threelive:filament:1.2.2`.
*   Added post-processing and tone mapping props across Web, Android, and iOS:
    *   `toneMapping` (reactive, enum `neutral` | `aces` | `agx` | `reinhard` |
        `none`), `bloom`, `bloomThreshold`, `bloomRadius`, `outline`,
        `outlineSelected`, and `outlineColor`.
*   Added `KHR_materials_variants` support:
    *   Reactive `variantName` prop and `onVariantApplied` event
        (`{variantName}`) across Web, Android
        (`XRLiveRuntimeSession.selectVariant`), and iOS / visionOS
        (`XRLiveRealityKitSession`).
*   Added WebRTC spatial voice chat support for `shared-room`:
    *   `sharedRoomVoice` prop and `onPeerRtcSignal` event (`{peerId,
        targetPeerId, signalType, sdp, candidate, sdpMid, sdpMLineIndex}`)
        across Web, Android, and iOS.
*   Sync `selectedMesh` into native `XRSpatialFeatures.selectedNodeIndex` /
    `XRSpatialRealityKitFeatures.selectedNodeIndex` for
    `dimensions.showOnSelect`.

## 1.2.1

*   Added the 5 `xr-live-sim` interactive simulation plugins across Web, Android
    (Filament + `XRSimRenderBridge`), and iOS / visionOS (RealityKit +
    `XRSimRealityKitBridge`):
    *   Props: `characterController`, `characterSpeed`, `characterJump`,
        `touchJoystick`, `steeringAgents`, `hitZones`, `fireRate`,
        `projectileSpeed`, `projectileGravity`, `hitAmount`, `objectives`,
        `scenarioTimer`, `targetScore`, `attempts`, `simHud`, `synthAudio`,
        `synthVolume`, and `scenarioResetKey`.
    *   Events: `onCharacterJump`, `onCharacterLand`, `onAgentStateChange`,
        `onAgentReach`, `onHit`, `onDepleted`, `onZoneEnter`, `onZoneExit`,
        `onSpawn`, `onObjective`, `onScoreChange`, and `onScenarioEnd`.
*   Added the 7 extended `XRSpatial` plugins (`spatialMeasure`, `measureUnit`,
    `magneticSnap`, `snapGrid`, `snapAngle`, `gazeDwell`, `dwellTime`,
    `explode`, `explodeMode`, `explodeScale`, `sectionPlane`,
    `persistentAnchors`, `persistUrlHash`, `locomotion`, `snapTurnDeg`,
    `comfortVignette`, `sharedRoom`, `peerName`, `peerColor`) and events
    (`onMeasureComplete`, `onSnap`, `onUnsnap`, `onGazeDwell`,
    `onExplodeChange`, `onAnchorsRestored`, `onTeleport`, `onPeerJoin`,
    `onPeerLeave`, `onPeerSync`).
*   Gemini Live streams what the user sees on Android and iOS too (rendered
    scene; plus the camera feed in iOS AR mode), matching web: about 1 fps,
    768 px JPEG, only after the session connects on a user interaction, and
    paused while the app is in the background. New props on all platforms:
    `geminiStreamFrames` (default `true`) and `geminiFrameIntervalMs`
    (default 1000).
*   New reactive `detections` prop (JSON `[{label, box}]`, 0-1 or Gemini
    0-1000 boxes): each update locates the boxes in 3D from the current
    camera and fires `onObjectDetected {label, x, y, z}` on web, Android and
    iOS. Previously `onObjectDetected` never fired in the view.
*   New `objectDetection` prop (`none` default, `gemini`, `on-device`).
    *   `gemini` exposes a `report_objects` tool to Gemini Live; objects the
        model reports fire `onObjectDetected`, located with the camera of the
        frame it saw. Needs `geminiLiveSetup` (or the tool declared in a
        locked ephemeral-token setup).
    *   `on-device` runs an ~2 Hz capture → detect → 3D locate loop using the
        registered on-device detector (`ThreeLiveObjectDetectors` on Android,
        e.g. `com.google.threelive:detect-mlkit` via
        `ThreeLiveMlKitDetector.install()`; `XRObjectDetectors` / default
        `XRVisionDetector` on iOS). No-op on web or when no detector is
        installed on Android.
*   `xrHands` and `onGesture {hand, gesture, confidence}` are now supported on
    Android and iOS / visionOS in addition to web. When `xrHands != "none"`,
    the native views poll the registered hand joint source each frame
    (`HandJointSources.current()` on Android, e.g.
    `com.google.threelive:hands-androidxr` via
    `ThreeLiveAndroidXrHands.install(session)` or
    `com.google.threelive:hands-mediapipe` via
    `ThreeLiveMediaPipeHands.install(...)`; `XRHandJointSources.current()` on
    iOS / visionOS, e.g. `XRHandTrackingSource.install()` in a visionOS
    `ImmersiveSpace` or `XRMediaPipeHandJointSource.install()`), feed wrist
    poses into hand-anchored lazy-follow traits, and fire `onGesture` on change.
*   Gaussian splat rendering (`userData.xr.splatUrl` + `allowRemoteSplats`):
    native views now fetch, parse (`.splat` and `.spz` v2/v3), depth-sort, and
    render Gaussian splat clouds on Android (Filament GPU custom material /
    unlit billboard quads up to 1 M splats) and iOS / visionOS (RealityKit
    `LowLevelMesh` GPU path on iOS 18+ / visionOS 2+ up to 1 M splats, with
    `MeshResource` fallback on iOS 15–17).
*   Aligned `@aether/three-live` package version and Android Maven dependencies
    to `com.google.threelive:compiler:1.2.1` and
    `com.google.threelive:filament:1.2.1`.

## 1.2.0

*   Android renders scenes: the view uses the `ThreeLiveRenderer` registered
    with `ThreeLiveRenderers`, installing the Filament renderer
    (`com.google.threelive:filament`) by default. Apps can register their own
    renderer instead. `src` / `sceneSrc` GLB URLs (https) now load on Android,
    not just `code`. `ThreeLiveRenderBridge` is deprecated and no longer called.
*   Native events: `onCameraChange` (orbit camera; settles after 150 ms) on
    Android and iOS; `onHandlesChange` and `onPaintStroke` (`handles` traits
    and the `spatialPaint` prop) on Android and iOS; `onTranscript` and
    `onHoldToAsk` through the native Gemini Live client (`geminiLiveUrl`,
    `geminiLiveSetup`; connects on the first tap or long press). `onGesture`
    and `onObjectDetected` stay web-only in the view (the libraries expose
    the classifiers for visionOS / Android XR hosts).
*   `onMeshClick` `mesh` is now the glTF mesh name on every platform (node name
    when the node has no named mesh). `onCameraChange` adds numeric `theta`,
    `phi` (degrees), `distance` (meters) and `zoom`; the web `orbit` string now
    uses the element's degree values (it previously treated them as radians).
*   `spatialPaint`, `geminiLiveUrl` and `geminiLiveSetup` are no longer
    web-only. Android hold-to-ask speech needs `RECORD_AUDIO`; iOS needs
    `NSMicrophoneUsageDescription` and `NSSpeechRecognitionUsageDescription`.
*   Web: loads only `xr-live-full.js`, which now bundles the XR Blocks plugins
    (the separate `xr-live-blocks.js` vendor entry is gone).
*   Android Maven dependencies `com.google.threelive:compiler` and
    `com.google.threelive:filament` (published by the three-live release
    workflow; until they reach a public repository, build them with
    `gradle publishToMavenLocal` from github.com/google/three-live).

## 1.1.0

*   Web-only spatial props: `xrMode`, `xrDepth`, `xrHands`, `xrSimulator`,
    `xrProfile`, `soundFeedback`, `xrBlocks`, `worldUnderstanding`,
    `spatialPaint`, `allowRemoteSplats`, `geminiLiveUrl`, and
    `geminiLiveSetup` (Gemini Live connects on the first user interaction).
    Cross-platform: `environmentIntensity` (alias of `exposure`).
*   Events: `onMeshClick` now also reports `nodeIndex` (`mesh` is the glTF
    mesh name on web and the node name on Android/iOS) and
    `onInteractivityEvent` reports `KHR_interactivity` `event/send` on all
    platforms. Web only: `onCameraChange` (now dispatched; settles after
    150 ms), `onGesture`, `onObjectDetected`, `onTranscript`, `onHoldToAsk`,
    `onHandlesChange`, `onPaintStroke`.
*   Web: SSR renders an `<ae-three-live>` placeholder (showing the fallback
    children) that the script turns into `<three-live>` or, when a spatial
    prop is set, `<xr-live>` after loading `xr-live-full.js` (plus
    `xr-live-blocks.js` for XR Blocks features). Reactive `cameraOrbit`,
    `cameraTarget`, `selectedMesh`, and `animationName` updates now reach the
    element. The AR button keeps following `ar` (or an `xrMode` of
    `ar` / `vr` / `auto`).
*   Android / iOS: scenes compiled from `code` (and `.glb` sources on iOS) run
    their `KHR_interactivity` behaviors and lazy-follow / orbit traits through
    `XRLiveRuntimeSession`; taps dispatch into the graph and `onMeshClick`.
    Android hosts connect their renderer through `ThreeLiveRenderBridge`
    (picks in, transform / visibility / material changes out).
*   Fix: the iOS SPM product is `ThreeLiveCompiler`.

## 1.0.0

*   Initial release of `@aether/three-live` (`<ThreeLive>` / `ThreeLive(...)`)
    for Android (Filament), iOS (RealityKit / SceneKit), and Web (Three.js +
    `<model-viewer>`).
