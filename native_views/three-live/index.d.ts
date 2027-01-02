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

import * as React from 'react';

export interface ThreeLiveProps {
  id?: string;
  src?: string;
  sceneSrc?: string;
  iosSrc?: string;
  scriptSrc?: string;
  code?: string;
  /**
   * Domain kits for the scene script on web (`architecture`, `furniture`,
   * `industrial`, `interior`, `landscape`, `mechanical`, `science`, or `all`);
   * needs the `scripts` capability. Native views always include every kit.
   */
  kits?: string;
  sandbox?: 'worker' | 'iframe' | 'none' | string;
  poster?: string;
  scale?: string;
  cameraControls?: boolean | string;
  cameraOrbit?: string;
  camera?: string;
  cameraTarget?: string;
  minCameraOrbit?: string;
  maxCameraOrbit?: string;
  fieldOfView?: string;
  /** Minimum vertical field of view (e.g. `"12deg"`). */
  minFieldOfView?: string;
  /** Maximum vertical field of view (e.g. `"100deg"`; engine default is `30deg`). */
  maxFieldOfView?: string;
  /** Vertical architectural lens shift (rise/fall) as a fraction of viewport height in `[-0.35, 0.35]`. */
  cameraLensShift?: number | string;
  /** JSON one-shot camera framing command deduplicated by `rev`. */
  cameraAction?: string;
  /** Viewport-fill target (e.g. `0.72`, `"72%"`, or `"auto"`) for perspective AABB auto-framing when `cameraOrbit` has no explicit radius (web only). */
  cameraFitFill?: number | string;
  /** Selected mesh name (literal, preserving spaces/commas) or JSON array of mesh names when starting with `[`. */
  selectedMeshes?: string;
  /** Temporarily hidden mesh name (literal) or JSON array of mesh names when starting with `[`; empty restores meshes hidden via this prop. */
  hiddenMeshes?: string;
  ar?: boolean | string;
  arModes?: string;
  arScale?: 'auto' | 'fixed' | string;
  arPlacement?: 'floor' | 'wall' | string;
  /** Change this value to enter AR, or to leave it. Needs `ar` (Android, iOS). */
  arKey?: number | string;
  /** Whether to show the built-in View in AR button while `ar` is on (default `true`; Android, iOS). */
  arButton?: boolean | string;
  /** Tone-mapping exposure scalar (e.g. `1.2`) or `"auto"` for adaptive eye exposure. */
  exposure?: number | 'auto' | string;
  /** Minimum linear exposure bound when `exposure="auto"` (default `0.35`). */
  exposureMin?: number | string;
  /** Maximum linear exposure bound when `exposure="auto"` (default `2.5`). */
  exposureMax?: number | string;
  /** Adaptive exposure eye-adaptation speed when `exposure="auto"` (default `1.5`). */
  exposureSpeed?: number | string;
  environmentIntensity?: number | string;
  environmentImage?: string;
  skyboxImage?: string;
  /** Directional shadow darkness (0-1). Web only so far. */
  shadowIntensity?: number | string;
  /** Directional shadow softness (0-1). Web only so far. */
  shadowSoftness?: number | string;
  /** Short-range screen-space directional contact shadows. */
  screenSpaceContactShadows?: 'off' | 'on' | 'auto' | string;
  /** Maximum world-space raymarch distance in meters for screen-space contact shadows (`0.05`–`2.0`, default `0.3`). */
  screenSpaceContactShadowDistance?: number | string;
  /** Darkening strength for screen-space contact shadows (`0.0`–`1.0`, default `0.55`). */
  screenSpaceContactShadowIntensity?: number | string;
  toneMapping?: 'neutral' | 'aces' | 'agx' | 'reinhard' | 'none' | string;
  /** Real-time multi-light depth shadow maps (web only; unset leaves the engine default). */
  shadowMaps?: 'auto' | 'pcf' | 'off' | string;
  /** Scene rendering backend (web only; unset leaves the engine default). */
  renderer?: 'auto' | 'webgpu' | 'webgl2' | string;
  /** Dual-Kawase HDR emissive bloom strength (`0` disables; `> 0` or `true` enables viewport bloom). */
  bloom?: number | boolean | string;
  /** Soft-knee luminance threshold for HDR bloom extraction (default `0.62`). */
  bloomThreshold?: number | string;
  /** Upsample filter spread radius for Dual-Kawase bloom (default `0.75`). */
  bloomRadius?: number | string;
  /** Silhouette outline pass configuration (e.g. `true`, `'#38bdf8'`, `'#38bdf8 3.5 pulse'`, or `'none'`). */
  outline?: boolean | string;
  /** Automatically draw a silhouette outline around `selectedMeshes` when set. */
  outlineSelected?: boolean | string;
  /** Default `#rrggbb` silhouette outline color when `outline` or `outlineSelected` is active. */
  outlineColor?: string;
  autoplay?: boolean | string;
  animationName?: string;
  /** Active `KHR_materials_variants` material variant name (`""` or `"default"` restores the base look). */
  variantName?: string;
  autoRotate?: boolean | string;
  /** Milliseconds before auto-rotation resumes after the user interacts (web only; default 3000). */
  autoRotateDelay?: number | string;
  /** Turntable auto-rotation rate, e.g. `"30deg"`, `"0.5rad"`, `"100%"`, or a number of degrees (web only; default `"30deg"`). */
  rotationPerSecond?: number | string;
  plugins?: string;
  /** Spatial session mode (web only); anything but "none" loads the `three-live-xr` plugin on `<three-live>`. */
  xrMode?: 'none' | 'ar' | 'vr' | 'inline' | 'auto';
  xrDepth?: 'none' | 'occlusion' | 'occlusion-physics' | 'mesh';
  /** Hand tracking / gesture mode (`onGesture`). Native views poll the registered HandJointSource when != "none". */
  xrHands?: 'none' | 'gestures' | 'joints' | 'pinch';
  /** Desktop 3D room preview (web only; unrelated to the `xr-live-sim` props). */
  xrSimulator?: 'none' | 'living-room' | 'office' | 'tabletop';
  xrProfile?: 'auto' | 'quest3' | 'android-xr' | 'visionos';
  soundFeedback?: boolean | string;
  /** Loads the XRSpatial plugins on web; native views always apply XR traits. */
  xrSpatial?: boolean | string;
  /** Alias of `xrSpatial` for backward compatibility. */
  xrBlocks?: boolean | string;
  /** Plane detection; include "reticle" for a gaze reticle. */
  worldUnderstanding?: string;
  /** Drag (pinch on web) in empty space to paint 3D tubes; optional #rrggbb color. */
  spatialPaint?: string;
  allowRemoteSplats?: boolean | string;
  /** wss:// Gemini Live endpoint (proxy or ephemeral-token URL; never an API key). */
  geminiLiveUrl?: string;
  /** JSON Live API `setup` message sent first. */
  geminiLiveSetup?: string;
  /** Stream what the user sees to Gemini Live (default true; set false for audio/text only). */
  geminiStreamFrames?: boolean | string;
  /** Frame cadence in ms (clamped 250-10000; default 1000). */
  geminiFrameIntervalMs?: number | string;
  /** Automatic onObjectDetected source (default "none"). */
  objectDetection?: 'none' | 'gemini' | 'on-device';
  /** JSON `[{label, box}]` 2D detections (0-1 or 0-1000); each update fires onObjectDetected. */
  detections?: string;
  /** Bounding-box dimension callouts and/or interactive point-to-point tape measure. */
  spatialMeasure?: 'none' | 'bounds' | 'tape' | 'both' | boolean | string;
  /** Display unit for `spatialMeasure` callouts and tape segments. */
  measureUnit?: 'auto' | 'm' | 'cm' | 'mm' | 'in' | 'ft-in' | string;
  /** Change this value to clear active and locked tape-measure segments without toggling `spatialMeasure`. */
  measureClearRevision?: number | string;
  /** Grid, surface, and socket snapping mode (`true`, `"grid"`, `"surface"`, `"socket"`). */
  magneticSnap?: boolean | string;
  /** Grid snap increment in meters (e.g. `0.05` for 5 cm). */
  snapGrid?: number | string;
  /** Rotation snap increment in degrees (e.g. `15`). */
  snapAngle?: number | string;
  /** Hands-free gaze-and-dwell activation mode (`"off"`, `"auto"`, `"on"`). */
  gazeDwell?: 'off' | 'auto' | 'on' | boolean | string;
  /** Default gaze dwell duration in ms (clamped 250-10000; default 1200). */
  dwellTime?: number | string;
  /** Assembly explosion factor in `[0..1]`. */
  explode?: number | string;
  /** Explosion layout trajectory mode. */
  explodeMode?:
    | 'radial'
    | 'axial-x'
    | 'axial-y'
    | 'axial-z'
    | 'hierarchical'
    | string;
  /** Multiplier (0..10) applied to exploded part travel distances (default 1.5). */
  explodeScale?: number | string;
  /** Cross-section cut plane specification (`"none"`, `"x:0.2"`, `"y:0.0"`, `"-z:0.1"`, `"interactive"`). */
  sectionPlane?: string;
  /** Visibility of the section-plane drag gizmo on `<three-live>` while `sectionPlane` is active (web only; default `"auto"`). */
  sectionGizmo?: 'auto' | 'always' | 'none';
  /** Cross-section cap fill mode when `sectionPlane` is active: `"solid"` fills closed mesh cuts with flat poché caps, `"none"` (default) leaves them open (web only). */
  sectionCap?: 'none' | 'solid';
  /** Matte poché `#rrggbb` / `#rgb` color for back-faces a `sectionPlane` exposes (web only). */
  sectionCapColor?: string;
  /** Dollhouse cutaway for `userData.xr.cutaway` meshes: `"auto"` (default) hides them while the camera is outside, `"off"` always draws them. */
  cutaway?: 'auto' | 'off';
  /** Persistence namespace for saving and restoring manipulated object poses across reloads. */
  persistentAnchors?: string;
  /** Sync persisted anchor poses into the URL `#xr-state=` hash (web only). */
  persistUrlHash?: boolean | string;
  /** Room-scale teleportation and snap-turn mode (`"none"`, `"teleport"`, `"snap-turn"`, `"smooth"`, `"teleport snap-turn"`). */
  locomotion?: string;
  /** Discrete yaw step in degrees (15..90) for thumbstick snap-turn (default 30). */
  snapTurnDeg?: number | string;
  /** 120ms peripheral comfort vignette during teleports and snap-turns (default true). */
  comfortVignette?: boolean | string;
  /** Co-presence room name or `wss://` relay URL for multi-user shared scenes. */
  sharedRoom?: string;
  /** Opt-in WebRTC spatial voice chat signaling and HRTF distance attenuation in `sharedRoom`. */
  sharedRoomVoice?: boolean | string;
  /** Local participant display name for `sharedRoom`. */
  peerName?: string;
  /** Local participant `#rrggbb` accent color for `sharedRoom`. */
  peerColor?: string;
  /**
   * Camera mode for the node with a `character` trait: `""` keeps the trait's mode,
   * `"none"` disables the controller. Keyboard, gamepad, and an on-screen joystick drive it.
   */
  characterController?:
    | ''
    | 'third-person'
    | 'first-person'
    | 'top-down'
    | 'fixed-camera'
    | 'none'
    | string;
  /** Character walk speed override in m/s (0.1-20). */
  characterSpeed?: number | string;
  /** Character jump velocity override in m/s (0-30). */
  characterJump?: number | string;
  /** On-screen joystick and buttons (`auto`: touch screens only). */
  touchJoystick?: 'auto' | 'always' | 'none' | string;
  /** Steps nodes with an `agent` trait (default true). */
  steeringAgents?: boolean | string;
  /** Firing mode for `integrity` targets. Contacts, zones, and spawners work in every mode. */
  hitZones?: 'off' | 'projectile' | 'hitscan' | 'contact' | string;
  /** Shots per second (0.1-30, default 4). */
  fireRate?: number | string;
  /** Projectile speed in m/s (default 14). */
  projectileSpeed?: number | string;
  /** Projectile gravity in m/s^2 (0 for straight shots). */
  projectileGravity?: number | string;
  /** Integrity removed per shot (default 25). */
  hitAmount?: number | string;
  /** Tracks objective nodes, score, attempts, and the timer, and shows the HUD. */
  objectives?: boolean | string;
  /** Countdown in seconds; reaching 0 ends the scenario with `timeout`. */
  scenarioTimer?: number | string;
  /** Score that ends the scenario with `pass`. */
  targetScore?: number | string;
  /** Allowed failures before `fail`; unlimited when unset. */
  attempts?: number | string;
  /** Score, timer, and attempts overlay. */
  simHud?: 'auto' | 'minimal' | 'none' | string;
  /** Procedural audio cues from `audioCues` traits. */
  synthAudio?: boolean | string;
  /** Cue volume 0-1 (default 0.7). */
  synthVolume?: number | string;
  /** Change this value to restart the simulation. */
  scenarioResetKey?: number | string;
  /** Procedural daylight hour (0-24), solar event name (e.g. `"golden-hour"`), or `"off"`. */
  timeOfDay?: number | string;
  /** Declarative lighting mood preset name defined by the scene or built-in preset. */
  mood?: string;
  /** Fallback sun azimuth angle in degrees when no geographic solar coordinates are set. */
  sunAzimuth?: number | string;
  /** Interior/punctual lamp control during procedural daylight. */
  daylightLamps?: 'auto' | 'all-punctual' | 'on' | 'off' | string;
  /** Procedural sky dome mode. */
  sky?: 'auto' | 'gradient' | 'atmospheric' | 'twilight' | 'none' | string;
  /** Procedural sky cloud coverage factor in `[0..1]`. */
  skyClouds?: number | string;
  /** Desaturation / neutrality blend for the procedural sky IBL in `[0..1]`. */
  iblNeutrality?: number | string;
  /** Geographic latitude in degrees (`-90..90`) for physical solar ephemeris. */
  solarLatitude?: number | string;
  /** Geographic longitude in degrees (`-180..180`) for physical solar ephemeris. */
  solarLongitude?: number | string;
  /** ISO calendar date (`YYYY-MM-DD`) for physical solar ephemeris. */
  solarDate?: string;
  /** UTC timezone offset in hours for physical solar ephemeris. */
  solarTz?: number | string;
  /** Scene yaw offset in degrees aligning true north for physical solar ephemeris. */
  northYaw?: number | string;
  /** Distance fog specification (e.g. `"exp2"`, `"linear"`, `"off"`). */
  fog?: string;
  /** Camera navigation mode (`"orbit"`, `"walkthrough"`, or `"fly"`). */
  navigation?: 'orbit' | 'walkthrough' | 'fly' | string;
  /** Walkthrough camera vertical FOV (e.g. `"75deg"` or `"inherit"`). */
  walkFov?: number | string;
  /** Pointer drag-look direction in walkthrough mode (`"grab"` or `"fps"`). */
  dragLook?: 'grab' | 'fps' | string;
  /** Show the walkable floor click-to-glide hover ring in walkthrough mode (default true). */
  hoverRing?: boolean | string;
  /** Walkthrough collision detection mode (`"auto"` or `"none"`). */
  collision?: 'auto' | 'none' | string;
  /** Per-mesh triangle budget for untagged walkthrough mesh colliders. */
  collisionMaxMeshTris?: number | string;
  /** Maximum reach distance in meters for walkthrough interactivity triggers. */
  interactDistance?: number | string;
  /** Automatically trigger proximity doors during walkthrough. */
  autoOpenDoors?: boolean | string;
  /** Show the built-in named camera bookmark bar when bookmarks exist. */
  bookmarksUi?: boolean | string;
  /** Named camera bookmark to smoothly jump to. */
  bookmarkName?: string;
  /** Change this value to reset the camera to the scene default / configured `cameraOrbit`. */
  cameraResetKey?: number | string;
  /** Built-in layers panel toggle/placement (e.g. `true`, `false`, `"top-right collapsed"`). */
  layersUi?: boolean | string;
  /** Comma-separated list of scene layer names to hide (empty restores all layers). */
  hiddenLayers?: string;
  /** Single scene layer name to isolate (empty clears solo mode). */
  soloLayer?: string;
  /** Declarative rendering quality preset. */
  quality?: 'auto' | 'low' | 'medium' | 'high' | 'ultra' | string;
  /** Ambient occlusion mode. */
  ambientOcclusion?: 'off' | 'gtao' | 'bake' | 'auto' | string;
  /** Screen-space ambient occlusion intensity multiplier. */
  ambientOcclusionIntensity?: number | string;
  /** Screen-space ambient occlusion sampling radius in meters. */
  ambientOcclusionRadius?: number | string;
  /** Screen-space ambient occlusion quality tier. */
  ambientOcclusionQuality?: 'auto' | 'low' | 'medium' | 'high' | string;
  /** Real-time shadow map resolution in pixels (e.g. `1024`, `2048`, `4096`). */
  shadowMapSize?: number | string;
  /** Maximum number of simultaneously active local punctual lights. */
  maxActiveLocalLights?: number | string;
  /** Maximum number of shadow-casting local punctual lights. */
  maxLocalShadowLights?: number | string;
  /** Procedural preset texture mode when compiling scripts (`"embed"` or `"defer"`). */
  proceduralTextures?: 'embed' | 'defer' | string;
  /** JSON scene edit command forwarded to `three-live/edits` / native `SceneEditor`. */
  editPayload?: string;
  /** Change this value to execute `editPayload` without a full scene reload. */
  editRevision?: number | string;
  /** Optional JSON photo capture options (`{scale, maxDimension, mimeType}`). */
  photoCaptureOptions?: string;
  /** Change this value to capture a clean HUD-free viewport photo snapshot. */
  photoCaptureRevision?: number | string;
  /** Show the built-in floating joint slider overlay on web when a robotics GLB loads. */
  roboticsUi?: boolean | string;
  /** Show the built-in floating replay scrubber bar on web when a robotics recording loads. */
  roboticsReplayUi?: boolean | string;
  /** Display 3D RGB coordinate-frame triads on robotics links and frames. */
  roboticsFrames?: boolean | string;
  /** Optional `.tlrec` recording URL or `blobId` to bind onto a loaded robotics model. */
  roboticsRecording?: string;
  /** Fired once a scene loads with flat metadata summaries for progressive-disclosure controls. */
  onSceneLoaded?: (event: {
    hasWalkable: boolean;
    hasBookmarks: boolean;
    bookmarkNamesJson: string;
    hasSolar: boolean;
    solarMetaJson: string;
    layerNamesJson: string;
    meshCount: number;
    triCount: number;
    cameraTarget?: string;
    threeLiveJson?: string;
    detectedPluginsJson?: string;
  }) => void;
  /** Fired when script compilation or scene loading fails (`stage` is `"script"` or `"load"`). */
  onError?: (event: {message: string; stage: string}) => void;
  /** `mesh` is the glTF mesh name (node name when unnamed); `hitX/Y/Z` are world-space hit meters and `hitNX/Y/Z` are the unit hit normal when available (else `0`). */
  onMeshClick?: (event: {
    mesh: string;
    nodeIndex: number;
    hitX: number;
    hitY: number;
    hitZ: number;
    hitNX: number;
    hitNY: number;
    hitNZ: number;
  }) => void;
  /** Fired when navigation mode changes (e.g. orbit, walkthrough, fly). */
  onNavigationChange?: (event: {mode: string; flying: boolean}) => void;
  /** Fired as AR starts, finds a surface, places the model, and ends (Android, iOS). */
  onArStatus?: (event: {status: 'searching' | 'ready' | 'placed' | 'off'}) => void;
  /** Fired when the active camera bookmark changes. */
  onBookmarkChange?: (event: {index: number; name: string; lensShift?: number}) => void;
  /** Fired when scene layer visibility or solo state changes (`layersJson` is JSON `LayerInfo[]`). */
  onLayersChange?: (event: {layersJson: string; solo: string}) => void;
  /** Fired after a reactive `photoCaptureRevision` snapshot finishes or fails. */
  onPhotoCaptured?: (event: {
    revision: number;
    filePath: string;
    blobId?: string;
    width: number;
    height: number;
    fovDeg: number;
    visibleNamesJson: string;
    walkPoseJson?: string;
    error: string;
  }) => void;
  /** Fired after `editRevision` executes `editPayload`. */
  onEditResult?: (event: {
    revision: number;
    op: string;
    status: string;
    applied: boolean;
    undoDepth: number;
    reclaimedBytes: number;
    error: string;
    warningsJson: string;
  }) => void;
  /** `orbit` is a `camera-orbit` string; theta/phi in degrees, distance in meters. */
  onCameraChange?: (event: {
    orbit: string;
    theta: number;
    phi: number;
    distance: number;
    zoom: number;
    target?: string;
    pitchDeg?: number;
  }) => void;
  /** Fired when a `KHR_materials_variants` material variant is applied (`variantName` is `""` for default). */
  onVariantApplied?: (event: {variantName: string}) => void;
  onInteractivityEvent?: (event: {event: string; payload: string}) => void;
  onGesture?: (event: {
    hand: string;
    gesture: string;
    confidence: number;
  }) => void;
  onObjectDetected?: (event: {
    label: string;
    x: number;
    y: number;
    z: number;
  }) => void;
  onTranscript?: (event: {
    speaker: string;
    text: string;
    isFinal: boolean;
  }) => void;
  onHoldToAsk?: (event: {
    mesh: string;
    transcript: string;
    prompt: string;
  }) => void;
  onHandlesChange?: (event: {
    mesh: string;
    scale: number;
    yawDeg: number;
  }) => void;
  onPaintStroke?: (event: {
    index: number;
    points: number;
    lengthMeters: number;
  }) => void;
  onMeasureStart?: (event: {
    x: number;
    y: number;
    z: number;
  }) => void;
  onMeasureComplete?: (event: {
    distanceMeters: number;
    formatted: string;
    startX: number;
    startY: number;
    startZ: number;
    endX: number;
    endY: number;
    endZ: number;
  }) => void;
  onSnap?: (event: {
    node: string;
    socket: string;
    mode: string;
    x: number;
    y: number;
    z: number;
  }) => void;
  onUnsnap?: (event: {node: string; socket: string}) => void;
  onGazeDwell?: (event: {
    node: string;
    action: string;
    x: number;
    y: number;
    z: number;
  }) => void;
  onExplodeChange?: (event: {factor: number; source: string}) => void;
  onAnchorsRestored?: (event: {count: number; source: string}) => void;
  onTeleport?: (event: {
    x: number;
    y: number;
    z: number;
    yawDeg: number;
  }) => void;
  onPeerJoin?: (event: {peerId: string; name: string; color: string}) => void;
  onPeerLeave?: (event: {peerId: string; name: string; color: string}) => void;
  onPeerSync?: (event: {peerId: string; nodeId: string}) => void;
  onPeerRtcSignal?: (event: {
    peerId: string;
    targetPeerId: string;
    signalType: string;
    sdp: string;
    candidate: string;
    sdpMid: string;
    sdpMLineIndex: number;
  }) => void;
  onCharacterJump?: (event: {
    node: string;
    x: number;
    y: number;
    z: number;
  }) => void;
  onCharacterLand?: (event: {node: string; fallSpeed: number}) => void;
  onAgentStateChange?: (event: {
    node: string;
    state: string;
    target: string;
  }) => void;
  onAgentReach?: (event: {agent: string; target: string}) => void;
  onHit?: (event: {
    target: string;
    source: string;
    amount: number;
    remaining: number;
  }) => void;
  onDepleted?: (event: {
    target: string;
    group: string;
    scoreValue: number;
  }) => void;
  onZoneEnter?: (event: {zone: string; node: string; group: string}) => void;
  onZoneExit?: (event: {zone: string; node: string; group: string}) => void;
  onSpawn?: (event: {spawner: string; instance: string; index: number}) => void;
  onObjective?: (event: {
    node: string;
    tag: string;
    type: string;
    amount: number;
    totalScore: number;
    remainingRequired: number;
    outOfOrder: boolean;
  }) => void;
  /** `attemptsLeft` and `timeRemaining` are -1 when unlimited / untimed. */
  onScoreChange?: (event: {
    score: number;
    delta: number;
    attemptsLeft: number;
    timeRemaining: number;
  }) => void;
  onScenarioEnd?: (event: {
    outcome: 'pass' | 'fail' | 'timeout' | string;
    finalScore: number;
    elapsedSec: number;
  }) => void;
  /** Fired when robotics metadata/joints/frames/recording state changes on a robotics GLB. */
  onRoboticsState?: (event: {
    ready: boolean;
    robotIdsJson: string;
    jointsJson: string;
    framesJson: string;
    selectedLinkJson: string;
    replayStateJson: string;
  }) => void;
  /** Throttled (~15 Hz) replay playhead, gap status, and live end-effector FK updates. */
  onRoboticsReplayTick?: (event: {
    currentTimeNs: number;
    durationNs: number;
    playing: boolean;
    speed: number;
    looping: boolean;
    overallStatus: string;
    activeGapJson: string;
    eePoseJson: string;
  }) => void;
  /** Throttled (~10 Hz while playing, immediate on transport actions) glTF animation state updates. */
  onAnimationTick?: (event: {
    activeIndex: number;
    activeName: string;
    currentTimeSec: number;
    durationSec: number;
    playing: boolean;
    speed: number;
    looping: boolean;
  }) => void;
  width?: string | number;
  height?: string | number;
  style?: React.CSSProperties;
  fallback?: React.ReactNode;
  children?: React.ReactNode;
}

export interface ThreeLiveHostFunctions {
  'threeLive.readCamera': {
    params: {viewId?: string};
    returns: {
      orbit: string;
      target: string;
      fovDeg: number;
      lensShift: number;
      navigationMode: string;
      walkPose?: Record<string, unknown> | null;
      sceneThreeLive?: Record<string, unknown> | null;
    };
  };
  'threeLive.getBounds': {
    params: {viewId?: string; meshes?: string[]};
    returns: {
      min: [number, number, number];
      max: [number, number, number];
      center: [number, number, number];
      size: [number, number, number];
      radius: number;
    };
  };
  'threeLive.capturePhoto': {
    params: {
      viewId?: string;
      /** Capture options. `mimeType` currently applies on Web; Android and iOS encode PNG (`image/png`). */
      options?: {scale?: number; maxDimension?: number; mimeType?: string};
    };
    returns: {
      blobId: string;
      mimeType: string;
      byteLength: number;
      width: number;
      height: number;
      fovDeg: number;
      visibleNames: string[];
      walkPose?: Record<string, unknown> | null;
    };
  };
  'threeLive.activateAR': {
    params: {viewId?: string};
    returns: {
      supported: boolean;
      activated?: boolean;
      mode?: string;
      status?: string;
    };
  };
  'threeLive.exportModel': {
    params: {viewId?: string; format: 'glb' | 'usdz'};
    returns: {
      blobId: string;
      mimeType: string;
      byteLength: number;
      name?: string;
    };
  };
  'threeLive.encodeSceneLink': {
    params: {code: string};
    returns: {
      param: string;
      hash: string;
      payload: string;
      byteLength: number;
      encodedLength: number;
    };
  };
  'threeLive.decodeSceneLink': {
    params: {payload: string};
    returns: {
      code: string;
      byteLength: number;
    };
  };
  'threeLive.robotics': {
    params: {
      viewId?: string;
      op:
        | 'getState'
        | 'setJoint'
        | 'setJoints'
        | 'resetPose'
        | 'setFramesVisible'
        | 'selectLinkForNode'
        | 'loadRecording'
        | 'unloadRecording'
        | 'play'
        | 'pause'
        | 'seek'
        | 'setSpeed'
        | 'setLoop';
      id?: string;
      value?: number;
      values?: Record<string, number>;
      visible?: boolean;
      nodeIndex?: number;
      url?: string;
      blobId?: string;
      timeNs?: number;
      speed?: number;
      loop?: boolean;
    };
    returns: {
      ok: boolean;
      supported: boolean;
      ready?: boolean;
      robotIds?: string[];
      joints?: unknown[];
      frames?: unknown[];
      framesVisible?: boolean;
      selectedLink?: Record<string, unknown> | null;
      eePose?: Record<string, unknown> | null;
      replayState?: Record<string, unknown> | null;
      error?: string;
    };
  };
  'threeLive.animation': {
    params: {
      viewId?: string;
      op:
        | 'getState'
        | 'selectClip'
        | 'play'
        | 'pause'
        | 'seek'
        | 'setSpeed'
        | 'setLoop';
      index?: number;
      name?: string;
      play?: boolean;
      timeSec?: number;
      speed?: number;
      looping?: boolean;
    };
    returns: {
      ok: boolean;
      ready: boolean;
      clips: Array<{index: number; name: string; durationSec: number}>;
      activeIndex: number;
      activeName: string;
      playing: boolean;
      currentTimeSec: number;
      durationSec: number;
      speed: number;
      looping: boolean;
      error?: string;
    };
  };
}

export type ThreeLiveHostFunctionId = keyof ThreeLiveHostFunctions;

export declare const ThreeLive: React.FC<ThreeLiveProps>;
export default ThreeLive;
