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
// The SSR placeholder <ae-three-live> shows the fallback children until this
// script creates the real <three-live> or <xr-live> element, so no viewer
// (and no WebGL context or scene fetch) is created and then thrown away.
const BASE = '/native_views/ThreeLive/';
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
};
const OPTIONAL_ATTRS = [
  'src',
  'scene-src',
  'ios-src',
  'script-src',
  'code',
  'poster',
  'scale',
  'camera-orbit',
  'camera-target',
  'min-camera-orbit',
  'max-camera-orbit',
  'field-of-view',
  'selected-mesh',
  'exposure',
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
];
const XR_ATTRS = [
  'xr-mode',
  'xr-depth',
  'xr-hands',
  'xr-simulator',
  'xr-profile',
  'sound-feedback',
  'world-understanding',
  'spatial-paint',
  'xr-spatial',
  'xr-blocks',
  'allow-remote-splats',
  'data-gemini-live-url',
  'detections',
  'spatial-measure',
  'measure-unit',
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
  // xr-live-sim (bundled in xr-live-full.js).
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
  selectedmesh: 'selected-mesh',
  armodes: 'ar-modes',
  arscale: 'ar-scale',
  arplacement: 'ar-placement',
  environmentintensity: 'exposure',
  environmentimage: 'environment-image',
  skyboximage: 'skybox-image',
  shadowintensity: 'shadow-intensity',
  shadowsoftness: 'shadow-softness',
  tonemapping: 'tone-mapping',
  bloom: 'bloom',
  bloomthreshold: 'bloom-threshold',
  bloomradius: 'bloom-radius',
  outline: 'outline',
  outlineselected: 'outline-selected',
  outlinecolor: 'outline-color',
  animationname: 'animation-name',
  variantname: 'variant-name',
  autorotate: 'auto-rotate',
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
  magneticsnap: 'magnetic-snap',
  snapgrid: 'snap-grid',
  snapangle: 'snap-angle',
  gazedwell: 'gaze-dwell',
  dwelltime: 'dwell-time',
  explode: 'explode',
  explodemode: 'explode-mode',
  explodescale: 'explode-scale',
  sectionplane: 'section-plane',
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
};
const BOOL_SET = new Set(BOOL_ATTRS);
const MAX_FIELD_CHARS = 4096;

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

function hasAny(node, names) {
  return names.some((a) => node.hasAttribute(a));
}

function clip(v) {
  return String(v ?? '').slice(0, MAX_FIELD_CHARS);
}

function finite(v) {
  return typeof v === 'number' && Number.isFinite(v) ? v : 0;
}

/** Runs the node's Aether action for `trigger` with `$event` fields. */
function dispatch(node, trigger, event) {
  const hash = node.getAttribute('ae-on-' + trigger);
  const aether = window.Aether;
  if (hash && aether && typeof aether.executeAction === 'function') {
    aether.executeAction(hash, node, Object.assign({type: trigger}, event));
  }
}

/** Maps element DOM events to the manifest's `$event` payloads. */
function wireEvents(node) {
  const on = (type, fn) =>
      node.addEventListener(type, (e) => fn(e.detail || {}));
  on('meshclick', (d) => dispatch(node, 'mesh-click', {
                    mesh: clip(d.meshName),
                    nodeIndex: Number.isInteger(d.nodeIndex) ? d.nodeIndex : -1,
                  }));
  let cameraTimer = 0;
  on('camera-change', (d) => {
    clearTimeout(cameraTimer);
    // Orbit drags fire every frame; report once the camera settles.
    cameraTimer = setTimeout(() => {
      // The element reports whole degrees (theta 0..359, phi elevation) and
      // meters.
      const theta = Math.round(finite(d.theta));
      const phi = Math.round(finite(d.phi));
      const distance = Math.round(finite(d.distance) * 100) / 100;
      dispatch(node, 'camera-change', {
        orbit: theta + 'deg ' + phi + 'deg ' + distance + 'm',
        theta,
        phi,
        distance,
        zoom: finite(d.zoom),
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

/** Restarts the simulation whenever `scenarioResetKey` changes. */
function wireScenarioReset(node, mod) {
  const reset = mod && mod.resetSimScenario;
  if (typeof reset !== 'function') return;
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

/** Forwards SSR reactive updates (lowercased names) to element attributes. */
function forwardReactiveProps(node) {
  const sync = (lower) => {
    const v = node.getAttribute(lower);
    if (v === null) return;
    const target = REACTIVE_ATTRS[lower];
    if (target === 'spatial-measure' &&
        (v === 'none' || v === 'false' || v === 'off')) {
      node.setAttribute(target, 'none');
      return;
    }
    if (v === '' || (BOOL_SET.has(target) && v === 'false') ||
        (target in OFF_VALUES && v === OFF_VALUES[target])) {
      node.removeAttribute(target);
    } else {
      node.setAttribute(target, BOOL_SET.has(target) ? '' : v);
    }
  };
  const keys = Object.keys(REACTIVE_ATTRS);
  keys.forEach(sync);
  let lastCode = node.getAttribute('code');
  new MutationObserver((records) => {
    // If a scene source (`code`, `scenesrc`, `scriptsrc`) changed in this batch,
    // blank the viewer immediately before syncing camera attributes so the
    // previous scene never jumps or resizes before the new scene loads.
    const sceneChanged = records.some(
        (r) => r.attributeName === 'code' || r.attributeName === 'scenesrc' ||
            r.attributeName === 'scriptsrc');
    if (sceneChanged && node.viewer &&
        typeof node.viewer.clearScene === 'function') {
      node.viewer.clearScene();
    }
    for (const r of records) {
      if (r.attributeName === 'code') {
        const nextCode = node.getAttribute('code');
        if (nextCode === lastCode) continue;
        lastCode = nextCode;
        if (nextCode && typeof node.executeScript === 'function') {
          node.setAttribute('allow-client-scripts', '');
          node.executeScript(nextCode);
        }
      } else if (r.attributeName in REACTIVE_ATTRS) {
        sync(r.attributeName);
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
      typeof blocks.parseDetections !== 'function') {
    return;
  }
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
  if (!url || !blocks || typeof blocks.connectGeminiLive !== 'function') return;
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
function materialize(placeholder, tag) {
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
  for (const [name, value] of deferred) {
    el.setAttribute(name, value);
  }
  return el;
}

async function bootOne(placeholder) {
  placeholder.setAttribute('data-ae-booted', '');
  clean(placeholder);
  // One XR-capable bundle serves both elements, so once any instance on the
  // page has loaded it, every later instance reuses it (one copy of the
  // engine, one set of plugin objects).
  let xr =
      hasAny(placeholder, XR_ATTRS) || Boolean(customElements.get('xr-live'));
  let loaded = null;
  try {
    // xr-live-full bundles and registers the spatial plugins (hold-to-ask,
    // handles, paint, ...) before any element connects, so one import suffices.
    loaded =
        await import(BASE + (xr ? 'xr-live-full.js' : 'three-live-full.js'));
  } catch (err) {
    console.warn(
        '[ThreeLive] spatial bundles unavailable; using <three-live>.', err);
    xr = false;
    try {
      loaded = await import(BASE + 'three-live-full.js');
    } catch (err2) {
      // Keep the placeholder and its fallback children.
      console.warn('[ThreeLive] three-live bundle unavailable.', err2);
      return;
    }
  }
  const mod = (loaded && loaded.ThreeLiveElement) ?
      loaded :
      (window.XRLiveFull || window.ThreeLiveBundle || loaded);
  const blocks = xr ? mod : null;
  const ThreeLiveCtor =
      (mod && mod.ThreeLiveElement) || customElements.get('three-live');
  if (ThreeLiveCtor) {
    ThreeLiveCtor.sandboxEngineSrc =
        new URL(
            BASE + (xr ? 'xr-live-full.js' : 'three-live-full.js'),
            window.location.href,
            )
            .href;
    ThreeLiveCtor.sandboxIframeSrc = new URL(
                                         BASE + 'web/three-live-sandbox.html',
                                         window.location.href,
                                         )
                                         .href;
  }
  // Under host documents enforcing Trusted Types (e.g. `trusted-types aether`),
  // direct blob workers in the host document are blocked; run the worker inside
  // the isolated sandbox iframe (`three-live-sandbox.html`).
  if (typeof window.trustedTypes !== 'undefined' && window.trustedTypes) {
    placeholder.setAttribute('sandbox', 'iframe');
  }
  if (placeholder.hasAttribute('code')) {
    placeholder.setAttribute('allow-client-scripts', '');
  }
  // The AR button is shown when `ar` is present. <xr-live> adds it when absent,
  // so remember the author's choice; spatial modes need it to enter XR.
  const xrMode = placeholder.getAttribute('xr-mode');
  const arWanted = placeholder.hasAttribute('ar') || xrMode === 'ar' ||
      xrMode === 'vr' || xrMode === 'auto';
  const tag = xr && hasAny(placeholder, XR_ATTRS) ? 'xr-live' : 'three-live';
  const el = materialize(placeholder, tag);
  wireEvents(el);
  forwardReactiveProps(el);
  wireDetections(el, blocks);
  wireScenarioReset(el, blocks);
  await customElements.whenDefined(tag);
  if (arWanted)
    el.setAttribute('ar', '');
  else
    el.removeAttribute('ar');

  const inlineCode = el.getAttribute('code');
  if (inlineCode && typeof el.executeScript === 'function') {
    el.executeScript(inlineCode);
  }
  armGeminiLive(el, blocks);
}

function bootAll() {
  for (const p of Array.from(
           document.querySelectorAll('ae-three-live:not([data-ae-booted])'))) {
    bootOne(p);
  }
}

bootAll();
if (!window.__aetherThreeLiveBootInstalled) {
  window.__aetherThreeLiveBootInstalled = true;
  window.addEventListener('aether:init-complete', bootAll);
  if (typeof MutationObserver !== 'undefined' && document.documentElement) {
    new MutationObserver(bootAll).observe(document.documentElement, {
      childList: true,
      subtree: true,
    });
  }
}
})();
