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

(function() {
// The SSR placeholder <ae-three-live> shows the `fallback` until this
// script creates the real <three-live> element, so no viewer (and no WebGL
// context or scene fetch) is created and then thrown away.
// The package root, from this script's own URL
// (`<root>/web/three_live_view.js`), so the view's assets load when the app is
// hosted under a sub-path.
const BASE = (() => {
  const src = document.currentScript && document.currentScript.src;
  return src ? new URL('../', src).pathname : '/native_views/ThreeLive/';
})();
const BOOL_ATTRS = [
  'ar',
  'camera-controls',
  'autoplay',
  'auto-rotate',
  'sound-feedback',
  'allow-remote-splats',
  'xr-spatial',
  'xr-blocks',
  'persist-url-hash',
  'outline-selected',
  'shared-room-voice',
  'objectives',
  'synth-audio',
  'auto-open-doors',
  'bookmarks-ui',
];
// Attributes whose "off" value must be removed rather than passed through.
const OFF_VALUES = {
  'xr-mode': 'none',
  'xr-depth': 'none',
  'xr-hands': 'none',
  'xr-simulator': 'none',
  'xr-profile': 'auto',
  'world-understanding': 'false',
  'spatial-paint': 'false',
  'spatial-measure': 'none',
  'measure-unit': 'auto',
  'magnetic-snap': 'false',
  'gaze-dwell': 'off',
  'dwell-time': '1200',
  'explode': '0',
  'explode-mode': 'radial',
  'explode-scale': '1.5',
  'section-plane': 'none',
  'persistent-anchors': 'false',
  'locomotion': 'none',
  'snap-turn-deg': '30',
  'comfort-vignette': 'true',
  'shared-room': 'false',
  'bloom': '0',
  'outline': 'none',
  // xr-live-sim: absent means the default.
  'steering-agents': 'true',
  'hit-zones': 'off',
  'touch-joystick': 'auto',
  // The engine reads "auto" as no attribute; a binding that returns to it
  // drops the attribute (the runtime never writes an empty value back).
  'section-gizmo': 'auto',
  'section-cap': 'none',
  'camera-fit-fill': 'auto',
  'camera-lens-shift': '0',
  'cutaway': 'auto',
  'shadow-maps': 'auto',
  'renderer': 'auto',
  'sky': 'auto',
  'hover-ring': 'true',
  'collision': 'auto',
  'layers-ui': 'false',
  'quality': 'auto',
  'ambient-occlusion': 'off',
  'ambient-occlusion-quality': 'auto',
  'procedural-textures': 'embed',
};
const OPTIONAL_ATTRS = [
  'src',
  'scene-src',
  'ios-src',
  'script-src',
  'code',
  'kits',
  'poster',
  'scale',
  'camera-orbit',
  'camera-target',
  'min-camera-orbit',
  'max-camera-orbit',
  'field-of-view',
  'min-field-of-view',
  'max-field-of-view',
  'camera-lens-shift',
  'data-camera-action',
  'camera-fit-fill',
  'selected-meshes',
  'data-hidden-meshes',
  'exposure',
  'exposure-min',
  'exposure-max',
  'exposure-speed',
  'environment-intensity',
  'environment-image',
  'skybox-image',
  'bloom',
  'bloom-threshold',
  'bloom-radius',
  'outline',
  'outline-color',
  'animation-name',
  'variant-name',
  'auto-rotate-delay',
  'rotation-per-second',
  'shadow-maps',
  'renderer',
  'plugins',
  'world-understanding',
  'spatial-paint',
  'data-gemini-live-url',
  'data-gemini-live-setup',
  'data-gemini-stream-frames',
  'data-gemini-frame-interval-ms',
  'detections',
  'spatial-measure',
  'measure-unit',
  'data-measure-clear-revision',
  'magnetic-snap',
  'snap-grid',
  'snap-angle',
  'gaze-dwell',
  'dwell-time',
  'explode',
  'explode-mode',
  'explode-scale',
  'section-plane',
  'section-gizmo',
  'section-cap',
  'section-cap-color',
  'cutaway',
  'persistent-anchors',
  'locomotion',
  'snap-turn-deg',
  'comfort-vignette',
  'shared-room',
  'peer-name',
  'peer-color',
  'character-controller',
  'character-speed',
  'character-jump',
  'fire-rate',
  'projectile-speed',
  'projectile-gravity',
  'hit-amount',
  'scenario-timer',
  'target-score',
  'attempts',
  'synth-volume',
  'data-scenario-reset-key',
  'time-of-day',
  'mood',
  'sun-azimuth',
  'daylight-lamps',
  'sky',
  'sky-clouds',
  'ibl-neutrality',
  'solar-latitude',
  'solar-longitude',
  'solar-date',
  'solar-tz',
  'north-yaw',
  'fog',
  'navigation',
  'walk-fov',
  'drag-look',
  'hover-ring',
  'collision-max-mesh-tris',
  'interact-distance',
  'data-bookmark-name',
  'data-camera-reset-key',
  'layers-ui',
  'hidden-layers',
  'solo-layer',
  'quality',
  'ambient-occlusion',
  'ambient-occlusion-intensity',
  'ambient-occlusion-radius',
  'ambient-occlusion-quality',
  'shadow-map-size',
  'max-active-local-lights',
  'max-local-shadow-lights',
  'procedural-textures',
  'data-edit-payload',
  'data-edit-revision',
  'data-photo-capture-options',
  'data-photo-capture-revision',
];
const XR_ENGINE_ATTRS = [
  'xr-mode',
  'xr-depth',
  'xr-hands',
  'xr-simulator',
  'xr-profile',
  'sound-feedback',
];
const XR_SENSORS_ATTRS = [
  'xr-depth',
  'xr-hands',
  'xr-simulator',
  'sound-feedback',
];
const SPATIAL_ATTRS = [
  'world-understanding',
  'spatial-paint',
  'xr-spatial',
  'xr-blocks',
  'allow-remote-splats',
  'data-gemini-live-url',
  'detections',
  'spatial-measure',
  'measure-unit',
  'data-measure-clear-revision',
  'magnetic-snap',
  'snap-grid',
  'snap-angle',
  'gaze-dwell',
  'dwell-time',
  'explode',
  'explode-mode',
  'explode-scale',
  'section-plane',
  'persistent-anchors',
  'persist-url-hash',
  'locomotion',
  'snap-turn-deg',
  'shared-room',
  'shared-room-voice',
  'peer-name',
  'peer-color',
];
const SIM_ATTRS = [
  'character-controller',
  'touch-joystick',
  'steering-agents',
  'hit-zones',
  'objectives',
  'scenario-timer',
  'target-score',
  'attempts',
  'synth-audio',
];
const WALKTHROUGH_ATTRS = [
  'navigation',
  'walk-fov',
  'drag-look',
  'hover-ring',
  'collision',
  'collision-max-mesh-tris',
  'interact-distance',
  'auto-open-doors',
  'bookmarks-ui',
  'data-bookmark-name',
];
const LAYERS_ATTRS = [
  'layers-ui',
  'hidden-layers',
  'solo-layer',
];
// Opt-in v2.0 plugin bundles that self-register on `<three-live>`.
const PLUGIN_SPECS = [
  {
    id: 'xr',
    file: 'three-live-xr.min.js',
    globalName: 'ThreeLiveXR',
    attrs: new Set(XR_ENGINE_ATTRS),
  },
  {
    id: 'xr-sensors',
    file: 'three-live-xr-sensors.min.js',
    globalName: 'ThreeLiveXRSensors',
    attrs: new Set(XR_SENSORS_ATTRS),
  },
  {
    id: 'spatial',
    file: 'three-live-spatial.min.js',
    globalName: 'ThreeLiveSpatial',
    attrs: new Set(SPATIAL_ATTRS),
  },
  {
    id: 'sim',
    file: 'three-live-sim.min.js',
    globalName: 'ThreeLiveSim',
    attrs: new Set(SIM_ATTRS),
  },
  {
    id: 'walkthrough',
    file: 'three-live-walkthrough.min.js',
    globalName: 'ThreeLiveWalkthrough',
    attrs: new Set(WALKTHROUGH_ATTRS),
  },
  {
    id: 'layers',
    file: 'three-live-layers.min.js',
    globalName: 'ThreeLiveLayers',
    attrs: new Set(LAYERS_ATTRS),
  },
  {
    id: 'edits',
    file: 'three-live-edits.min.js',
    globalName: 'ThreeLiveEdits',
    attrs: new Set(['data-edit-payload', 'data-edit-revision']),
  },
  {
    id: 'meshopt',
    file: 'three-live-meshopt.min.js',
    globalName: 'ThreeLiveMeshopt',
    attrs: new Set(['src', 'scene-src']),
  },
];
// Reactive prop updates arrive as lowercased attribute names (SSR §6).
const REACTIVE_ATTRS = {
  scenesrc: 'src',
  iossrc: 'ios-src',
  scriptsrc: 'script-src',
  cameracontrols: 'camera-controls',
  cameraorbit: 'camera-orbit',
  cameratarget: 'camera-target',
  mincameraorbit: 'min-camera-orbit',
  maxcameraorbit: 'max-camera-orbit',
  fieldofview: 'field-of-view',
  minfieldofview: 'min-field-of-view',
  maxfieldofview: 'max-field-of-view',
  cameralensshift: 'camera-lens-shift',
  cameraaction: 'data-camera-action',
  camerafitfill: 'camera-fit-fill',
  selectedmeshes: 'selected-meshes',
  hiddenmeshes: 'data-hidden-meshes',
  ar: 'ar',
  armodes: 'ar-modes',
  arscale: 'ar-scale',
  arplacement: 'ar-placement',
  exposure: 'exposure',
  exposuremin: 'exposure-min',
  exposuremax: 'exposure-max',
  exposurespeed: 'exposure-speed',
  environmentintensity: 'exposure',
  environmentimage: 'environment-image',
  skyboximage: 'skybox-image',
  shadowintensity: 'shadow-intensity',
  shadowsoftness: 'shadow-softness',
  tonemapping: 'tone-mapping',
  shadowmaps: 'shadow-maps',
  renderer: 'renderer',
  bloom: 'bloom',
  bloomthreshold: 'bloom-threshold',
  bloomradius: 'bloom-radius',
  outline: 'outline',
  outlineselected: 'outline-selected',
  outlinecolor: 'outline-color',
  animationname: 'animation-name',
  variantname: 'variant-name',
  autorotate: 'auto-rotate',
  autorotatedelay: 'auto-rotate-delay',
  rotationpersecond: 'rotation-per-second',
  xrmode: 'xr-mode',
  xrdepth: 'xr-depth',
  xrhands: 'xr-hands',
  xrsimulator: 'xr-simulator',
  xrprofile: 'xr-profile',
  soundfeedback: 'sound-feedback',
  worldunderstanding: 'world-understanding',
  spatialpaint: 'spatial-paint',
  xrspatial: 'xr-spatial',
  xrblocks: 'xr-blocks',
  allowremotesplats: 'allow-remote-splats',
  spatialmeasure: 'spatial-measure',
  measureunit: 'measure-unit',
  measureclearrevision: 'data-measure-clear-revision',
  magneticsnap: 'magnetic-snap',
  snapgrid: 'snap-grid',
  snapangle: 'snap-angle',
  gazedwell: 'gaze-dwell',
  dwelltime: 'dwell-time',
  explode: 'explode',
  explodemode: 'explode-mode',
  explodescale: 'explode-scale',
  sectionplane: 'section-plane',
  sectiongizmo: 'section-gizmo',
  sectioncap: 'section-cap',
  sectioncapcolor: 'section-cap-color',
  cutaway: 'cutaway',
  persistentanchors: 'persistent-anchors',
  persisturlhash: 'persist-url-hash',
  locomotion: 'locomotion',
  snapturndeg: 'snap-turn-deg',
  comfortvignette: 'comfort-vignette',
  sharedroom: 'shared-room',
  sharedroomvoice: 'shared-room-voice',
  peername: 'peer-name',
  peercolor: 'peer-color',
  charactercontroller: 'character-controller',
  characterspeed: 'character-speed',
  characterjump: 'character-jump',
  touchjoystick: 'touch-joystick',
  steeringagents: 'steering-agents',
  hitzones: 'hit-zones',
  firerate: 'fire-rate',
  projectilespeed: 'projectile-speed',
  projectilegravity: 'projectile-gravity',
  hitamount: 'hit-amount',
  objectives: 'objectives',
  scenariotimer: 'scenario-timer',
  targetscore: 'target-score',
  attempts: 'attempts',
  simhud: 'sim-hud',
  synthaudio: 'synth-audio',
  synthvolume: 'synth-volume',
  scenarioresetkey: 'data-scenario-reset-key',
  timeofday: 'time-of-day',
  mood: 'mood',
  sunazimuth: 'sun-azimuth',
  daylightlamps: 'daylight-lamps',
  sky: 'sky',
  skyclouds: 'sky-clouds',
  iblneutrality: 'ibl-neutrality',
  solarlatitude: 'solar-latitude',
  solarlongitude: 'solar-longitude',
  solardate: 'solar-date',
  solartz: 'solar-tz',
  northyaw: 'north-yaw',
  fog: 'fog',
  navigation: 'navigation',
  walkfov: 'walk-fov',
  draglook: 'drag-look',
  hoverring: 'hover-ring',
  collision: 'collision',
  collisionmaxmeshtris: 'collision-max-mesh-tris',
  interactdistance: 'interact-distance',
  autoopendoors: 'auto-open-doors',
  bookmarksui: 'bookmarks-ui',
  bookmarkname: 'data-bookmark-name',
  cameraresetkey: 'data-camera-reset-key',
  layersui: 'layers-ui',
  hiddenlayers: 'hidden-layers',
  sololayer: 'solo-layer',
  quality: 'quality',
  ambientocclusion: 'ambient-occlusion',
  ambientocclusionintensity: 'ambient-occlusion-intensity',
  ambientocclusionradius: 'ambient-occlusion-radius',
  ambientocclusionquality: 'ambient-occlusion-quality',
  shadowmapsize: 'shadow-map-size',
  maxactivelocallights: 'max-active-local-lights',
  maxlocalshadowlights: 'max-local-shadow-lights',
  proceduraltextures: 'procedural-textures',
  editpayload: 'data-edit-payload',
  editrevision: 'data-edit-revision',
  photocaptureoptions: 'data-photo-capture-options',
  photocapturerevision: 'data-photo-capture-revision',
};
const BOOL_SET = new Set(BOOL_ATTRS);
const MAX_FIELD_CHARS = 4096;
const ATTR_CAPABILITY_GATES = {
  'code': ['scripts'],
  'script-src': ['scripts'],
  'kits': ['scripts'],
  'data-gemini-live-url': ['network', 'microphone'],
  'shared-room': ['network'],
  'shared-room-voice': ['network', 'microphone'],
  'allow-remote-splats': ['remote_content'],
  'environment-image': ['remote_content'],
  'skybox-image': ['remote_content'],
  'ar': ['camera'],
  'data-gemini-stream-frames': ['camera'],
  'xr-hands': ['sensors'],
  'persistent-anchors': ['storage'],
  'persist-url-hash': ['storage'],
  'ai-endpoint': ['ai', 'network'],
  'data-ai-endpoint': ['ai', 'network'],
  'ar-modes': ['external_handoff'],
};
const EVENT_CAPABILITY_GATES = {
  'peer-join': ['network'],
  'peer-leave': ['network'],
  'peer-sync': ['network'],
  'peer-rtc-signal': ['network'],
  'transcript': ['microphone'],
  'hold-to-ask': ['microphone'],
  'gesture': ['sensors'],
  'anchors-restored': ['storage'],
};

function clean(node) {
  if (!node.getAttribute('class')) {
    node.removeAttribute('class');
    if (!node.style.width) node.style.width = '100%';
    if (!node.style.height) node.style.height = '100%';
  }
  for (const name of BOOL_ATTRS) {
    const v = node.getAttribute(name);
    if (v === 'false' || v === '') node.removeAttribute(name);
  }
  for (const name of Object.keys(OFF_VALUES)) {
    if (node.getAttribute(name) === OFF_VALUES[name])
      node.removeAttribute(name);
  }
  for (const name of OPTIONAL_ATTRS) {
    if (node.getAttribute(name) === '') node.removeAttribute(name);
  }
  // `scene-src` is an alias of `src` on <three-live>.
  if (!node.hasAttribute('src') && node.hasAttribute('scene-src')) {
    node.setAttribute('src', node.getAttribute('scene-src'));
  }
  // `environment-intensity` is an alias of `exposure` on <three-live>.
  if (!node.hasAttribute('exposure') &&
      node.hasAttribute('environment-intensity')) {
    node.setAttribute('exposure', node.getAttribute('environment-intensity'));
  }
  if (!node.hasAttribute('exposure')) node.setAttribute('exposure', '1.0');
}

/**
 * Returns the canonical kebab-case attribute names bound to state on this
 * placeholder. A bound prop can start at its "off" value (`sectionPlane={mode
 * === 'section' ? 'x:0' : 'none'}`), which clean() strips, so this runs before
 * clean() to preload the matching plugin bundle. The binding shows as the
 * lowercased attribute the runtime keeps live (`sectionplane`), or, before the
 * runtime has applied it, as the SSR binding comment
 * `<!--ae-attr:ID:KEY:ATTR:EXPR-->` for this element.
 */
function boundTargetAttrs(placeholder) {
  const targets = new Set();
  for (const [lower, target] of Object.entries(REACTIVE_ATTRS)) {
    // `explode`, `objectives`, ... are their own reactive names, so the
    // template's default value looks the same; only the comment tells.
    if (lower !== target && placeholder.hasAttribute(lower)) {
      targets.add(target);
    }
  }
  const id = placeholder.getAttribute('id');
  if (!id || typeof document.createTreeWalker !== 'function') return targets;
  const prefix = 'ae-attr:' + id + ':';
  const walker = document.createTreeWalker(document, NodeFilter.SHOW_COMMENT);
  for (let c = walker.nextNode(); c; c = walker.nextNode()) {
    const text = (c.nodeValue || '').trim();
    if (!text.startsWith(prefix)) continue;
    const lower = text.slice(prefix.length).split(':')[1];
    if (lower && lower in REACTIVE_ATTRS) targets.add(REACTIVE_ATTRS[lower]);
  }
  return targets;
}

function attrTriggersPlugin(attr, value) {
  if (attr === 'navigation') {
    const v = String(value || '').trim().toLowerCase();
    return v === 'walkthrough' || v === 'fly';
  }
  if (attr === 'hidden-layers' || attr === 'solo-layer') {
    return String(value || '').trim().length > 0;
  }
  return value !== 'none';
}

function neededPlugins(node, boundTargets) {
  return PLUGIN_SPECS.filter((spec) => {
    for (const attr of spec.attrs) {
      if (boundTargets && boundTargets.has(attr)) return true;
      if (node.hasAttribute(attr) &&
          attrTriggersPlugin(attr, node.getAttribute(attr))) {
        return true;
      }
    }
    return false;
  });
}

function clip(v) {
  return String(v ?? '').slice(0, MAX_FIELD_CHARS);
}

function safeJson(v, fallback) {
  try {
    return clip(JSON.stringify(v));
  } catch (_) {
    return fallback;
  }
}

/** Extracts the glTF JSON object from a GLBData object or raw GLB bytes. */
function gltfJsonFromModel(model) {
  if (!model) return null;
  if (model.gltf && typeof model.gltf === 'object') return model.gltf;
  let bytes = null;
  if (model instanceof Uint8Array) bytes = model;
  else if (typeof ArrayBuffer !== 'undefined' && ArrayBuffer.isView(model))
    bytes = new Uint8Array(model.buffer, model.byteOffset, model.byteLength);
  else if (
      typeof ArrayBuffer !== 'undefined' &&
      (model instanceof ArrayBuffer ||
       Object.prototype.toString.call(model) === '[object ArrayBuffer]'))
    bytes = new Uint8Array(model);
  if (!bytes || bytes.byteLength < 20) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  // Magic 'glTF' (0x46546C67), JSON chunk type 'JSON' (0x4E4F534A).
  if (view.getUint32(0, true) !== 0x46546c67) return null;
  const jsonLen = view.getUint32(12, true);
  if (view.getUint32(16, true) !== 0x4e4f534a || 20 + jsonLen > bytes.byteLength)
    return null;
  try {
    const text = new TextDecoder('utf-8').decode(bytes.subarray(20, 20 + jsonLen));
    return JSON.parse(text);
  } catch (_) {
    return null;
  }
}

function isWalkableHint(extras) {
  if (!extras || typeof extras !== 'object') return false;
  const check = (obj) => {
    if (!obj || typeof obj !== 'object') return false;
    for (const k of ['walkable', 'navigable']) {
      const v = obj[k];
      if (v === true) return true;
      if (typeof v === 'string' && v.trim().toLowerCase() === 'walkable')
        return true;
      if (v && typeof v === 'object') {
        const m = v.mode;
        if (m === true ||
            (typeof m === 'string' && m.trim().toLowerCase() === 'walkable'))
          return true;
      }
    }
    return false;
  };
  return check(extras) || check(extras.xr);
}

/** Extracts flat Studio metadata matching native Android/iOS scene-load output. */
function extractSceneMetadata(gltf) {
  const empty = {
    hasWalkable: false,
    hasBookmarks: false,
    bookmarkNamesJson: '[]',
    hasSolar: false,
    solarMetaJson: '{}',
    layerNamesJson: '[]',
    meshCount: 0,
    triCount: 0,
    threeLiveJson: '{}',
  };
  if (!gltf || typeof gltf !== 'object') return empty;
  const scenes = Array.isArray(gltf.scenes) ? gltf.scenes : [];
  const sceneIdx = Number.isInteger(gltf.scene) ? gltf.scene : 0;
  const activeScene = scenes[sceneIdx] || scenes[0] || null;
  const nodes = Array.isArray(gltf.nodes) ? gltf.nodes : [];
  const meshes = Array.isArray(gltf.meshes) ? gltf.meshes : [];
  const accessors = Array.isArray(gltf.accessors) ? gltf.accessors : [];

  const parent = new Int32Array(nodes.length).fill(-1);
  for (let i = 0; i < nodes.length; i++) {
    const ch = nodes[i] && nodes[i].children;
    if (!Array.isArray(ch)) continue;
    for (const c of ch) {
      if (Number.isInteger(c) && c >= 0 && c < nodes.length) parent[c] = i;
    }
  }

  let hasWalkable = false;
  const bookmarkNames = [];
  const bookmarkSeen = new Set();
  const addBookmark = (name) => {
    const s = typeof name === 'string' ? name.trim() : '';
    if (s && !bookmarkSeen.has(s)) {
      bookmarkSeen.add(s);
      bookmarkNames.push(s);
    }
  };
  for (const list of [
    activeScene && activeScene.extras && activeScene.extras.bookmarks,
    gltf.asset && gltf.asset.extras && gltf.asset.extras.bookmarks,
  ]) {
    if (!Array.isArray(list)) continue;
    for (const bm of list) {
      if (bm && typeof bm === 'object') addBookmark(bm.name);
    }
  }

  const layerNames = [];
  const layerSeen = new Set();
  for (let i = 0; i < nodes.length; i++) {
    const nd = nodes[i];
    if (!nd || typeof nd !== 'object') continue;
    if (nd.extras) {
      if (!hasWalkable && isWalkableHint(nd.extras)) hasWalkable = true;
      if (nd.extras.bookmark) {
        const b = nd.extras.bookmark;
        addBookmark((b && typeof b === 'object' ? b.name : null) || nd.name);
      }
    }
    if (!Number.isInteger(nd.mesh) || nd.mesh < 0) continue;
    const rawName = typeof nd.name === 'string' ? nd.name.trim() : '';
    if (rawName.startsWith('__')) continue;
    let cur = i;
    let explicit = null;
    let topNamed = null;
    for (let guard = 0; cur >= 0 && cur < nodes.length && guard < 64; guard++) {
      const cn = nodes[cur];
      const ex = cn && cn.extras;
      const lay = (ex && typeof ex.layer === 'string' && ex.layer.trim()) ||
          (ex && ex.xr && typeof ex.xr.layer === 'string' &&
           ex.xr.layer.trim()) ||
          null;
      if (lay) {
        explicit = lay;
        break;
      }
      const n = cn && typeof cn.name === 'string' ? cn.name.trim() : '';
      if (n && !n.startsWith('__')) topNamed = n;
      cur = parent[cur];
    }
    const resolved = explicit || topNamed || rawName || null;
    if (resolved && !layerSeen.has(resolved)) {
      layerSeen.add(resolved);
      layerNames.push(resolved);
    }
  }

  const solarRaw =
      (activeScene && activeScene.extras && activeScene.extras.xr &&
       activeScene.extras.xr.solar) ||
      (gltf.asset && gltf.asset.extras && gltf.asset.extras.xr &&
       gltf.asset.extras.xr.solar) ||
      null;
  const hasSolar = Boolean(
      solarRaw && typeof solarRaw === 'object' &&
      typeof solarRaw.latitude === 'number' &&
      Number.isFinite(solarRaw.latitude));

  let triCount = 0;
  for (const m of meshes) {
    const prims = m && Array.isArray(m.primitives) ? m.primitives : [];
    for (const p of prims) {
      if (!p || typeof p !== 'object') continue;
      if (Number.isInteger(p.indices) && accessors[p.indices]) {
        triCount += Math.floor((accessors[p.indices].count || 0) / 3);
      } else if (
          p.attributes && Number.isInteger(p.attributes.POSITION) &&
          accessors[p.attributes.POSITION]) {
        triCount += Math.floor((accessors[p.attributes.POSITION].count || 0) / 3);
      }
    }
  }

  const threeLiveRaw =
      (activeScene && activeScene.extras && activeScene.extras.threeLive) ||
      (gltf.asset && gltf.asset.extras && gltf.asset.extras.threeLive) ||
      null;
  const threeLiveOut = {};
  if (threeLiveRaw && typeof threeLiveRaw === 'object' &&
      !Array.isArray(threeLiveRaw)) {
    const hasOwn = Object.prototype.hasOwnProperty;
    for (const key of ['title', 'subtitle']) {
      if (hasOwn.call(threeLiveRaw, key) &&
          typeof threeLiveRaw[key] === 'string') {
        threeLiveOut[key] = threeLiveRaw[key];
      }
    }
    for (const key of ['cameraOptions', 'viewer']) {
      const v = hasOwn.call(threeLiveRaw, key) ? threeLiveRaw[key] : null;
      if (v && typeof v === 'object' && !Array.isArray(v)) {
        threeLiveOut[key] = v;
      }
    }
  }

  return {
    hasWalkable,
    hasBookmarks: bookmarkNames.length > 0,
    bookmarkNamesJson: safeJson(bookmarkNames, '[]'),
    hasSolar,
    solarMetaJson: hasSolar ? safeJson(solarRaw, '{}') : '{}',
    layerNamesJson: safeJson(layerNames, '[]'),
    meshCount: meshes.length,
    triCount,
    threeLiveJson: Object.keys(threeLiveOut).length > 0 ?
        safeJson(threeLiveOut, '{}') :
        '{}',
  };
}

function finite(v) {
  return typeof v === 'number' && Number.isFinite(v) ? v : 0;
}

/** Runs the node's Aether action for `trigger` with `$event` fields. */
function dispatch(node, trigger, event) {
  const reqCaps = EVENT_CAPABILITY_GATES[trigger];
  if (reqCaps &&
      !hasAllCaps(node.getAttribute('capabilities') || 'all', reqCaps)) {
    return;
  }
  const hash = node.getAttribute('ae-on-' + trigger);
  const aether = window.Aether;
  if (hash && aether && typeof aether.executeAction === 'function') {
    aether.executeAction(hash, node, Object.assign({type: trigger}, event));
  }
}

/** Formats a node's live `getCameraTarget()` vector as `"x y z"` meters, or `""`. */
function readNodeCameraTarget(node) {
  try {
    const t = node && typeof node.getCameraTarget === 'function' ?
        node.getCameraTarget() :
        null;
    if (t && Number.isFinite(t.x) && Number.isFinite(t.y) &&
        Number.isFinite(t.z)) {
      return t.x.toFixed(4) + 'm ' + t.y.toFixed(4) + 'm ' +
          t.z.toFixed(4) + 'm';
    }
  } catch {
    // Ignore when viewer has not initialized its camera yet.
  }
  return '';
}

/** Maps element DOM events to the manifest's `$event` payloads. */
function wireEvents(node) {
  const on = (type, fn) =>
      node.addEventListener(type, (e) => fn(e.detail || {}));
  on('load', (d) => {
    const model = d.model ||
        (typeof node.getLoadedModel === 'function' ? node.getLoadedModel() :
                                                     null);
    const meta = extractSceneMetadata(gltfJsonFromModel(model));
    meta.cameraTarget = readNodeCameraTarget(node);
    dispatch(node, 'scene-loaded', meta);
    const pendingBm = (node.getAttribute('data-bookmark-name') || '').trim();
    if (pendingBm) jumpToBookmark(node, pendingBm);
    hiddenMeshesByNode.delete(node);
    const pendingHidden = node.getAttribute('data-hidden-meshes') || '';
    if (pendingHidden && pendingHidden !== '[]') {
      applyHiddenMeshes(node, pendingHidden);
    }
  });
  on('three-error', (d) => {
    const msg = d.message || (d.error && d.error.message) || 'Scene error';
    dispatch(node, 'error', {
      message: clip(msg),
      stage: clip(d.stage || 'script'),
    });
  });
  on('error', (d) => {
    if (!d || d.type !== 'loadfailure') return;
    const msg =
        (d.sourceError && d.sourceError.message) || d.message ||
        'Failed to load scene';
    dispatch(node, 'error', {
      message: clip(msg),
      stage: 'load',
    });
  });
  on('meshclick', (d) => {
    const hp = Array.isArray(d.hitPoint) ? d.hitPoint : [];
    const hn = Array.isArray(d.normal) ? d.normal : [];
    dispatch(node, 'mesh-click', {
      mesh: clip(d.meshName),
      nodeIndex: Number.isInteger(d.nodeIndex) ? d.nodeIndex : -1,
      hitX: finite(hp[0]),
      hitY: finite(hp[1]),
      hitZ: finite(hp[2]),
      hitNX: finite(hn[0]),
      hitNY: finite(hn[1]),
      hitNZ: finite(hn[2]),
    });
  });
  on('navigation-change', (d) => dispatch(node, 'navigation-change', {
                            mode: clip(d.mode || 'orbit'),
                            flying: d.flying === true,
                          }));
  on('bookmark-change', (d) => {
    const bm = d.bookmark && typeof d.bookmark === 'object' ? d.bookmark : null;
    const name = bm && bm.name ? bm.name : d.name;
    const rawShift = bm && typeof bm.lensShift === 'number' && Number.isFinite(bm.lensShift)
        ? bm.lensShift : 0;
    const lensShift = Math.max(-0.35, Math.min(0.35, rawShift));
    dispatch(node, 'bookmark-change', {
      index: Number.isInteger(d.index) ? d.index : -1,
      name: clip(name),
      lensShift,
    });
  });
  on('layers-change', (d) => {
    if (!hiddenMeshesReapplying.has(node)) {
      const raw = node.getAttribute('data-hidden-meshes') || '';
      if (raw && raw !== '[]') applyHiddenMeshes(node, raw);
    }
    dispatch(node, 'layers-change', {
      layersJson: safeJson(Array.isArray(d.layers) ? d.layers : [], '[]'),
      solo: clip(d.solo || ''),
    });
  });
  let cameraTimer = 0;
  on('camera-change', (d) => {
    clearTimeout(cameraTimer);
    // Orbit drags fire every frame; report once the camera settles.
    cameraTimer = setTimeout(() => {
      // `ThreeJsView` reports `theta` and `phi` (polar angle from +Y, PI/2 is
      // level) in radians and `distance` in meters. Convert to whole degrees
      // (theta 0..359) to match Android/iOS `onCameraChange` and `camera-orbit`.
      const radToDeg = 180 / Math.PI;
      const theta =
          Math.round((((finite(d.theta) * radToDeg) % 360) + 360) % 360) % 360;
      const phi = Math.round(finite(d.phi) * radToDeg);
      const distance = Math.round(finite(d.distance) * 100) / 100;
      dispatch(node, 'camera-change', {
        orbit: theta + 'deg ' + phi + 'deg ' + distance + 'm',
        theta,
        phi,
        distance,
        zoom: finite(d.zoom),
        target: readNodeCameraTarget(node),
      });
    }, 150);
  });
  on('variant-applied', (d) => dispatch(node, 'variant-applied', {
                          variantName: clip(d.variantName),
                        }));
  // Graphs may send every tick; deliver at most one action per frame per id.
  const pendingEvents = new Map();
  let eventFrame = 0;
  on('interactivityEvent', (d) => {
    let payload = '{}';
    try {
      payload = clip(JSON.stringify(d.values ?? {}));
    } catch (_) {
      // Non-serializable payloads are reported as empty.
    }
    pendingEvents.set(clip(d.id), payload);
    if (eventFrame) return;
    eventFrame = requestAnimationFrame(() => {
      eventFrame = 0;
      const batch = Array.from(pendingEvents);
      pendingEvents.clear();
      for (const [event, p] of batch) {
        dispatch(node, 'interactivity-event', {event, payload: p});
      }
    });
  });
  on('xr-gesture', (d) => dispatch(node, 'gesture', {
                     hand: clip(d.hand),
                     gesture: clip(d.gesture),
                     confidence: finite(d.confidence),
                   }));
  on('xr-object-detected', (d) => dispatch(node, 'object-detected', {
                             label: clip(d.label),
                             x: finite(d.x),
                             y: finite(d.y),
                             z: finite(d.z),
                           }));
  // Partial transcripts are coalesced per frame; finals are sent immediately.
  let partial = null;
  let partialFrame = 0;
  on('xr-transcription', (d) => {
    const event = {
      speaker: d.speaker === 'model' ? 'model' : 'user',
      text: clip(d.text),
      isFinal: d.isFinal === true,
    };
    if (event.isFinal) {
      partial = null;
      dispatch(node, 'transcript', event);
      return;
    }
    partial = event;
    if (partialFrame) return;
    partialFrame = requestAnimationFrame(() => {
      partialFrame = 0;
      if (partial) dispatch(node, 'transcript', partial);
      partial = null;
    });
  });
  on('xr-hold-to-ask', (d) => dispatch(node, 'hold-to-ask', {
                         mesh: clip(d.mesh),
                         transcript: clip(d.transcript),
                         prompt: clip(d.prompt),
                       }));
  on('xr-handles-change', (d) => dispatch(node, 'handles-change', {
                            mesh: clip(d.mesh),
                            scale: finite(d.scale),
                            yawDeg: finite(d.yawDeg),
                          }));
  on('xr-paint-stroke', (d) => dispatch(node, 'paint-stroke', {
                          index: Math.trunc(finite(d.index)),
                          points: Math.trunc(finite(d.points)),
                          lengthMeters: finite(d.lengthMeters),
                        }));
  const nodeLabel = (v) =>
      clip(typeof v === 'string' ? v : (v && v.name ? v.name : ''));
  on('measurestart', (d) => {
    const p = Array.isArray(d.point) ? d.point : [];
    dispatch(node, 'measure-start', {
      x: finite(p[0]),
      y: finite(p[1]),
      z: finite(p[2]),
    });
  });
  on('measurecomplete', (d) => {
    const s = Array.isArray(d.start) ? d.start : [];
    const e = Array.isArray(d.end) ? d.end : [];
    dispatch(node, 'measure-complete', {
      distanceMeters: finite(d.distanceMeters),
      formatted: clip(d.formatted),
      startX: finite(s[0]),
      startY: finite(s[1]),
      startZ: finite(s[2]),
      endX: finite(e[0]),
      endY: finite(e[1]),
      endZ: finite(e[2]),
    });
  });
  on('xrsnap', (d) => {
    const p = Array.isArray(d.position) ? d.position : [];
    dispatch(node, 'snap', {
      node: nodeLabel(d.node),
      socket: nodeLabel(d.socket),
      mode: clip(d.mode),
      x: finite(p[0]),
      y: finite(p[1]),
      z: finite(p[2]),
    });
  });
  on('xrunsnap', (d) => dispatch(node, 'unsnap', {
                   node: nodeLabel(d.node),
                   socket: nodeLabel(d.socket),
                 }));
  on('gazedwell', (d) => {
    const p = Array.isArray(d.point) ? d.point : [];
    dispatch(node, 'gaze-dwell', {
      node: nodeLabel(d.node),
      action: clip(d.action),
      x: finite(p[0]),
      y: finite(p[1]),
      z: finite(p[2]),
    });
  });
  on('explodechange', (d) => dispatch(node, 'explode-change', {
                        factor: finite(d.factor),
                        source: clip(d.source),
                      }));
  on('anchorsrestored', (d) => dispatch(node, 'anchors-restored', {
                          count: Math.trunc(finite(d.count)),
                          source: clip(d.source),
                        }));
  on('xrteleport', (d) => {
    const t = Array.isArray(d.to) ? d.to : [];
    dispatch(node, 'teleport', {
      x: finite(t[0]),
      y: finite(t[1]),
      z: finite(t[2]),
      yawDeg: finite(d.yawDeg),
    });
  });
  on('peerjoin', (d) => dispatch(node, 'peer-join', {
                   peerId: clip(d.peerId),
                   name: clip(d.name),
                   color: clip(d.color),
                 }));
  on('peerleave', (d) => dispatch(node, 'peer-leave', {
                    peerId: clip(d.peerId),
                    name: clip(d.name),
                    color: clip(d.color),
                  }));
  on('peersync', (d) => dispatch(node, 'peer-sync', {
                   peerId: clip(d.peerId),
                   nodeId: clip(d.nodeId),
                 }));
  on('peerrtcsignal',
     (d) => dispatch(node, 'peer-rtc-signal', {
       peerId: clip(d.peerId),
       targetPeerId: clip(d.targetPeerId),
       signalType: clip(d.signalType),
       sdp: clip(d.sdp),
       candidate: clip(d.candidate),
       sdpMid: clip(d.sdpMid),
       sdpMLineIndex: Number.isInteger(d.sdpMLineIndex) ? d.sdpMLineIndex : -1,
     }));
  // xr-live-sim events.
  on('characterjump', (d) => {
    const p = Array.isArray(d.position) ? d.position : [];
    dispatch(node, 'character-jump', {
      node: clip(d.nodeId),
      x: finite(p[0]),
      y: finite(p[1]),
      z: finite(p[2]),
    });
  });
  on('characterland', (d) => dispatch(node, 'character-land', {
                        node: clip(d.nodeId),
                        fallSpeed: finite(d.fallSpeed),
                      }));
  on('agentstatechange', (d) => dispatch(node, 'agent-state-change', {
                           node: clip(d.nodeId),
                           state: clip(d.state),
                           target: clip(d.targetId),
                         }));
  on('agentreach', (d) => dispatch(node, 'agent-reach', {
                     agent: clip(d.agentId),
                     target: clip(d.targetId),
                   }));
  on('xrhit', (d) => dispatch(node, 'hit', {
                target: clip(d.targetId),
                source: clip(d.sourceId),
                amount: finite(d.amount),
                remaining: finite(d.remaining),
              }));
  on('xrdepleted', (d) => dispatch(node, 'depleted', {
                     target: clip(d.targetId),
                     group: clip(d.group),
                     scoreValue: finite(d.scoreValue),
                   }));
  const zone = (trigger) => (d) => dispatch(node, trigger, {
    zone: clip(d.zoneId),
    node: clip(d.nodeId),
    group: clip(d.group),
  });
  on('xrzoneenter', zone('zone-enter'));
  on('xrzoneexit', zone('zone-exit'));
  on('xrspawn', (d) => dispatch(node, 'spawn', {
                  spawner: clip(d.spawnerId),
                  instance: clip(d.instanceId),
                  index: Math.trunc(finite(d.index)),
                }));
  on('xrobjective',
     (d) => dispatch(node, 'objective', {
       node: clip(d.nodeId),
       tag: clip(d.tag),
       type: clip(d.type),
       amount: finite(d.amount),
       totalScore: finite(d.totalScore),
       remainingRequired: Math.trunc(finite(d.remainingRequired)),
       outOfOrder: d.outOfOrder === true,
     }));
  // Unlimited attempts and no timer are reported as -1.
  on('xrscorechange',
     (d) => dispatch(node, 'score-change', {
       score: finite(d.score),
       delta: finite(d.delta),
       attemptsLeft: Number.isInteger(d.attemptsLeft) ? d.attemptsLeft : -1,
       timeRemaining:
           typeof d.timeRemaining === 'number' ? finite(d.timeRemaining) : -1,
     }));
  on('xrscenarioend', (d) => dispatch(node, 'scenario-end', {
                        outcome: clip(d.outcome),
                        finalScore: finite(d.finalScore),
                        elapsedSec: finite(d.elapsedSec),
                      }));
}

const scenarioResetWired = new WeakSet();
const detectionsWired = new WeakSet();
const geminiWired = new WeakSet();

/** Restarts the simulation whenever `scenarioResetKey` changes. */
function wireScenarioReset(node, mod) {
  const reset = mod && mod.resetSimScenario;
  if (typeof reset !== 'function' || scenarioResetWired.has(node)) return;
  scenarioResetWired.add(node);
  let last = node.getAttribute('data-scenario-reset-key');
  new MutationObserver(() => {
    const v = node.getAttribute('data-scenario-reset-key');
    if (v === last) return;
    last = v;
    reset(node);
  }).observe(node, {
    attributes: true,
    attributeFilter: ['data-scenario-reset-key']
  });
}

const HANDLERS_INSTALLED_KEY = Symbol.for('aether.threeLive.attrHandlers');

function isThreeLiveElement(el) {
  return Boolean(
      el && (el.localName === 'three-live' || el.localName === 'ae-three-live'));
}

/**
 * Clears the canonical kebab-case attribute for a lowercased reactive prop.
 * `hidden-layers` and `solo-layer` write `""` when present because
 * `three-live-layers` ignores a removed (`null`) `hidden-layers` attribute
 * instead of restoring hidden layers.
 */
function clearReactiveTarget(node, lower, skipSceneClear) {
  const target = REACTIVE_ATTRS[lower];
  if (!target || target === lower) return;
  if (target === 'hidden-layers' || target === 'solo-layer' ||
      target === 'data-hidden-meshes') {
    if (node.hasAttribute(target) && node.getAttribute(target) !== '') {
      node.setAttribute(target, '');
    }
    return;
  }
  const hadScene =
      (lower === 'scenesrc' &&
       (node.hasAttribute('src') || node.hasAttribute('scene-src'))) ||
      (lower === 'scriptsrc' && node.hasAttribute('script-src'));
  if (hadScene && !skipSceneClear && node.viewer &&
      typeof node.viewer.clearScene === 'function') {
    node.viewer.clearScene();
  }
  if (node.hasAttribute(target)) node.removeAttribute(target);
  if (lower === 'scenesrc' && node.hasAttribute('scene-src')) {
    node.removeAttribute('scene-src');
  }
}

/**
 * Registers `Aether.attributeHandlers` entries for lowercased reactive props
 * whose canonical attribute differs (e.g. `selectedmeshes` ->
 * `selected-meshes`). On `null`/`undefined`, `applyAttrSpec` calls
 * `removeAttribute(lower)`, which emits no `MutationObserver` record when SSR
 * only rendered the kebab-case attribute; handling it here clears the target
 * attribute directly while preserving unbound SSR defaults and non-ThreeLive
 * elements.
 */
function installAttributeHandlers() {
  if (typeof window === 'undefined') return;
  const aether = (window.Aether = window.Aether || {});
  const handlers = (aether.attributeHandlers = aether.attributeHandlers || {});
  if (handlers[HANDLERS_INSTALLED_KEY]) return;
  handlers[HANDLERS_INSTALLED_KEY] = true;
  for (const [lower, target] of Object.entries(REACTIVE_ATTRS)) {
    if (lower === target) continue;
    const prev = handlers[lower];
    handlers[lower] = (el, value, evalExpr, spec) => {
      if (!isThreeLiveElement(el)) {
        if (typeof prev === 'function') {
          prev(el, value, evalExpr, spec);
          return;
        }
        if (el) {
          if (value == null) {
            el.removeAttribute(lower);
          } else {
            const strVal = typeof value === 'object' ? JSON.stringify(value) :
                                                       String(value);
            if (el.getAttribute(lower) !== strVal) {
              el.setAttribute(lower, strVal);
            }
          }
        }
        return;
      }
      if (value == null) {
        if (el.hasAttribute(lower)) el.removeAttribute(lower);
        clearReactiveTarget(el, lower, false);
      } else {
        const strVal =
            typeof value === 'object' ? JSON.stringify(value) : String(value);
        if (el.getAttribute(lower) !== strVal) {
          el.setAttribute(lower, strVal);
        }
      }
    };
  }
}

/** Forwards SSR reactive updates (lowercased names) to element attributes. */
function forwardReactiveProps(node) {
  const sync = (lower, allowClear, skipSceneClear) => {
    const v = node.getAttribute(lower);
    if (v === null) {
      if (allowClear) clearReactiveTarget(node, lower, skipSceneClear);
      return;
    }
    const target = REACTIVE_ATTRS[lower];
    // `explode`, `objectives`, ... are their own reactive names: writing the
    // same attribute queues another mutation, so write only real changes, and
    // treat an empty boolean as already normalized ("on").
    const sameName = target === lower;
    let next;  // null removes the attribute
    if (target === 'spatial-measure' &&
        (v === 'none' || v === 'false' || v === 'off')) {
      next = 'none';
    } else if (target === 'hidden-layers' || target === 'solo-layer' ||
        target === 'data-hidden-meshes') {
      // Empty string explicitly restores all layers / clears solo / hidden meshes.
      next = v;
    } else if (BOOL_SET.has(target)) {
      next = v === 'false' || (v === '' && !sameName) ? null : '';
    } else if (v === '' || (target in OFF_VALUES && v === OFF_VALUES[target])) {
      next = null;
    } else {
      next = v;
    }
    if (next === null) {
      if (node.hasAttribute(target)) node.removeAttribute(target);
      return;
    }
    const capsSpec = node.getAttribute('capabilities') || 'none';
    const reqCaps = ATTR_CAPABILITY_GATES[target];
    if ((reqCaps && !hasAllCaps(capsSpec, reqCaps)) ||
        (target === 'xr-mode' && next === 'ar' &&
         !hasCap(capsSpec, 'camera'))) {
      if (node.hasAttribute(target)) node.removeAttribute(target);
      return;
    }
    if (target === 'src' && !window.ThreeLiveMeshopt) {
      if (node.getAttribute('src') !== next) {
        loadPluginById('meshopt').finally(() => {
          if (node.getAttribute(lower) === v &&
              node.getAttribute('src') !== next) {
            node.setAttribute('src', next);
          }
        });
      }
      return;
    }
    if (node.getAttribute(target) !== next) node.setAttribute(target, next);
    if (attrTriggersPlugin(target, next)) {
      ensurePluginsForAttr(node, target);
    }
  };
  const keys = Object.keys(REACTIVE_ATTRS);
  keys.forEach((k) => sync(k, false, false));
  let lastCode = node.getAttribute('code');
  new MutationObserver((records) => {
    // If a scene source (`code`, `scenesrc`, `scriptsrc`) changed in this batch,
    // blank the viewer immediately before syncing camera attributes so the
    // previous scene never jumps or resizes before the new scene loads.
    const sceneChanged = records.some(
        (r) => r.attributeName === 'code' ||
            (r.attributeName === 'scenesrc' &&
             (node.hasAttribute('scenesrc') || node.hasAttribute('src') ||
              node.hasAttribute('scene-src'))) ||
            (r.attributeName === 'scriptsrc' &&
             (node.hasAttribute('scriptsrc') ||
              node.hasAttribute('script-src'))));
    if (sceneChanged && node.viewer &&
        typeof node.viewer.clearScene === 'function') {
      node.viewer.clearScene();
    }
    for (const r of records) {
      if (r.attributeName === 'code') {
        const nextCode = node.getAttribute('code');
        if (nextCode === lastCode) continue;
        lastCode = nextCode;
        const capsSpec = node.getAttribute('capabilities') || 'none';
        if (!hasCap(capsSpec, 'scripts')) {
          node.removeAttribute('allow-client-scripts');
          if (nextCode) {
            dispatch(node, 'error', {
              message: 'Capability scripts required for code',
              stage: 'script',
            });
          }
          continue;
        }
        if (nextCode && typeof node.executeScript === 'function') {
          node.setAttribute('allow-client-scripts', '');
          Promise.resolve(node.executeScript(nextCode)).catch(() => {});
        }
      } else if (r.attributeName in REACTIVE_ATTRS) {
        sync(r.attributeName, true, sceneChanged);
      }
    }
  }).observe(node, {attributes: true, attributeFilter: keys.concat(['code'])});
}

/**
 * Locates the `detections` prop (JSON `[{label, box}]`) in 3D and fires
 * `onObjectDetected` per object, on model load and whenever the prop changes.
 */
function wireDetections(node, blocks) {
  if (!blocks || typeof blocks.detectObjects !== 'function' ||
      typeof blocks.parseDetections !== 'function' ||
      detectionsWired.has(node)) {
    return;
  }
  detectionsWired.add(node);
  const apply = () => {
    const boxes = blocks.parseDetections(node.getAttribute('detections') || '');
    if (boxes.length) blocks.detectObjects(node, boxes);
  };
  node.addEventListener('load', apply);
  let last = node.getAttribute('detections');
  new MutationObserver(() => {
    const v = node.getAttribute('detections');
    if (v === last) return;
    last = v;
    apply();
  }).observe(node, {attributes: true, attributeFilter: ['detections']});
}

/**
 * Connects Gemini Live on the first user interaction with the view, so no
 * frames are captured or streamed before the user engages.
 */
function armGeminiLive(node, blocks) {
  const url = node.getAttribute('data-gemini-live-url');
  if (!url || !blocks || typeof blocks.connectGeminiLive !== 'function' ||
      geminiWired.has(node)) {
    return;
  }
  geminiWired.add(node);
  let setup;
  const rawSetup = node.getAttribute('data-gemini-live-setup');
  if (rawSetup) {
    try {
      setup = JSON.parse(rawSetup);
    } catch (_) {
      console.warn(
          '[ThreeLive] geminiLiveSetup is not valid JSON; ignoring it.');
    }
  }
  const connect = () => {
    node.removeEventListener('pointerdown', connect);
    try {
      // Only wss:// (or loopback ws://) endpoints are accepted. Use an
      // ephemeral-token URL minted by your server (with `geminiLiveSetup`)
      // or your own proxy; never embed API keys.
      // Like the element default, frames stream unless
      // geminiStreamFrames="false".
      const streamFrames =
          node.getAttribute('data-gemini-stream-frames') !== 'false';
      const interval =
          Number(node.getAttribute('data-gemini-frame-interval-ms'));
      const opts = {url, streamFrames};
      if (setup) opts.setup = setup;
      if (Number.isFinite(interval) && interval > 0)
        opts.frameIntervalMs = interval;
      // objectDetection="gemini": the model's report_objects boxes fire
      // onObjectDetected.
      if (node.getAttribute('data-object-detection') === 'gemini')
        opts.detectObjects = true;
      blocks.connectGeminiLive(node, opts);
    } catch (err) {
      console.warn('[ThreeLive] Gemini Live connection rejected:', err);
    }
  };
  node.addEventListener('pointerdown', connect);
}

/** Replaces the placeholder with `tag`, keeping attributes and children. */
function materialize(placeholder, tag, beforeDeferred) {
  const el = document.createElement(tag);
  const deferred = [];
  for (const {name, value} of Array.from(placeholder.attributes)) {
    if (name === 'data-ae-booted') continue;
    if (name === 'src' || name === 'script-src') {
      deferred.push([name, value]);
    } else {
      el.setAttribute(name, value);
    }
  }
  while (placeholder.firstChild) el.appendChild(placeholder.firstChild);
  placeholder.replaceWith(el);
  if (typeof beforeDeferred === 'function') beforeDeferred(el);
  for (const [name, value] of deferred) {
    el.setAttribute(name, value);
  }
  return el;
}

const bundlePromises = new Map();

function ensureTrustedScriptUrl(u) {
  let p = window.__aeTrustedTypesPolicy;
  if (
    p === undefined &&
    typeof window.trustedTypes !== 'undefined' &&
    window.trustedTypes &&
    typeof window.trustedTypes.createPolicy === 'function'
  ) {
    try {
      p = window.trustedTypes.createPolicy('aether', {
        createHTML: (s) => s,
        createScriptURL: (urlStr) => {
          const base = document.baseURI || location.href || 'http://aether.invalid/';
          const baseUrl = new URL(base);
          const parsed = new URL(urlStr, base);
          if (baseUrl.protocol === 'file:' && parsed.protocol === 'file:') {
            return urlStr;
          }
          const origin =
            location.origin && location.origin !== 'null'
              ? location.origin
              : baseUrl.origin;
          if (
            (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') ||
            parsed.origin !== origin
          ) {
            throw new TypeError('[Aether] Refusing cross-origin script URL: ' + urlStr);
          }
          return urlStr;
        },
      });
    } catch (_) {
      p = null;
    }
    try {
      Object.defineProperty(window, '__aeTrustedTypesPolicy', {
        value: p,
        configurable: true,
        writable: false,
        enumerable: false,
      });
    } catch (_) {
      window.__aeTrustedTypesPolicy = p;
    }
  }
  return p && typeof p.createScriptURL === 'function'
    ? p.createScriptURL(u)
    : u;
}

function loadScriptGlobal(url, globalName, isReady) {
  const getGlobal = () => window[globalName];
  const existing = getGlobal();
  if (existing && (!isReady || isReady(existing))) {
    return Promise.resolve(existing);
  }
  if (bundlePromises.has(url)) return bundlePromises.get(url);
  const p = new Promise((resolve, reject) => {
    const s = document.createElement('script');
    s.async = true;
    s.src = ensureTrustedScriptUrl(url);
    s.onload = () => {
      const mod = getGlobal();
      if (mod) resolve(mod);
      else reject(new Error('Bundle did not register global: ' + url));
    };
    s.onerror = () => reject(new Error('Failed to load bundle script: ' + url));
    document.head.appendChild(s);
  }).catch((err) => {
    bundlePromises.delete(url);
    return import(url).catch(() => {
      throw err;
    });
  });
  bundlePromises.set(url, p);
  return p;
}

function loadPluginSpec(spec) {
  return loadScriptGlobal(BASE + spec.file, spec.globalName).catch((err) => {
    console.warn('[ThreeLive] optional plugin unavailable: ' + spec.file, err);
    return null;
  });
}

function loadPluginById(id) {
  const spec = PLUGIN_SPECS.find((s) => s.id === id);
  return spec ? loadPluginSpec(spec) : Promise.resolve(null);
}

function jumpToBookmark(node, name) {
  const trimmed = String(name || '').trim();
  if (!trimmed) return;
  loadPluginById('walkthrough').then(() => {
    if (typeof node.goToBookmark === 'function') node.goToBookmark(trimmed);
  });
}

function decodeBase64Bytes(b64) {
  const bin = atob(String(b64 || ''));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function compileEditCode(node, bundleMod, code, capsSpec) {
  // `allowClientScripts` below lets the engine run author code; it is granted
  // only with the element's `scripts` capability.
  if (!hasCap(capsSpec, 'scripts')) {
    return Promise.reject(new Error('Capability scripts required for code edit'));
  }
  const runner = bundleMod && bundleMod.authorScriptRunner;
  if (!runner || typeof runner.execute !== 'function') {
    return Promise.reject(
        new Error('ThreeLive sandbox script runner is unavailable'));
  }
  const sandbox = node.getAttribute('sandbox') || 'worker';
  const kitsRaw = (node.getAttribute('kits') || '').trim();
  const kits = kitsRaw ? kitsRaw.split(/[\s,]+/).filter(Boolean) : undefined;
  const proceduralTextures =
      node.getAttribute('procedural-textures') === 'defer' ? 'defer' : 'embed';
  return new Promise((resolve, reject) => {
    let settled = false;
    runner
        .execute(
            String(code), sandbox, {
              onModelReady: (glb) => {
                if (!settled) {
                  settled = true;
                  resolve(glb);
                }
              },
              onError: (err) => {
                if (!settled) {
                  settled = true;
                  reject(err instanceof Error ? err : new Error(String(err)));
                }
              },
              onDone: () => {
                if (!settled) {
                  settled = true;
                  reject(new Error('Edit script produced no model'));
                }
              },
            },
            {kits, proceduralTextures, allowClientScripts: true})
        .catch((err) => {
          if (!settled) {
            settled = true;
            reject(err);
          }
        });
  });
}

function emitEditResult(node, fallbackOp, receipt, err) {
  if (err) {
    dispatch(node, 'edit-result', {
      revision: -1,
      op: clip(fallbackOp || ''),
      status: 'error',
      applied: false,
      undoDepth: 0,
      reclaimedBytes: 0,
      error: clip(err instanceof Error ? err.message : String(err)),
      warningsJson: '[]',
    });
    return;
  }
  const r = receipt || {};
  dispatch(node, 'edit-result', {
    revision: Number.isInteger(r.revision) ? r.revision : 0,
    op: clip(r.op || fallbackOp || ''),
    status: clip(r.status || ''),
    applied: r.applied === true,
    undoDepth: Number.isInteger(r.undoDepth) ? r.undoDepth : 0,
    reclaimedBytes:
        typeof r.reclaimedBytes === 'number' && Number.isFinite(r.reclaimedBytes) ?
        Math.trunc(r.reclaimedBytes) :
        0,
    error: clip(
        Array.isArray(r.errors) && r.errors.length ? r.errors.join('; ') : ''),
    warningsJson: safeJson(Array.isArray(r.warnings) ? r.warnings : [], '[]'),
  });
}

async function runSceneEdit(node, bundleMod, rawPayload) {
  let req;
  try {
    req = JSON.parse(String(rawPayload || ''));
  } catch (err) {
    emitEditResult(node, '', null, new Error('Invalid editPayload JSON'));
    return;
  }
  if (!req || typeof req !== 'object') {
    emitEditResult(node, '', null, new Error('editPayload must be an object'));
    return;
  }
  const op = String(req.op || 'replace').trim().toLowerCase();
  const capsSpec = node.getAttribute('capabilities') || 'none';
  try {
    await loadPluginById('edits');
    if (op === 'accept') {
      if (typeof node.acceptNodeEdit !== 'function')
        throw new Error('edits plugin unavailable');
      emitEditResult(node, op, node.acceptNodeEdit(), null);
      return;
    }
    if (op === 'reject') {
      if (typeof node.rejectNodeEdit !== 'function')
        throw new Error('edits plugin unavailable');
      emitEditResult(node, op, await node.rejectNodeEdit(), null);
      return;
    }
    if (op === 'undo') {
      if (typeof node.undoNodeEdit !== 'function')
        throw new Error('edits plugin unavailable');
      emitEditResult(node, op, await node.undoNodeEdit(), null);
      return;
    }
    if (op === 'compact') {
      if (typeof node.compactScene !== 'function')
        throw new Error('edits plugin unavailable');
      emitEditResult(node, op, await node.compactScene(), null);
      return;
    }
    if (op !== 'replace' && op !== 'append' && op !== 'remove') {
      throw new Error('Unsupported edit op: ' + op);
    }
    if (typeof node.previewNodeEdit !== 'function') {
      throw new Error('edits plugin unavailable');
    }
    let replacement;
    if (op !== 'remove') {
      if (typeof req.glbBase64 === 'string' && req.glbBase64.length) {
        await loadPluginById('meshopt');
        replacement = decodeBase64Bytes(req.glbBase64);
      } else if (typeof req.glbUrl === 'string' && req.glbUrl.trim()) {
        if (!hasCap(capsSpec, 'remote_content') ||
            !hasCap(capsSpec, 'network')) {
          throw new Error(
              'Capability remote_content and network required for glbUrl edit');
        }
        await loadPluginById('meshopt');
        replacement = req.glbUrl.trim();
      } else if (typeof req.code === 'string' && req.code.trim()) {
        if (!hasCap(capsSpec, 'scripts')) {
          throw new Error('Capability scripts required for code edit');
        }
        replacement = await compileEditCode(node, bundleMod, req.code, capsSpec);
      } else {
        throw new Error(op + ' edit requires glbBase64, glbUrl, or code');
      }
    }
    const opts = {op};
    if (req.target !== undefined) opts.target = req.target;
    if (Array.isArray(req.targets) && req.targets.length && !opts.target) {
      opts.target = req.targets;
    }
    if (typeof req.parent === 'string' && req.parent) opts.parent = req.parent;
    if (req.replacementTarget !== undefined)
      opts.replacementTarget = req.replacementTarget;
    if (typeof req.copyMaterialFrom === 'string' && req.copyMaterialFrom)
      opts.copyMaterialFrom = req.copyMaterialFrom;
    if (typeof req.preserveTransform === 'boolean')
      opts.preserveTransform = req.preserveTransform;
    if (typeof req.preserveTargetName === 'boolean')
      opts.preserveTargetName = req.preserveTargetName;
    if (req.transform && typeof req.transform === 'object')
      opts.transform = req.transform;
    if (replacement !== undefined) opts.replacement = replacement;
    let receipt = await node.previewNodeEdit(opts);
    if (req.autoAccept === true && receipt && receipt.applied &&
        typeof node.acceptNodeEdit === 'function') {
      receipt = node.acceptNodeEdit();
    }
    emitEditResult(node, op, receipt, null);
  } catch (err) {
    emitEditResult(node, op, null, err);
  }
}

async function runPhotoCapture(node, revStr, rawOptions) {
  const rev = Number(revStr) || 0;
  let opts = {};
  if (rawOptions && String(rawOptions).trim()) {
    try {
      const parsed = JSON.parse(String(rawOptions));
      if (parsed && typeof parsed === 'object') opts = parsed;
    } catch {
      // Ignore malformed options JSON and use defaults.
    }
  }
  try {
    const v = node.viewer;
    if (v && typeof v.flushDaylightIbl === 'function') {
      try {
        v.flushDaylightIbl();
      } catch {
        // Ignore.
      }
    }
    if (typeof node.toBlob !== 'function') {
      throw new Error('Viewport photo capture unavailable');
    }
    const scale = Number(opts.scale) > 0 ? Number(opts.scale) : 2;
    const maxDimension = Number(opts.maxDimension) > 0 ? Number(opts.maxDimension) : 4096;
    const mimeType = typeof opts.mimeType === 'string' && opts.mimeType ? opts.mimeType : 'image/png';
    const blob = await node.toBlob({
      mimeType,
      scale,
      supersample: scale,
      maxDimension,
    });
    const filePath = URL.createObjectURL(blob);
    let width = 0;
    let height = 0;
    try {
      if (typeof createImageBitmap === 'function') {
        const bmp = await createImageBitmap(blob);
        width = bmp.width;
        height = bmp.height;
        if (typeof bmp.close === 'function') bmp.close();
      }
    } catch {
      // Ignore dimension probe errors.
    }
    const fovDeg =
      (v && v.camera && Number.isFinite(v.camera.fov) ? Number(v.camera.fov) : 0) ||
      (typeof node.getFieldOfView === 'function' ? Number(node.getFieldOfView()) : 30) ||
      30;
    const visibleNames = [];
    const seen = new Set();
    const pushName = (raw) => {
      const s = String(raw || '').trim();
      if (!s || s.startsWith('__') || s.startsWith('Batch_') || seen.has(s)) return;
      seen.add(s);
      visibleNames.push(s);
    };
    const meshes = v && Array.isArray(v.meshes) ? v.meshes : [];
    for (let i = 0; i < meshes.length && visibleNames.length < 32; i++) {
      const m = meshes[i];
      const obj = m && m.object3d;
      if (!obj || obj.visible === false) continue;
      if (m.name) pushName(m.name);
      const mat = obj.material;
      if (Array.isArray(mat)) {
        for (let j = 0; j < mat.length && visibleNames.length < 32; j++) {
          if (mat[j] && mat[j].name) pushName(mat[j].name);
        }
      } else if (mat && mat.name) {
        pushName(mat.name);
      }
    }
    let walkPoseJson = '';
    try {
      const wt = node.walkthroughController;
      const mode = typeof node.getNavigationMode === 'function' ? node.getNavigationMode() : 'orbit';
      if (wt && mode !== 'orbit' && typeof wt.getPose === 'function') {
        const p = wt.getPose();
        if (p && Array.isArray(p.position) && p.position.length >= 3) {
          const eh = Number.isFinite(p.eyeHeight) ? Number(p.eyeHeight) : 1.65;
          walkPoseJson = safeJson({
            eyePosition: [Number(p.position[0]), Number(p.position[1]) + eh, Number(p.position[2])],
            ...(Number.isFinite(p.yawDeg) ? {yawDeg: Number(p.yawDeg)} : {}),
            ...(Number.isFinite(p.pitchDeg) ? {pitchDeg: Number(p.pitchDeg)} : {}),
            eyeHeight: eh,
          }, '');
        }
      }
    } catch {
      walkPoseJson = '';
    }
    dispatch(node, 'photo-captured', {
      revision: rev,
      filePath,
      width,
      height,
      fovDeg,
      visibleNamesJson: safeJson(visibleNames, '[]'),
      walkPoseJson,
      error: '',
    });
  } catch (err) {
    dispatch(node, 'photo-captured', {
      revision: rev,
      filePath: '',
      width: 0,
      height: 0,
      fovDeg: 0,
      visibleNamesJson: '[]',
      walkPoseJson: '',
      error: clip(err && err.message ? err.message : String(err || 'Photo capture failed')),
    });
  }
}

const hiddenMeshesByNode = new WeakMap();
const hiddenMeshesReapplying = new WeakSet();

function parseMeshNameSet(raw) {
  const s = String(raw || '').trim();
  if (!s || s === '[]') return new Set();
  if (s.startsWith('[')) {
    try {
      const arr = JSON.parse(s);
      if (Array.isArray(arr)) {
        return new Set(arr.map((x) => String(x || '').trim()).filter(Boolean));
      }
    } catch (_) {
      return new Set();
    }
  }
  return new Set([s]);
}

function applyHiddenMeshes(node, raw) {
  const prev = hiddenMeshesByNode.get(node) || new Map();
  const names = parseMeshNameSet(raw);
  const next = new Map();
  const v = node.viewer;
  let changed = false;
  if (v && names.size > 0) {
    const visit = (obj, meshName, entry) => {
      if (!obj || typeof obj !== 'object' || next.has(obj)) return;
      const n1 = typeof meshName === 'string' ? meshName.trim() : '';
      const n2 = typeof obj.name === 'string' ? obj.name.trim() : '';
      if (!((n1 && names.has(n1)) || (n2 && names.has(n2)))) return;
      if (prev.has(obj)) {
        const tracked = entry || prev.get(obj) || null;
        next.set(obj, tracked);
        if (tracked && tracked.visible !== false) {
          tracked.visible = false;
          changed = true;
        }
        if (obj.visible !== false) {
          obj.visible = false;
          changed = true;
        }
      } else if ((!entry || entry.visible !== false) && obj.visible !== false) {
        // Update `entry.visible` on `v.meshes[i]` alongside `obj.visible` so
        // `ThreeJsView.syncMeshesToThree()` preserves the hidden state across frames.
        if (entry) entry.visible = false;
        obj.visible = false;
        next.set(obj, entry || null);
        changed = true;
      }
    };
    const meshes = Array.isArray(v.meshes) ? v.meshes : [];
    for (let i = 0; i < meshes.length; i++) {
      const m = meshes[i];
      if (m && m.object3d) visit(m.object3d, m.name, m);
    }
    if (v.scene && typeof v.scene.traverse === 'function') {
      v.scene.traverse((obj) => visit(obj, obj.name, null));
    }
  }
  let restoredAny = false;
  for (const [obj, entry] of prev.entries()) {
    if (!next.has(obj)) {
      if (entry && typeof entry === 'object' && entry.visible === false) {
        entry.visible = true;
        restoredAny = true;
        changed = true;
      }
      if (obj && typeof obj === 'object' && obj.visible === false) {
        obj.visible = true;
        restoredAny = true;
        changed = true;
      }
    }
  }
  if (next.size > 0) hiddenMeshesByNode.set(node, next);
  else hiddenMeshesByNode.delete(node);
  if (restoredAny && node.layersController && typeof node.layersController.refresh === 'function') {
    // Re-apply layer visibility so restoring a mesh does not unhide meshes on a hidden layer.
    hiddenMeshesReapplying.add(node);
    try {
      node.layersController.refresh(v);
      for (const [obj, entry] of next.entries()) {
        if (entry && typeof entry === 'object') entry.visible = false;
        if (obj && typeof obj === 'object') obj.visible = false;
      }
    } finally {
      hiddenMeshesReapplying.delete(node);
    }
    changed = true;
  }
  if (changed && v) {
    if (typeof v.requestRender === 'function') v.requestRender();
    else if (typeof v.render === 'function') v.render();
  }
}

const cameraActionRevByNode = new WeakMap();

function applyCameraAction(node, raw) {
  const s = String(raw || '').trim();
  if (!s) return;
  let act;
  try {
    act = JSON.parse(s);
  } catch (_) {
    return;
  }
  if (!act || typeof act !== 'object') return;
  const rev = act.rev != null ? String(act.rev) : '';
  if (!rev || cameraActionRevByNode.get(node) === rev) return;
  cameraActionRevByNode.set(node, rev);
  const eyeH = (typeof act.eyeHeight === 'number' && Number.isFinite(act.eyeHeight))
      ? Math.max(0.4, Math.min(4.0, act.eyeHeight))
      : null;
  if (eyeH !== null) {
    node.setAttribute('eye-height', eyeH.toFixed(3) + 'm');
  }
  if (typeof act.target === 'string' && act.target.trim()) {
    node.setAttribute('camera-target', act.target.trim());
  }
  if (typeof act.orbit === 'string' && act.orbit.trim()) {
    node.setAttribute('camera-orbit', act.orbit.trim());
  }
  const hasEyePos = Array.isArray(act.eyePosition) && act.eyePosition.length >= 3 &&
      act.eyePosition.every((n) => typeof n === 'number' && Number.isFinite(n));
  if (hasEyePos) {
    const yaw = (typeof act.yawDeg === 'number' && Number.isFinite(act.yawDeg))
        ? act.yawDeg : undefined;
    const pitch = (typeof act.pitchDeg === 'number' && Number.isFinite(act.pitchDeg))
        ? act.pitchDeg : undefined;
    const curEyeH = eyeH !== null ? eyeH :
        (parseFloat(node.getAttribute('eye-height') || '') || 1.68);
    const ex = act.eyePosition[0];
    const ey = act.eyePosition[1] - curEyeH;
    const ez = act.eyePosition[2];
    loadPluginById('walkthrough').then(() => {
      if (typeof node.teleportTo === 'function') {
        node.teleportTo(ex, ey, ez, yaw, pitch);
      }
      if (act.level === true && typeof node.levelPitch === 'function') {
        node.levelPitch();
      }
    });
  } else if (act.level === true) {
    const navMode = typeof node.getNavigationMode === 'function'
        ? node.getNavigationMode() : 'orbit';
    if (navMode && navMode !== 'orbit') {
      if (typeof node.levelPitch === 'function') node.levelPitch();
    } else if (!(typeof act.orbit === 'string' && act.orbit.trim()) &&
        typeof node.getCameraOrbit === 'function') {
      const o = node.getCameraOrbit();
      if (o && Number.isFinite(o.theta) && Number.isFinite(o.radius)) {
        node.setAttribute('camera-orbit', o.theta + 'rad 90deg ' + o.radius + 'm');
      }
    }
  }
  if (act.jump === true && typeof node.jumpCameraToGoal === 'function') {
    node.jumpCameraToGoal();
  }
  if (node.viewer && typeof node.viewer.requestRender === 'function') {
    node.viewer.requestRender();
  }
}

function wireStudioTriggers(node, bundleMod) {
  let lastReset = node.getAttribute('data-camera-reset-key');
  let lastBookmark = node.getAttribute('data-bookmark-name');
  let lastEditRev = node.getAttribute('data-edit-revision');
  let lastPhotoRev = node.getAttribute('data-photo-capture-revision');
  let lastMeasureClearRev = node.getAttribute('data-measure-clear-revision');
  let lastCameraAction = node.getAttribute('data-camera-action') || '';
  let lastHiddenMeshes = node.getAttribute('data-hidden-meshes') || '';
  let lastHiddenLayers = node.getAttribute('hidden-layers') || '';
  let lastSoloLayer = node.getAttribute('solo-layer') || '';
  const scheduleHiddenMeshesReapply = () => {
    if (hiddenMeshesReapplying.has(node)) return;
    const raw = node.getAttribute('data-hidden-meshes') || '';
    if (!raw || raw === '[]') return;
    const run = () => {
      if (hiddenMeshesReapplying.has(node)) return;
      const cur = node.getAttribute('data-hidden-meshes') || '';
      if (cur && cur !== '[]') applyHiddenMeshes(node, cur);
    };
    // Defer one microtask so `LayersController`'s MutationObserver finishes
    // `syncAttributes -> applyVisibility` first (even when loaded lazily after
    // `wireStudioTriggers`), then re-enforce `data-hidden-meshes` before paint.
    if (typeof queueMicrotask === 'function') queueMicrotask(run);
    else Promise.resolve().then(run);
  };
  new MutationObserver((records) => {
    for (const r of records) {
      if (r.attributeName === 'data-camera-reset-key') {
        const v = node.getAttribute('data-camera-reset-key');
        if (v !== lastReset) {
          lastReset = v;
          if (v && typeof node.resetCamera === 'function') node.resetCamera();
        }
      } else if (r.attributeName === 'data-bookmark-name') {
        const v = node.getAttribute('data-bookmark-name');
        if (v !== lastBookmark) {
          lastBookmark = v;
          if (v) jumpToBookmark(node, v);
        }
      } else if (r.attributeName === 'data-edit-revision') {
        const v = node.getAttribute('data-edit-revision');
        if (v !== lastEditRev) {
          lastEditRev = v;
          if (v) runSceneEdit(node, bundleMod, node.getAttribute('data-edit-payload'));
        }
      } else if (r.attributeName === 'data-photo-capture-revision') {
        const v = node.getAttribute('data-photo-capture-revision');
        if (v !== lastPhotoRev) {
          lastPhotoRev = v;
          if (v && v !== '0') {
            void runPhotoCapture(node, v, node.getAttribute('data-photo-capture-options'));
          }
        }
      } else if (r.attributeName === 'data-measure-clear-revision') {
        const v = node.getAttribute('data-measure-clear-revision');
        if (v !== lastMeasureClearRev) {
          lastMeasureClearRev = v;
          if (v && v !== '0') {
            if (typeof node.clearMeasurements === 'function') node.clearMeasurements();
            if (node.viewer && typeof node.viewer.requestRender === 'function') {
              node.viewer.requestRender();
            }
          }
        }
      } else if (r.attributeName === 'data-camera-action') {
        const v = node.getAttribute('data-camera-action') || '';
        if (v !== lastCameraAction) {
          lastCameraAction = v;
          if (v) applyCameraAction(node, v);
        }
      } else if (r.attributeName === 'data-hidden-meshes') {
        const v = node.getAttribute('data-hidden-meshes') || '';
        if (v !== lastHiddenMeshes) {
          lastHiddenMeshes = v;
          applyHiddenMeshes(node, v);
        }
      } else if (r.attributeName === 'hidden-layers') {
        const v = node.getAttribute('hidden-layers') || '';
        if (v !== lastHiddenLayers) {
          lastHiddenLayers = v;
          scheduleHiddenMeshesReapply();
        }
      } else if (r.attributeName === 'solo-layer') {
        const v = node.getAttribute('solo-layer') || '';
        if (v !== lastSoloLayer) {
          lastSoloLayer = v;
          scheduleHiddenMeshesReapply();
        }
      }
    }
  }).observe(node, {
    attributes: true,
    attributeFilter: [
      'data-camera-reset-key',
      'data-bookmark-name',
      'data-edit-revision',
      'data-photo-capture-revision',
      'data-measure-clear-revision',
      'data-camera-action',
      'data-hidden-meshes',
      'hidden-layers',
      'solo-layer',
    ],
  });
}

function wirePluginHelpers(node, specId, mod) {
  if (!mod) return;
  if (specId === 'spatial') {
    wireDetections(node, mod);
    const capsSpec = node.getAttribute('capabilities') || 'none';
    if (hasCap(capsSpec, 'network') && hasCap(capsSpec, 'microphone')) {
      armGeminiLive(node, mod);
    }
  } else if (specId === 'sim') {
    wireScenarioReset(node, mod);
  }
}

function ensurePluginsForAttr(node, attr) {
  for (const spec of PLUGIN_SPECS) {
    if (!spec.attrs.has(attr)) continue;
    if (window[spec.globalName]) {
      wirePluginHelpers(node, spec.id, window[spec.globalName]);
    } else {
      loadPluginSpec(spec).then((mod) => wirePluginHelpers(node, spec.id, mod));
    }
  }
}

function hasCap(capsSpec, name) {
  const target = String(name || '').toLowerCase().replace(/-/g, '_');
  const tokens = String(capsSpec || '').trim().split(/\s+/);
  let granted = false;
  for (const raw of tokens) {
    if (!raw) continue;
    const neg = raw.length > 1 && raw.charAt(0) === '-';
    const tok = neg ? raw.slice(1) : raw;
    const head =
        tok.split('@')[0].split(':')[0].toLowerCase().replace(/-/g, '_');
    if (head === 'none' && !neg) {
      granted = false;
    } else if (head === 'all' || head === '*') {
      granted = !neg;
    } else if (
        head === 'viewer' &&
        (target === 'network' || target === 'remote_content' ||
         target === 'camera' || target === 'external_handoff')) {
      granted = !neg;
    } else if (head === target) {
      granted = !neg;
    }
  }
  return granted;
}

function hasAllCaps(capsSpec, caps) {
  return caps.every((c) => hasCap(capsSpec, c));
}

let loadedPrimaryBundle = null;
let primaryBundlePromise = null;

function loadPrimaryBundle(wantWebGPU) {
  const isReady = (m) => Boolean(m && m.ThreeLiveElement);
  if (loadedPrimaryBundle && isReady(window.ThreeLiveBundle)) {
    return Promise.resolve(
        {mod: window.ThreeLiveBundle, file: loadedPrimaryBundle});
  }
  if (primaryBundlePromise) return primaryBundlePromise;
  const p = (async () => {
    if (wantWebGPU) {
      try {
        const mod = await loadScriptGlobal(
            BASE + 'three-live-full-webgpu.min.js', 'ThreeLiveBundle', isReady);
        loadedPrimaryBundle = 'three-live-full-webgpu.min.js';
        return {mod, file: loadedPrimaryBundle};
      } catch (err) {
        // Fall back to the WebGL2 bundle if the opt-in WebGPU build is absent
        // (e.g. hosts pinned to three-live@2.0.1 or without three/webgpu).
        console.warn(
            '[ThreeLive] WebGPU full bundle unavailable; falling back to three-live-full.js.',
            err);
      }
    }
    const mod = await loadScriptGlobal(
        BASE + 'three-live-full.js', 'ThreeLiveBundle', isReady);
    loadedPrimaryBundle = 'three-live-full.js';
    return {mod, file: loadedPrimaryBundle};
  })().catch((err) => {
    primaryBundlePromise = null;
    throw err;
  });
  primaryBundlePromise = p;
  return p;
}

async function bootOne(placeholder) {
  placeholder.setAttribute('data-ae-booted', '');
  const aether = window.Aether;
  const fallbackCaps = aether &&
          typeof aether.isCurrentRouteTrusted === 'function' &&
          aether.isCurrentRouteTrusted() ?
      'all' :
      'scripts';
  const rawCapsAttr = placeholder.getAttribute('data-ae-capabilities');
  const capsSpec =
      (rawCapsAttr !== null ? rawCapsAttr : fallbackCaps).trim() || 'none';
  placeholder.removeAttribute('data-ae-capabilities');
  // Before clean() strips "off" values: a bound plugin prop should preload its
  // plugin bundle even while its initial value is off.
  const boundTargets = boundTargetAttrs(placeholder);
  clean(placeholder);
  let deniedInitialCode = false;
  for (const [attr, reqCaps] of Object.entries(ATTR_CAPABILITY_GATES)) {
    if (!hasAllCaps(capsSpec, reqCaps)) {
      if (placeholder.hasAttribute(attr)) {
        if (attr === 'code' && placeholder.getAttribute(attr)) {
          deniedInitialCode = true;
        }
        placeholder.removeAttribute(attr);
      }
      boundTargets.delete(attr);
    }
  }
  if (placeholder.getAttribute('xr-mode') === 'ar' &&
      !hasCap(capsSpec, 'camera')) {
    placeholder.removeAttribute('xr-mode');
  }
  const requestedWebGPU =
      String(placeholder.getAttribute('renderer') || '').trim().toLowerCase() ===
      'webgpu';
  const hasWebGPU =
      typeof navigator !== 'undefined' && Boolean(navigator.gpu);
  let loaded = null;
  let primaryBundle = 'three-live-full.js';
  try {
    const res = await loadPrimaryBundle(requestedWebGPU && hasWebGPU);
    loaded = res.mod;
    primaryBundle = res.file;
  } catch (err) {
    // Keep the placeholder and its fallback.
    console.warn('[ThreeLive] three-live bundle unavailable.', err);
    return;
  }
  // If WebGPU was requested on a browser without navigator.gpu (or the WebGPU
  // bundle wasn't staged), switch the materialized element to webgl2 so the
  // fallback bundle doesn't emit a redundant missing-bundle warning.
  if (requestedWebGPU && primaryBundle !== 'three-live-full-webgpu.min.js') {
    placeholder.setAttribute('renderer', 'webgl2');
  }
  const plugins = neededPlugins(placeholder, boundTargets);
  const pluginMods = new Map();
  if (plugins.length) {
    const results = await Promise.all(plugins.map(loadPluginSpec));
    for (let i = 0; i < plugins.length; i++) {
      if (results[i]) pluginMods.set(plugins[i].id, results[i]);
    }
  }
  const mod = (loaded && loaded.ThreeLiveElement) ?
      loaded :
      (window.ThreeLiveBundle || loaded);
  const spatialMod = pluginMods.get('spatial') || window.ThreeLiveSpatial || null;
  const simMod = pluginMods.get('sim') || window.ThreeLiveSim || null;
  const ThreeLiveCtor =
      (mod && mod.ThreeLiveElement) || customElements.get('three-live');
  if (ThreeLiveCtor) {
    const baseHref = document.baseURI || window.location.href;
    ThreeLiveCtor.sandboxEngineSrc =
        new URL(BASE + primaryBundle, baseHref).href;
    ThreeLiveCtor.sandboxIframeSrc = new URL(
                                         BASE + 'web/three-live-sandbox.html',
                                         baseHref,
                                         )
                                         .href;
  }
  // Under host documents enforcing Trusted Types (e.g. `trusted-types aether`),
  // direct blob workers in the host document are blocked; run the worker inside
  // the isolated sandbox iframe (`three-live-sandbox.html`).
  if (typeof window.trustedTypes !== 'undefined' && window.trustedTypes) {
    placeholder.setAttribute('sandbox', 'iframe');
  }
  placeholder.setAttribute('capabilities', capsSpec);
  if (!hasCap(capsSpec, 'scripts') && placeholder.hasAttribute('code')) {
    if (placeholder.getAttribute('code')) deniedInitialCode = true;
    placeholder.removeAttribute('code');
  }
  if (placeholder.hasAttribute('code') && hasCap(capsSpec, 'scripts')) {
    placeholder.setAttribute('allow-client-scripts', '');
  } else {
    placeholder.removeAttribute('allow-client-scripts');
  }
  // The AR button is shown when `ar` is present and `camera` capability is
  // granted. Spatial modes also need it to enter XR. Evaluate after
  // `forwardReactiveProps(el)` normalizes any reactive `ar="false"` written
  // while the bundle was loading. Wire listeners before deferred `src` /
  // `script-src` attributes are applied so synchronous security or load errors
  // are never dropped.
  const el = materialize(placeholder, 'three-live', wireEvents);
  if (deniedInitialCode) {
    dispatch(el, 'error', {
      message: 'Capability scripts required for code',
      stage: 'script',
    });
  }
  forwardReactiveProps(el);
  wireDetections(el, spatialMod);
  wireScenarioReset(el, simMod);
  wireStudioTriggers(el, mod);
  await customElements.whenDefined('three-live');
  const liveAr = el.getAttribute('ar');
  const liveXrMode = el.getAttribute('xr-mode');
  const arWanted =
      (liveAr !== null && liveAr !== 'false' && hasCap(capsSpec, 'camera')) ||
      ((liveXrMode === 'ar' || liveXrMode === 'vr' || liveXrMode === 'auto') &&
       (liveXrMode === 'vr' || hasCap(capsSpec, 'camera')));
  if (arWanted)
    el.setAttribute('ar', '');
  else
    el.removeAttribute('ar');

  const inlineCode = el.getAttribute('code');
  if (inlineCode && hasCap(capsSpec, 'scripts') &&
      typeof el.executeScript === 'function') {
    Promise.resolve(el.executeScript(inlineCode)).catch(() => {});
  }
  if (hasCap(capsSpec, 'network') && hasCap(capsSpec, 'microphone')) {
    armGeminiLive(el, spatialMod);
  }
}

function bootAll() {
  if (typeof document === 'undefined' || !document ||
      typeof document.querySelectorAll !== 'function') {
    return;
  }
  for (const p of Array.from(
           document.querySelectorAll('ae-three-live:not([data-ae-booted])'))) {
    bootOne(p);
  }
}

installAttributeHandlers();
bootAll();
if (!window.__aetherThreeLiveBootInstalled) {
  window.__aetherThreeLiveBootInstalled = true;
  window.addEventListener('aether:init-complete', () => {
    installAttributeHandlers();
    bootAll();
  });
  if (typeof MutationObserver !== 'undefined' && document.documentElement) {
    new MutationObserver(bootAll).observe(document.documentElement, {
      childList: true,
      subtree: true,
    });
  }
}
})();
