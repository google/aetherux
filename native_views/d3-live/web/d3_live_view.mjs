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
 * `@aether/d3-live` on the web (`<ae-d3-live>`).
 *
 * Executes D3 v7 chart scripts inside an isolated `sandbox="allow-scripts"`
 * iframe (`./d3-live-sandbox.html`) with `connect-src 'none'`, keeping the host
 * page's strict `script-src 'self'` CSP intact and isolating untrusted routes
 * inside an opaque-origin null sandbox. Sanitizes returned `<svg>` DOM before
 * mounting into Shadow DOM.
 *
 * Interaction matches standalone `<d3-live>` through the shared, engine-free
 * `d3-live-interaction.min.mjs`: mark and edge clicks (`from` / `to`), hover,
 * selection with outline-following rings, keyboard navigation with ARIA
 * announcements, zoom, 1D/2D brush, drag, transitions and timers, `pan-zoom`
 * and `streaming`.
 */

import {
  announcement,
  applySelection,
  brushSelection,
  clientToChart,
  createLiveRegion,
  createRingLayer,
  darkTokenCss,
  focusOrder,
  isInteractive,
  nextFocusIndex,
  OVERLAY_CSS,
  parseIdList,
  parseViewBox,
  pickDetail,
  renderRings,
  requiredChunks,
  zoomViewBox,
} from '../d3-live-interaction.min.mjs';

const OBSERVED_ATTRS = [
  'code',
  'data',
  'state',
  'width',
  'height',
  'theme',
  'sandbox',
  'data-ae-capabilities',
  'selected-marks',
  'streaming',
];

const DRAG_THRESHOLD_PX = 3;

/** A boolean attribute: present and not `"false"` (the SSR template always writes a value). */
function flag(el, name) {
  const v = el.getAttribute(name);
  return v !== null && v !== 'false';
}

export function sanitizeSvgTree(root) {
  const blockedTags = new Set(['script', 'foreignobject', 'iframe', 'object', 'embed']);
  const walk = (el) => {
    for (const attr of Array.from(el.attributes || [])) {
      const name = attr.name.toLowerCase();
      if (name.startsWith('on') || name === 'href' || name === 'xlink:href') {
        el.removeAttribute(attr.name);
      }
    }
    for (const child of Array.from(el.children || [])) {
      if (blockedTags.has(child.tagName.toLowerCase())) {
        child.remove();
      } else {
        walk(child);
      }
    }
  };
  walk(root);
  return root;
}

export function hasScriptsCapability(capSpec) {
  const tokens = String(capSpec || '')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  return tokens.includes('all') || tokens.includes('scripts');
}

export function isUntrustedCapabilitySpec(capSpec) {
  const tokens = String(capSpec || '')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  return !tokens.includes('all');
}

function randomNonce() {
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && crypto.getRandomValues) {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i++) bytes[i] = (Math.random() * 256) | 0;
  }
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

let sharedSandboxPromise = null;
let nextReqId = 1;
const pendingRequests = new Map();
const chunkSourceCache = new Map();

function fetchChunkSource(chunkId) {
  let promise = chunkSourceCache.get(chunkId);
  if (!promise) {
    const chunkUrl = new URL(`../d3-live-chunk-${chunkId}.min.js`, import.meta.url).href;
    promise = fetch(chunkUrl)
      .then((r) => {
        if (!r.ok) {
          throw new Error(`Failed to load D3-Live chunk "${chunkId}": HTTP ${r.status}`);
        }
        return r.text();
      })
      .catch((err) => {
        chunkSourceCache.delete(chunkId);
        throw err;
      });
    chunkSourceCache.set(chunkId, promise);
  }
  return promise;
}

function getSandboxClient() {
  if (sharedSandboxPromise) return sharedSandboxPromise;
  sharedSandboxPromise = new Promise((resolve, reject) => {
    const engineUrl = new URL('../d3-live-engine.min.js', import.meta.url).href;
    const frameUrl = new URL('./d3-live-sandbox.html', import.meta.url).href;
    const nonce = randomNonce();
    const sandboxLoadedChunks = new Set();
    const inflightSandboxChunks = new Map();

    const iframe = document.createElement('iframe');
    iframe.setAttribute('sandbox', 'allow-scripts');
    iframe.setAttribute('aria-hidden', 'true');
    iframe.tabIndex = -1;
    iframe.style.cssText = 'display:none;width:0;height:0;border:0;position:absolute;';

    let frameLoaded = false;
    let engineSource = null;
    let initialized = false;

    const tryInit = () => {
      if (!frameLoaded || engineSource === null || initialized || !iframe.contentWindow) return;
      initialized = true;
      iframe.contentWindow.postMessage({type: 'D3_INIT', nonce, engineSource}, '*');
    };

    const sendRpc = (type, fields) =>
      new Promise((res, rej) => {
        if (!iframe.contentWindow) {
          rej(new Error('D3-Live sandbox detached'));
          return;
        }
        const reqId = nextReqId++;
        pendingRequests.set(reqId, {res, rej});
        iframe.contentWindow.postMessage(Object.assign({type, nonce, reqId}, fields), '*');
      });

    const ensureChunks = async (code) => {
      const missing = requiredChunks(String(code || '')).filter(
        (id) => !sandboxLoadedChunks.has(id),
      );
      if (missing.length === 0) return;
      const waitFor = [];
      const toFetch = [];
      for (const id of missing) {
        const existing = inflightSandboxChunks.get(id);
        if (existing) {
          waitFor.push(existing);
        } else {
          toFetch.push(id);
        }
      }
      if (toFetch.length > 0) {
        const batch = (async () => {
          const sources = await Promise.all(toFetch.map((id) => fetchChunkSource(id)));
          const chunks = toFetch.map((id, i) => ({id, source: sources[i]}));
          await sendRpc('D3_LOAD_CHUNKS', {chunks});
          for (const id of toFetch) sandboxLoadedChunks.add(id);
        })().finally(() => {
          for (const id of toFetch) inflightSandboxChunks.delete(id);
        });
        for (const id of toFetch) inflightSandboxChunks.set(id, batch);
        waitFor.push(batch);
      }
      if (waitFor.length > 0) await Promise.all(waitFor);
    };

    const onMessage = (ev) => {
      if (ev.source !== iframe.contentWindow) return;
      const msg = ev.data;
      if (!msg || typeof msg !== 'object') return;
      if (msg.type === 'D3_SANDBOX_LOADED') {
        frameLoaded = true;
        tryInit();
        return;
      }
      if (msg.nonce !== nonce) return;
      if (msg.type === 'D3_READY') {
        resolve({
          compile: async (request) => {
            await ensureChunks(request && request.code);
            return sendRpc('D3_COMPILE', {request});
          },
          validate: async (request) => {
            await ensureChunks(request && request.code);
            return sendRpc('D3_VALIDATE', {request});
          },
          dispatch: (sceneId, event) => sendRpc('D3_DISPATCH', {sceneId, event}),
          step: (sceneId, dtMs) => sendRpc('D3_STEP', {sceneId, dtMs}),
          drop: (sceneId) => sendRpc('D3_DROP', {sceneId}),
        });
        return;
      }
      if (msg.type === 'D3_INIT_ERROR') {
        window.removeEventListener('message', onMessage);
        iframe.remove();
        sharedSandboxPromise = null;
        reject(new Error(msg.message || 'D3-Live sandbox init failed'));
        return;
      }
      if (msg.type === 'D3_RESULT' || msg.type === 'D3_ERROR') {
        const entry = pendingRequests.get(msg.reqId);
        if (!entry) return;
        pendingRequests.delete(msg.reqId);
        if (msg.type === 'D3_RESULT') {
          entry.res(msg.payload);
        } else {
          entry.rej(new Error(msg.message || 'D3-Live sandbox error'));
        }
      }
    };

    window.addEventListener('message', onMessage);
    iframe.addEventListener('load', () => {
      frameLoaded = true;
      tryInit();
    });
    iframe.src = frameUrl;
    document.body.appendChild(iframe);

    fetch(engineUrl)
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.text();
      })
      .then((txt) => {
        engineSource = txt;
        tryInit();
      })
      .catch((err) => {
        window.removeEventListener('message', onMessage);
        iframe.remove();
        sharedSandboxPromise = null;
        reject(err);
      });
  });
  return sharedSandboxPromise;
}

function parseJsonAttr(raw, fallback) {
  if (!raw) return fallback;
  try {
    return JSON.parse(raw);
  } catch (_err) {
    return fallback;
  }
}

let nextElementSeq = 1;

const ElementBase = typeof HTMLElement !== 'undefined' ? HTMLElement : class {};

const STYLE = [
  ':host { display: block; position: relative; overflow: hidden; color: var(--chart-text, #18181b); }',
  `:host([theme="dark"]) { ${darkTokenCss()} }`,
  `@media (prefers-color-scheme: dark) { :host(:not([theme])), :host([theme="auto"]) { ${darkTokenCss()} } }`,
  ':host(:focus-visible) { outline: 2px solid var(--chart-focus-ring, #2563eb); outline-offset: 2px; }',
  '.wrap { position: relative; width: 100%; overflow: hidden; background: var(--chart-bg, transparent); }',
  '.stage svg { display: block; max-width: 100%; height: auto; }',
  '.tip {',
  '  position: absolute; pointer-events: none; padding: 4px 8px; border-radius: 6px;',
  '  font: 11px/1.35 system-ui, sans-serif; background: rgba(24, 24, 27, 0.92);',
  '  color: #fafafa; border: 1px solid rgba(255, 255, 255, 0.14); opacity: 0;',
  '  transition: opacity 80ms linear; max-width: 220px; white-space: pre-wrap;',
  '}',
  OVERLAY_CSS,
].join('\n');

class AetherD3LiveElement extends ElementBase {
  static get observedAttributes() {
    return OBSERVED_ATTRS;
  }

  constructor() {
    super();
    this._sceneId = `ae_d3_${nextElementSeq++}`;
    this._renderSeq = 0;
    this._rafId = 0;
    this._lastTick = 0;
    this._connected = false;
    this._payload = null;
    this._selected = [];
    this._focusedId = null;
    this._hoveredId = null;
    this._gesture = null;
    this._suppressClick = false;
    this._home = null;
    this._view = null;
    this._moveInFlight = false;
    this._pendingMove = null;
    this._streamTimer = 0;
    if (typeof this.attachShadow === 'function') {
      this._shadow = this.attachShadow({mode: 'open'});
      const styleEl = document.createElement('style');
      styleEl.textContent = STYLE;
      const wrapEl = document.createElement('div');
      wrapEl.className = 'wrap';
      wrapEl.setAttribute('part', 'container');
      const stageEl = document.createElement('div');
      stageEl.className = 'stage';
      stageEl.setAttribute('role', 'img');
      stageEl.appendChild(document.createElement('slot'));
      const ringEl = createRingLayer(document);
      const tipEl = document.createElement('div');
      tipEl.className = 'tip';
      tipEl.setAttribute('part', 'tooltip');
      const liveEl = createLiveRegion(document);
      wrapEl.append(stageEl, ringEl, tipEl, liveEl);
      this._shadow.append(styleEl, wrapEl);
      this._wrapEl = wrapEl;
      this._stageEl = stageEl;
      this._ringEl = ringEl;
      this._tipEl = tipEl;
      this._liveEl = liveEl;
      this._bindInteractions(wrapEl);
    }
  }

  connectedCallback() {
    this._connected = true;
    if (!this.hasAttribute('tabindex')) this.tabIndex = 0;
    this._selected = parseIdList(this.getAttribute('selected-marks'));
    this._scheduleCompile();
  }

  disconnectedCallback() {
    this._connected = false;
    if (this._rafId) {
      cancelAnimationFrame(this._rafId);
      this._rafId = 0;
    }
    clearTimeout(this._streamTimer);
    if (sharedSandboxPromise) {
      sharedSandboxPromise.then((c) => c.drop(this._sceneId)).catch(() => {});
    }
  }

  attributeChangedCallback(name) {
    if (name === 'selected-marks') {
      this._selected = parseIdList(this.getAttribute('selected-marks'));
      this._updateRings();
      return;
    }
    if (!this._connected) return;
    if (flag(this, 'streaming') && name === 'code') {
      clearTimeout(this._streamTimer);
      this._streamTimer = setTimeout(() => this._scheduleCompile(), 60);
      return;
    }
    this._scheduleCompile();
  }

  /** The current scene's hit targets. */
  get picks() {
    return (this._payload && this._payload.picks) || [];
  }

  /** Selected hit ids. */
  get selectedMarks() {
    return this._selected.slice();
  }

  set selectedMarks(ids) {
    this.setSelection(ids, {mode: 'replace', source: 'api', silent: true});
  }

  /** Changes the selection and fires `ae-on-select` (unless `silent`). */
  setSelection(ids, opts = {}) {
    const list = typeof ids === 'string' ? parseIdList(ids) : Array.from(ids || [], String);
    const next = applySelection(this._selected, list, opts.mode || 'replace');
    const changed = next.length !== this._selected.length || next.some((id, i) => id !== this._selected[i]);
    this._selected = next;
    this._updateRings();
    if (changed && !opts.silent) {
      const primary = next.length ? this.picks.find((p) => p.id === next[next.length - 1]) : null;
      this._fireAetherEvent('ae-on-select', {
        ids: JSON.stringify(next),
        primaryId: primary ? primary.id : '',
        source: opts.source || 'api',
      });
      if (primary && this._liveEl) this._liveEl.textContent = announcement(primary, true);
    }
    return next.slice();
  }

  /** Compiles `code` in the sandbox without touching the shown chart. */
  async validateCode(code, data) {
    const client = await getSandboxClient();
    const req = Object.assign(this._request(), {code});
    if (data !== undefined) req.data = data;
    return client.validate(req);
  }

  resetView() {
    if (this._home) this._setView(this._home);
  }

  _fireAetherEvent(attrName, detail) {
    const actionId = this.getAttribute(attrName);
    if (actionId && typeof window !== 'undefined' && window.__aetherDispatch) {
      window.__aetherDispatch(this, actionId, detail);
    }
    this.dispatchEvent(new CustomEvent(attrName.replace(/^ae-on-/, ''), {detail, bubbles: true}));
  }

  _edgeHits() {
    return Boolean(this.getAttribute('ae-on-edge-click'));
  }

  _selectable() {
    return (
      flag(this, 'selectable') ||
      flag(this, 'multi-select') ||
      Boolean(this.getAttribute('ae-on-select'))
    );
  }

  _behavior(kind) {
    return ((this._payload && this._payload.behaviors) || []).find((b) => b.kind === kind);
  }

  _chartSvg() {
    return this._stageEl ? this._stageEl.querySelector('svg') : null;
  }

  _chartPoint(ev) {
    const svg = this._chartSvg();
    if (!svg) return null;
    const p = this._payload || {};
    const vb = parseViewBox(svg.getAttribute('viewBox')) || [0, 0, p.width || 1, p.height || 1];
    return clientToChart(ev.clientX, ev.clientY, svg.getBoundingClientRect(), vb);
  }

  _svgScale() {
    const svg = this._chartSvg();
    const vb = svg && parseViewBox(svg.getAttribute('viewBox'));
    if (!svg || !vb) return 1;
    const r = svg.getBoundingClientRect();
    return Math.min(r.width / vb[2], r.height / vb[3]) || 1;
  }

  _updateRings() {
    if (!this._ringEl || !this._wrapEl) return;
    renderRings(this._ringEl, this._chartSvg(), this._wrapEl, this.picks, this._selected, this._focusedId);
  }

  _setView(view) {
    this._view = view;
    const svg = this._chartSvg();
    if (svg) svg.setAttribute('viewBox', view.join(' '));
    this._updateRings();
  }

  _target(hit) {
    return hit && isInteractive(hit, this._edgeHits()) ? hit : null;
  }

  _pickPayload(hit) {
    const d = pickDetail(hit);
    return {
      id: d.id,
      kind: d.kind,
      label: d.label,
      tooltip: d.tooltip,
      datum: d.datum !== undefined ? JSON.stringify(d.datum) : '',
      from: d.from,
      to: d.to,
    };
  }

  _activate(hit, toggle, source) {
    const edge = hit.kind === 'edge' && this._edgeHits();
    this._fireAetherEvent(edge ? 'ae-on-edge-click' : 'ae-on-mark-click', this._pickPayload(hit));
    if (this._selectable()) {
      const multi = flag(this, 'multi-select');
      this.setSelection([hit.id], {mode: multi && toggle ? 'toggle' : 'replace', source});
    }
  }

  _setFocus(id) {
    this._focusedId = id;
    this._updateRings();
    const p = id === null ? null : this.picks.find((x) => x.id === id);
    if (p && this._liveEl) this._liveEl.textContent = announcement(p, this._selected.includes(p.id));
  }

  _updateHover(hit) {
    const id = hit ? hit.id : null;
    if (id === this._hoveredId) return;
    this._hoveredId = id;
    if (this._stageEl) this._stageEl.style.cursor = hit ? 'pointer' : '';
    this._fireAetherEvent(
      'ae-on-mark-hover',
      hit ? this._pickPayload(hit) : {id: '', kind: '', label: '', tooltip: '', from: '', to: ''},
    );
  }

  async _send(event) {
    if (!this._payload) return null;
    try {
      const client = await getSandboxClient();
      const next = await client.dispatch(this._sceneId, event);
      if (next.mutated || (next.emitted && next.emitted.length)) {
        this._applyPayload(next, false);
      } else {
        this._payload = Object.assign({}, this._payload, {
          picks: next.picks,
          behaviors: next.behaviors,
          tweens: next.tweens,
          hasTimers: next.hasTimers,
        });
      }
      this._maybeAnimate();
      return next;
    } catch (_e) {
      return null;
    }
  }

  _fireZoom() {
    const z = this._behavior('zoom');
    const t = z && z.zoomTransform;
    if (t) this._fireAetherEvent('ae-on-zoom', {k: t.k, x: t.x, y: t.y});
  }

  _maybeAnimate() {
    const p = this._payload;
    if (!p || this._rafId || typeof requestAnimationFrame !== 'function') return;
    if (!((p.tweens && p.tweens.length) || p.hasTimers)) return;
    this._lastTick = performance.now();
    const tick = async (now) => {
      const dt = Math.min(50, Math.max(1, now - this._lastTick));
      this._lastTick = now;
      try {
        const client = await getSandboxClient();
        const next = await client.step(this._sceneId, dt);
        if (!this._connected) {
          this._rafId = 0;
          return;
        }
        if (next.mutated || (next.emitted && next.emitted.length)) this._applyPayload(next, false);
        this._payload = Object.assign({}, this._payload, {tweens: next.tweens, hasTimers: next.hasTimers});
        const busy = (next.tweens && next.tweens.length) || next.hasTimers;
        this._rafId = busy ? requestAnimationFrame(tick) : 0;
      } catch (_e) {
        this._rafId = 0;
      }
    };
    this._rafId = requestAnimationFrame(tick);
  }

  _bindInteractions(wrap) {
    wrap.addEventListener('click', async (ev) => {
      if (this._suppressClick) {
        this._suppressClick = false;
        return;
      }
      const pt = this._chartPoint(ev);
      if (!pt) return;
      const next = await this._send({type: 'click', x: pt.x, y: pt.y});
      const hit = next && this._target(next.hit);
      if (hit) {
        this._focusedId = hit.id;
        this._activate(hit, ev.shiftKey || ev.metaKey || ev.ctrlKey, 'pointer');
        this._updateRings();
      } else if (this._selectable() && this._selected.length) {
        this.setSelection([], {mode: 'clear', source: 'pointer'});
      }
    });

    wrap.addEventListener('pointerdown', (ev) => {
      if (ev.button !== 0 || !this._payload) return;
      const pt = this._chartPoint(ev);
      if (!pt) return;
      const brush = this._behavior('brush');
      if (this._behavior('drag') && this._hoveredId) {
        const p = this.picks.find((x) => x.id === this._hoveredId);
        this._gesture = {kind: 'drag', targetId: p ? p.nodeId : null, last: pt, moved: false};
      } else if (brush) {
        this._gesture = {kind: 'brush', axis: brush.brushAxis, start: pt, moved: false};
      } else if (this._behavior('zoom')) {
        this._gesture = {kind: 'zoom-pan', last: {x: ev.clientX, y: ev.clientY}, scale: this._svgScale(), moved: false};
      } else if (flag(this, 'pan-zoom') && (this._view || this._home)) {
        this._gesture = {kind: 'view-pan', start: {x: ev.clientX, y: ev.clientY}, view: this._view || this._home, moved: false};
      } else {
        return;
      }
      if (wrap.setPointerCapture) wrap.setPointerCapture(ev.pointerId);
    });

    wrap.addEventListener('pointermove', (ev) => {
      const g = this._gesture;
      if (g) {
        this._continueGesture(g, ev);
        return;
      }
      const pt = this._chartPoint(ev);
      if (!pt) return;
      this._pendingMove = pt;
      if (this._moveInFlight) return;
      const flush = async () => {
        const p = this._pendingMove;
        this._pendingMove = null;
        if (!p) return;
        this._moveInFlight = true;
        const next = await this._send({type: 'pointermove', x: p.x, y: p.y});
        this._moveInFlight = false;
        if (next) this._updateHover(this._target(next.hit));
        if (this._pendingMove) flush();
      };
      flush();
    });

    const end = (ev) => {
      const g = this._gesture;
      if (!g) return;
      this._gesture = null;
      if (wrap.releasePointerCapture) wrap.releasePointerCapture(ev.pointerId);
      if (g.kind === 'drag' && g.moved) {
        const pt = this._chartPoint(ev) || g.last;
        this._send({type: 'dragend', x: pt.x, y: pt.y, targetId: g.targetId || undefined});
      }
      if (g.moved) this._suppressClick = true;
    };
    wrap.addEventListener('pointerup', end);
    wrap.addEventListener('pointercancel', end);

    wrap.addEventListener('pointerleave', () => {
      if (this._gesture) return;
      if (this._hoveredId !== null) {
        const p = this.picks.find((x) => x.id === this._hoveredId);
        if (p) this._send({type: 'pointerleave', targetId: p.nodeId});
      }
      this._updateHover(null);
    });

    wrap.addEventListener(
      'wheel',
      async (ev) => {
        const pt = this._chartPoint(ev);
        if (!pt) return;
        if (this._behavior('zoom')) {
          ev.preventDefault();
          const next = await this._send({type: 'zoom', cx: pt.x, cy: pt.y, dk: Math.exp(-ev.deltaY / 300)});
          if (next) this._fireZoom();
        } else if (flag(this, 'pan-zoom') && this._home) {
          ev.preventDefault();
          this._setView(zoomViewBox(this._view || this._home, this._home, Math.exp(-ev.deltaY / 300), pt.x, pt.y));
        }
      },
      {passive: false},
    );

    this.addEventListener('keydown', (ev) => this._onKey(ev));
  }

  async _continueGesture(g, ev) {
    if (g.kind === 'view-pan') {
      const s = this._svgScale();
      const dx = (ev.clientX - g.start.x) / s;
      const dy = (ev.clientY - g.start.y) / s;
      if (Math.abs(dx) + Math.abs(dy) > DRAG_THRESHOLD_PX / s) g.moved = true;
      this._setView([g.view[0] - dx, g.view[1] - dy, g.view[2], g.view[3]]);
      return;
    }
    if (g.kind === 'zoom-pan') {
      const dx = ev.clientX - g.last.x;
      const dy = ev.clientY - g.last.y;
      if (!g.moved && Math.abs(dx) + Math.abs(dy) < DRAG_THRESHOLD_PX) return;
      g.moved = true;
      g.last = {x: ev.clientX, y: ev.clientY};
      const next = await this._send({type: 'zoom', dk: 1, dx: dx / g.scale, dy: dy / g.scale});
      if (next) this._fireZoom();
      return;
    }
    const pt = this._chartPoint(ev);
    if (!pt) return;
    if (g.kind === 'brush') {
      if (!g.moved && Math.abs(pt.x - g.start.x) + Math.abs(pt.y - g.start.y) < DRAG_THRESHOLD_PX) return;
      g.moved = true;
      const selection = brushSelection(g.axis, g.start, pt);
      const next = await this._send({type: 'brush', selection});
      if (next) this._fireAetherEvent('ae-on-brush', {selection: JSON.stringify(selection)});
      return;
    }
    const dx = pt.x - g.last.x;
    const dy = pt.y - g.last.y;
    const target = g.targetId || undefined;
    if (!g.moved) {
      if (Math.abs(dx) + Math.abs(dy) < DRAG_THRESHOLD_PX) return;
      g.moved = true;
      await this._send({type: 'dragstart', x: g.last.x, y: g.last.y, targetId: target});
    }
    g.last = pt;
    this._send({type: 'drag', x: pt.x, y: pt.y, dx, dy, targetId: target});
  }

  async _onKey(ev) {
    const order = focusOrder(this.picks, this._edgeHits());
    const cur = this._focusedId === null ? -1 : order.findIndex((p) => p.id === this._focusedId);
    const next = nextFocusIndex(order.length, cur, ev.key);
    if (next !== null) {
      this._setFocus(order[next].id);
      ev.preventDefault();
      return;
    }
    if ((ev.key === 'Enter' || ev.key === ' ') && cur >= 0) {
      ev.preventDefault();
      const p = order[cur];
      await this._send({type: 'click', targetId: p.nodeId});
      this._activate(p, ev.shiftKey, 'keyboard');
    } else if (ev.key === 'Escape') {
      this._setFocus(null);
      if (this._selectable() && this._selected.length) this.setSelection([], {mode: 'clear', source: 'keyboard'});
    } else if (ev.key === '0' && (flag(this, 'pan-zoom') || this._behavior('zoom'))) {
      this.resetView();
      if (this._behavior('zoom')) {
        const r = await this._send({type: 'zoom', k: 1, x: 0, y: 0});
        if (r) this._fireZoom();
      }
    }
  }

  _applyPayload(payload, fresh) {
    if (!payload) return;
    const streaming = flag(this, 'streaming');
    for (const d of payload.diagnostics || []) {
      if (d.severity === 'error' && !streaming) {
        this._fireAetherEvent('ae-on-error', {
          code: d.code || 'DL102',
          message: d.message || '',
          hint: d.hint || '',
        });
      }
    }
    for (const e of payload.emitted || []) {
      this._fireAetherEvent('ae-on-emit', {
        name: String(e.name || ''),
        payload: JSON.stringify(e.payload ?? null),
      });
    }
    if (!payload.ok || !payload.svg || !this._stageEl) return;

    const parser = new DOMParser();
    const parsed = parser.parseFromString(payload.svg, 'image/svg+xml');
    const svgEl = parsed.documentElement;
    if (!svgEl || svgEl.tagName.toLowerCase() !== 'svg') return;
    sanitizeSvgTree(svgEl);
    this._payload = payload;
    this._stageEl.replaceChildren(svgEl);
    const vb = parseViewBox(svgEl.getAttribute('viewBox'));
    if (fresh || !this._home) {
      this._home = vb;
      if (fresh) this._view = null;
    }
    if (this._view) svgEl.setAttribute('viewBox', this._view.join(' '));
    const n = (payload.picks || []).length;
    this._stageEl.setAttribute(
      'aria-label',
      this.getAttribute('aria-label') ||
        (n ? `D3 chart, ${n} interactive ${n === 1 ? 'mark' : 'marks'}` : 'D3 chart'),
    );

    if (this._tipEl) {
      const tip = payload.tooltip;
      if (tip && tip.visible && tip.text) {
        this._tipEl.textContent = tip.text;
        this._tipEl.style.left = `${Math.max(4, Math.min((payload.width || 640) - 140, tip.x || 0))}px`;
        this._tipEl.style.top = `${Math.max(4, Math.min((payload.height || 400) - 32, tip.y || 0))}px`;
        this._tipEl.style.opacity = '1';
      } else {
        this._tipEl.style.opacity = '0';
      }
    }
    this._updateRings();
  }

  _request() {
    const capSpec = this.getAttribute('data-ae-capabilities') || 'none';
    const rawTheme = (this.getAttribute('theme') || 'auto').trim().toLowerCase();
    return {
      sceneId: this._sceneId,
      code: this.getAttribute('code') || '',
      data: parseJsonAttr(this.getAttribute('data'), []),
      state: parseJsonAttr(this.getAttribute('state'), {}),
      width: Number(this.getAttribute('width')) || 640,
      height: Number(this.getAttribute('height')) || 400,
      // `auto` draws with `--chart-*` tokens so the page's dark mode applies without a redraw.
      theme: rawTheme === 'light' || rawTheme === 'dark' ? rawTheme : 'css-vars',
      trusted: !isUntrustedCapabilitySpec(capSpec),
    };
  }

  _scheduleCompile() {
    const seq = ++this._renderSeq;
    const capSpec = this.getAttribute('data-ae-capabilities') || 'none';
    const req = this._request();
    if (!req.code.trim() || !hasScriptsCapability(capSpec)) {
      return;
    }
    getSandboxClient()
      .then((client) => client.compile(req))
      .then((payload) => {
        if (seq !== this._renderSeq || !this._connected) return;
        this._applyPayload(payload, true);
        this._maybeAnimate();
      })
      .catch((err) => {
        if (seq !== this._renderSeq || !this._connected) return;
        this._fireAetherEvent('ae-on-error', {
          code: 'DL100',
          message: String((err && err.message) || err),
          hint: '',
        });
      });
  }
}

if (typeof customElements !== 'undefined' && !customElements.get('ae-d3-live')) {
  customElements.define('ae-d3-live', AetherD3LiveElement);
}
