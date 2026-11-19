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

/**
 * `@aether/lottie` on the web: the `<aether-lottie>` element.
 *
 * The SSR template (`web.html`) renders the element with the node's props as
 * attributes and its `fallback` inside it; bound props stay live
 * because the runtime rewrites the attributes (`ae-attr` bindings). The player
 * is lottie-web's light (SVG-only, no `eval`) build, loaded on first mount.
 * Aether's playback model (`Aether.playback.Playback`, STATE_SEMANTICS.md
 * §16) drives the frame; lottie-web never runs its own clock. The runtime's
 * `playback` plugin publishes it: a lazy chunk the SSR preloads on pages that
 * render this package (`"playback": true`), which may evaluate after this
 * module, so the element waits for it (`aetherPlayback`).
 */

const MAX_LOTTIE_BYTES = 4 * 1024 * 1024;

let playerPromise = null;

/** `Aether.playback`, once the runtime's `playback` plugin has published it. */
function aetherPlayback() {
  const ready = () => window.Aether?.playback;
  if (ready()) return Promise.resolve(ready());
  return new Promise((resolve) => {
    window.addEventListener('aether:playback', () => resolve(ready()), {once: true});
  });
}

/** Loads lottie-web's light build once (a UMD script that sets `window.lottie`). */
function loadPlayer() {
  if (window.lottie) return Promise.resolve(window.lottie);
  if (!playerPromise) {
    playerPromise = new Promise((resolve, reject) => {
      const script = document.createElement('script');
      script.src = new URL('./vendor/lottie_light.js', import.meta.url).href;
      script.async = true;
      script.onload = () =>
        window.lottie ? resolve(window.lottie) : reject(new Error('lottie-web did not load'));
      script.onerror = () => reject(new Error('lottie-web failed to load'));
      document.head.appendChild(script);
    });
  }
  return playerPromise;
}

// Attributes are lowercased by HTML; the props keep their manifest names.
const PROPS = {
  src: 'src',
  url: 'url',
  resource: 'resource',
  poster: 'poster',
  progress: 'progress',
  frame: 'frame',
  playbackspeed: 'playbackSpeed',
  progressstart: 'progressStart',
  progressend: 'progressEnd',
  framestart: 'frameStart',
  frameend: 'frameEnd',
  playbackstate: 'playbackState',
  loop: 'loop',
  contentmode: 'contentMode',
  fliprtl: 'flipForRtl',
  flipforrtl: 'flipForRtl',
  valueoverrides: 'valueOverrides',
};
const SOURCE_PROPS = new Set(['src', 'url', 'resource', 'valueOverrides']);

function num(v) {
  if (v === null || v === undefined || v === '') return null;
  const n = Number(v);
  return Number.isFinite(n) ? n : null;
}

function bool(v) {
  return v === 'true' || v === '1' || v === '';
}

// --- value overrides (key-path patching of the parsed JSON) ------------------

export function matchKeyPath(pattern, path) {
  // `*` matches one name, `**` zero or more.
  const go = (i, j) => {
    if (i === pattern.length) return j === path.length;
    if (pattern[i] === '**') {
      for (let k = j; k <= path.length; k++) if (go(i + 1, k)) return true;
      return false;
    }
    if (j === path.length) return false;
    return (pattern[i] === '*' || pattern[i] === path[j]) && go(i + 1, j + 1);
  };
  return go(0, 0);
}

function parseColor(value) {
  if (typeof value === 'number' && Number.isFinite(value)) {
    const v = value >>> 0;
    return [
      ((v >>> 16) & 0xff) / 255,
      ((v >>> 8) & 0xff) / 255,
      (v & 0xff) / 255,
      ((v >>> 24) & 0xff) / 255,
    ];
  }
  if (typeof value !== 'string' || !value.startsWith('#')) return null;
  const hex = value.slice(1);
  if (hex.length !== 6 && hex.length !== 8) return null;
  const v = parseInt(hex, 16);
  if (!Number.isFinite(v)) return null;
  const a = hex.length === 8 ? ((v >>> 24) & 0xff) / 255 : 1;
  return [((v >> 16) & 0xff) / 255, ((v >> 8) & 0xff) / 255, (v & 0xff) / 255, a];
}

function parsePoint(value) {
  if (!Array.isArray(value) || value.length < 2) return null;
  const x = num(value[0]);
  const y = num(value[1]);
  if (x === null || y === null) return null;
  const z = value.length >= 3 ? (num(value[2]) ?? 0) : undefined;
  return z !== undefined ? [x, y, z] : [x, y];
}

/** Replaces a Lottie animatable property with a static value. */
function setStatic(prop, value) {
  if (prop && typeof prop === 'object') {
    prop.a = 0;
    prop.k = value;
  }
}

/** Applies `valueOverrides` to the parsed animation, as the native players' value providers do. */
export function applyValueOverrides(data, overrides) {
  if (!Array.isArray(overrides) || !overrides.length) return data;
  const visitShapes = (shapes, path, fn) => {
    for (const shape of shapes || []) {
      const p = [...path, shape.nm || ''];
      fn(shape, p);
      if (shape.it) visitShapes(shape.it, p, fn);
    }
  };
  const visitLayers = (layers, fn) => {
    for (const layer of layers || []) {
      const p = [layer.nm || ''];
      fn(layer, p, true);
      visitShapes(layer.shapes, p, fn);
    }
  };
  for (const o of overrides) {
    if (!o || typeof o !== 'object') continue;
    const keys = Array.isArray(o.keyPath) ? o.keyPath.map(String) : ['**'];
    const color = parseColor(o.value);
    const n = num(o.value);
    const pt = parsePoint(o.value);
    const applyToItem = (item, path, isLayer) => {
      if (!matchKeyPath(keys, path)) return;
      switch (o.property) {
        case 'color':
          if (color && item.ty === 'fl') setStatic(item.c, color);
          break;
        case 'stroke_color':
          if (color && item.ty === 'st') setStatic(item.c, color);
          break;
        case 'opacity':
          if (n !== null && (item.ty === 'fl' || item.ty === 'st')) setStatic(item.o, n);
          break;
        case 'stroke_width':
          if (n !== null && item.ty === 'st') setStatic(item.w, n);
          break;
        case 'transform_opacity':
          if (n !== null && isLayer && item.ks) setStatic(item.ks.o, n);
          break;
        case 'transform_rotation':
          if (n !== null && isLayer && item.ks) setStatic(item.ks.r, n);
          break;
        case 'transform_position':
          if (pt && isLayer && item.ks) setStatic(item.ks.p, pt);
          break;
        case 'transform_anchor':
          if (pt && isLayer && item.ks) setStatic(item.ks.a, pt);
          break;
        case 'transform_scale':
          if (pt && isLayer && item.ks) {
            setStatic(item.ks.s, pt.length === 2 ? [pt[0], pt[1], 100] : pt);
          }
          break;
        default:
          break;
      }
    };
    visitLayers(data.layers, applyToItem);
    for (const asset of data.assets || []) {
      if (asset && Array.isArray(asset.layers)) {
        visitLayers(asset.layers, applyToItem);
      }
    }
  }
  return data;
}

// --- .lottie (dotLottie ZIP archive) extraction -----------------------------

const ZIP_LOCAL_FILE_SIG = 0x04034b50;
const ZIP_CENTRAL_DIR_SIG = 0x02014b50;
const ZIP_EOCD_SIG = 0x06054b50;

function isZipArchive(bytes) {
  return (
    bytes.byteLength >= 4 &&
    bytes[0] === 0x50 &&
    bytes[1] === 0x4b &&
    bytes[2] === 0x03 &&
    bytes[3] === 0x04
  );
}

async function decompressEntryBytes(entry, bytes, view, maxBytes) {
  if (entry.compSize > maxBytes || entry.uncompSize > maxBytes) {
    throw new Error('payload too large');
  }
  if (entry.localOffset + 30 > bytes.byteLength) {
    throw new Error('corrupt .lottie archive');
  }
  if (view.getUint32(entry.localOffset, true) !== ZIP_LOCAL_FILE_SIG) {
    throw new Error('corrupt .lottie local file header');
  }
  const localNameLen = view.getUint16(entry.localOffset + 26, true);
  const localExtraLen = view.getUint16(entry.localOffset + 28, true);
  const dataStart = entry.localOffset + 30 + localNameLen + localExtraLen;
  const dataEnd = dataStart + entry.compSize;
  if (dataEnd > bytes.byteLength) {
    throw new Error('corrupt .lottie entry bounds');
  }
  const slice = bytes.subarray(dataStart, dataEnd);
  if (entry.method === 0) {
    if (slice.byteLength > maxBytes) throw new Error('payload too large');
    return new TextDecoder().decode(slice);
  }
  if (entry.method === 8) {
    if (typeof DecompressionStream === 'undefined') {
      throw new Error('DecompressionStream unavailable');
    }
    const stream = new Blob([slice])
      .stream()
      .pipeThrough(new DecompressionStream('deflate-raw'));
    const reader = stream.getReader();
    const chunks = [];
    let total = 0;
    try {
      while (true) {
        const {done, value} = await reader.read();
        if (done) break;
        total += value.byteLength;
        if (total > maxBytes) {
          await reader.cancel().catch(() => {});
          throw new Error('payload too large');
        }
        chunks.push(value);
      }
    } finally {
      reader.releaseLock();
    }
    const out = new Uint8Array(total);
    let offset = 0;
    for (const chunk of chunks) {
      out.set(chunk, offset);
      offset += chunk.byteLength;
    }
    return new TextDecoder().decode(out);
  }
  throw new Error(`unsupported .lottie compression method ${entry.method}`);
}

/**
 * Extracts and parses the animation JSON from a `.lottie` (dotLottie v1/v2) ZIP archive.
 * Enforces `maxBytes` on both the archive and the decompressed JSON stream.
 */
export async function extractDotLottieJson(buffer, maxBytes = MAX_LOTTIE_BYTES) {
  const bytes =
    buffer instanceof Uint8Array
      ? buffer
      : new Uint8Array(buffer instanceof ArrayBuffer ? buffer : buffer.buffer);
  if (bytes.byteLength > maxBytes) throw new Error('payload too large');
  if (!isZipArchive(bytes)) throw new Error('not a .lottie archive');
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);

  let eocdOffset = -1;
  const minEocd = Math.max(0, bytes.byteLength - 65557);
  for (let i = bytes.byteLength - 22; i >= minEocd; i--) {
    if (view.getUint32(i, true) === ZIP_EOCD_SIG) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) throw new Error('corrupt .lottie archive (missing EOCD)');

  const totalEntries = view.getUint16(eocdOffset + 10, true);
  const cdOffset = view.getUint32(eocdOffset + 16, true);
  const entries = new Map();
  const decoder = new TextDecoder();
  let pos = cdOffset;
  for (let i = 0; i < totalEntries; i++) {
    if (pos + 46 > bytes.byteLength || view.getUint32(pos, true) !== ZIP_CENTRAL_DIR_SIG) {
      throw new Error('corrupt .lottie central directory');
    }
    const method = view.getUint16(pos + 10, true);
    const compSize = view.getUint32(pos + 20, true);
    const uncompSize = view.getUint32(pos + 24, true);
    const nameLen = view.getUint16(pos + 28, true);
    const extraLen = view.getUint16(pos + 30, true);
    const commentLen = view.getUint16(pos + 32, true);
    const localOffset = view.getUint32(pos + 42, true);
    if (pos + 46 + nameLen + extraLen + commentLen > bytes.byteLength) {
      throw new Error('corrupt .lottie entry name');
    }
    const rawName = decoder.decode(bytes.subarray(pos + 46, pos + 46 + nameLen));
    const name = rawName.replace(/^\/+/, '');
    entries.set(name, {name, method, compSize, uncompSize, localOffset});
    pos += 46 + nameLen + extraLen + commentLen;
  }

  let targetEntry = null;
  const manifestEntry = entries.get('manifest.json');
  if (manifestEntry) {
    const manifestText = await decompressEntryBytes(manifestEntry, bytes, view, maxBytes);
    const manifest = JSON.parse(manifestText);
    const animId =
      manifest?.activeAnimationId ||
      (Array.isArray(manifest?.animations) && manifest.animations[0]?.id);
    if (typeof animId === 'string' && animId) {
      targetEntry =
        entries.get(`animations/${animId}.json`) ||
        entries.get(`a/${animId}.json`) ||
        entries.get(`${animId}.json`);
    }
  }
  if (!targetEntry) {
    for (const [name, entry] of entries.entries()) {
      if (
        name !== 'manifest.json' &&
        ((name.startsWith('animations/') || name.startsWith('a/')) && name.endsWith('.json'))
      ) {
        targetEntry = entry;
        break;
      }
    }
  }
  if (!targetEntry) {
    for (const [name, entry] of entries.entries()) {
      if (name !== 'manifest.json' && name.endsWith('.json')) {
        targetEntry = entry;
        break;
      }
    }
  }
  if (!targetEntry) {
    throw new Error('no animation JSON found in .lottie archive');
  }
  const jsonText = await decompressEntryBytes(targetEntry, bytes, view, maxBytes);
  return JSON.parse(jsonText);
}

function hashText(s) {
  if (!s) return '';
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return `${s.length}:${h.toString(16)}`;
}

// --- the element ------------------------------------------------------------

const ElementBase = typeof HTMLElement !== 'undefined' ? HTMLElement : class {};

class AetherLottieElement extends ElementBase {
  static get observedAttributes() {
    return Object.keys(PROPS);
  }

  constructor() {
    super();
    this._anim = null;
    this._sourceKey = null;
    this._playback = null;
    this._raf = 0;
    this._lastLoops = -1;
    this._fired = false;
    this._durationMs = 0;
    this._stage = null;
  }

  connectedCallback() {
    this._load();
  }

  disconnectedCallback() {
    cancelAnimationFrame(this._raf);
    this._raf = 0;
    this._anim?.destroy();
    this._anim = null;
    this._sourceKey = null;
  }

  attributeChangedCallback(name) {
    if (!this.isConnected) return;
    if (SOURCE_PROPS.has(PROPS[name])) {
      this._load();
    } else {
      this._tick();
    }
  }

  _prop(name) {
    for (const [attr, prop] of Object.entries(PROPS)) {
      if (prop === name && this.hasAttribute(attr)) return this.getAttribute(attr);
    }
    return null;
  }

  _dispatch(trigger, event) {
    const hash = this.getAttribute(`ae-on-${trigger}`);
    const aether = window.Aether;
    if (hash && aether && typeof aether.executeAction === 'function') {
      aether.executeAction(hash, this, {type: trigger, ...event});
    }
  }

  _trusted() {
    const aether = window.Aether;
    return typeof aether?.isCurrentRouteTrusted === 'function'
      ? aether.isCurrentRouteTrusted()
      : false;
  }

  _isNetworkUrlAllowed(rawUrl) {
    const trimmed = String(rawUrl || '').trim();
    if (!trimmed) return false;
    if ((trimmed.startsWith('/') && !trimmed.startsWith('//')) || trimmed.startsWith('data:')) {
      return true;
    }
    const spec =
      this.getAttribute('data-ae-capabilities') ?? (this._trusted() ? 'all' : 'network:https');
    let network = false;
    let schemes = new Set(['https']);
    let origins = null;
    for (const raw of spec.trim().split(/\s+/)) {
      if (!raw) continue;
      const neg = raw.length > 1 && raw.startsWith('-');
      const tok = neg ? raw.slice(1) : raw;
      const [head, originPart] = tok.split('@');
      const [nameRaw, schemePart] = head.toLowerCase().split(':');
      const name = nameRaw.replace(/-/g, '_');
      if (name === 'none' && !neg) {
        network = false;
      } else if (name === 'all' || name === '*') {
        network = !neg;
        schemes = new Set(['https', 'http']);
        origins = null;
      } else if (name === 'network') {
        network = !neg;
        if (!neg && schemePart) {
          schemes = new Set(schemePart.split(',').map((s) => s.trim()).filter(Boolean));
        }
        if (!neg && originPart) {
          origins = new Set(originPart.split(',').map((o) => o.trim()).filter(Boolean));
        }
      }
    }
    if (!network) return false;
    try {
      const parsed = new URL(trimmed, window.location?.href || 'https://aether.invalid/');
      const scheme = parsed.protocol.replace(/:$/, '').toLowerCase();
      if (!schemes.has(scheme)) return false;
      if (origins && origins.size > 0 && !origins.has(parsed.origin.toLowerCase())) return false;
      return true;
    } catch (_) {
      return false;
    }
  }

  async _sourceData() {
    const src = this._prop('src');
    if (src) {
      if (src.length > MAX_LOTTIE_BYTES) throw new Error('payload too large');
      return JSON.parse(src);
    }
    let url = this._prop('url') || this._prop('resource');
    if (!url) throw new Error('no source');
    if (!this._isNetworkUrlAllowed(url)) {
      throw new Error('network capability denied for URL');
    }
    const res = await fetch(url, {credentials: 'same-origin'});
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    if (typeof res.arrayBuffer === 'function') {
      const buf = await res.arrayBuffer();
      if (buf.byteLength > MAX_LOTTIE_BYTES) throw new Error('payload too large');
      const bytes = new Uint8Array(buf);
      if (isZipArchive(bytes) || url.split('?')[0].toLowerCase().endsWith('.lottie')) {
        return extractDotLottieJson(bytes, MAX_LOTTIE_BYTES);
      }
      const text = new TextDecoder().decode(bytes);
      if (text.length > MAX_LOTTIE_BYTES) throw new Error('payload too large');
      return JSON.parse(text);
    }
    const text = await res.text();
    if (text.length > MAX_LOTTIE_BYTES) throw new Error('payload too large');
    return JSON.parse(text);
  }

  async _load() {
    const key = [
      hashText(this._prop('src')),
      this._prop('url'),
      this._prop('resource'),
      this._prop('valueOverrides'),
    ].join('|');
    if (key === this._sourceKey) return;
    this._sourceKey = key;
    cancelAnimationFrame(this._raf);
    this._anim?.destroy();
    this._anim = null;
    this._showFallback(true);
    try {
      const [lottie, data, playback] = await Promise.all([
        loadPlayer(),
        this._sourceData(),
        aetherPlayback(),
      ]);
      if (key !== this._sourceKey) return;
      let overrides = null;
      try {
        overrides = JSON.parse(this._prop('valueOverrides') || 'null');
      } catch (e) {}
      applyValueOverrides(data, overrides);
      // Expressions stay off: the light build has no expression engine.
      this._stage = this._stage || this._createStage();
      const mode = this._prop('contentMode');
      this._anim = lottie.loadAnimation({
        container: this._stage,
        renderer: 'svg',
        loop: false,
        autoplay: false,
        animationData: data,
        rendererSettings: {
          preserveAspectRatio:
            mode === 'fill' ? 'xMidYMid slice' : mode === 'stretch' ? 'none' : 'xMidYMid meet',
        },
      });
      const fr = this._anim.frameRate || data.fr || 30;
      this._startFrame = Number(data.ip ?? this._anim.firstFrame ?? 0) || 0;
      this._frameSpan = Math.max(
        0,
        Number(this._anim.totalFrames || Number(data.op ?? 0) - this._startFrame) || 0,
      );
      this._durationMs = (this._anim.totalFrames / fr) * 1000;
      this._playback = new playback.Playback();
      this._lastLoops = -1;
      this._fired = false;
      this._showFallback(false);
      this._dispatch('load', {});
      this._tick();
    } catch (e) {
      if (key !== this._sourceKey) return;
      this._dispatch('load-error', {message: String(e?.message || e)});
    }
  }

  _createStage() {
    const stage = document.createElement('div');
    stage.style.cssText = 'width:100%;height:100%';
    stage.setAttribute('aria-hidden', 'true');
    this.appendChild(stage);
    return stage;
  }

  /** Children other than the player stage are the `fallback` (poster). */
  _showFallback(show) {
    for (const child of Array.from(this.children)) {
      if (child === this._stage) {
        child.style.display = show ? 'none' : '';
      } else {
        child.style.display = show ? '' : 'none';
      }
    }
  }

  _tick() {
    if (!this._anim || !this._playback) return;
    cancelAnimationFrame(this._raf);
    this._raf = 0;
    const normFrame = (f) => {
      if (f === null) return null;
      return this._frameSpan > 0
        ? Math.min(1, Math.max(0, (f - (this._startFrame || 0)) / this._frameSpan))
        : 0;
    };
    const step = (ts) => {
      const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
      const state = window.Aether.playback.parsePlaybackState(this._prop('playbackState'));
      const frame = this._playback.advance({
        tMs: ts,
        durationMs: this._durationMs,
        progress: num(this._prop('progress')) ?? normFrame(num(this._prop('frame'))),
        progressStart:
          num(this._prop('progressStart')) ?? normFrame(num(this._prop('frameStart'))) ?? 0,
        progressEnd: num(this._prop('progressEnd')) ?? normFrame(num(this._prop('frameEnd'))) ?? 1,
        speed: num(this._prop('playbackSpeed')) ?? 1,
        state: reduced && state === 'playing' ? 'paused' : state,
        looping: bool(this._prop('loop')),
      });
      const rtl = getComputedStyle(this).direction === 'rtl';
      this._stage.style.transform = rtl && bool(this._prop('flipForRtl')) ? 'scaleX(-1)' : '';
      this._anim.goToAndStop(frame.progress * Math.max(0, this._anim.totalFrames - 1), true);
      const loopEnded = this._lastLoops >= 0 && frame.loops !== this._lastLoops && !frame.stopped;
      this._lastLoops = frame.loops;
      const completedEdge = frame.completed && !this._fired;
      if (!frame.completed) this._fired = false;
      if (completedEdge || loopEnded) {
        if (frame.completed) this._fired = true;
        this._dispatch('animation-complete', {progress: frame.progress, playing: frame.playing});
      }
      this._raf = frame.playing ? requestAnimationFrame(step) : 0;
    };
    this._raf = requestAnimationFrame(step);
  }
}

if (typeof customElements !== 'undefined' && !customElements.get('aether-lottie')) {
  customElements.define('aether-lottie', AetherLottieElement);
}
