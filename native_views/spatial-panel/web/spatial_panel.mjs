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
 * `@aether/spatial-panel` on the web: `<aether-spatial-panel>`.
 *
 * Contract 4 container native view (`"children": true`). When its target
 * `<ae-three-live>` / `<three-live>` is running an active WebXR session or
 * desktop `xr-simulator` and exposes `mountSpatialPanel()`, this element
 * projects its live `[data-ae-nv-children="true"]` subtree directly into 3D
 * stereo space. Otherwise it renders the exact same live Aether children in
 * the requested 2D progressive fallback mode (`bottom-sheet`, `top-bar`,
 * `floating`, `projected`, `inline`, or `hidden`).
 */

const MIN_DIM_METERS = 0.05;
const MAX_DIM_METERS = 4.0;
const DEG_TO_RAD = Math.PI / 180;

const VALID_ANCHORS = new Set(['head', 'world', 'node', 'slot']);
const VALID_BILLBOARDS = new Set(['none', 'y', 'full', 'capsule']);
const VALID_FALLBACK_MODES = new Set([
  'bottom-sheet',
  'top-bar',
  'floating',
  'projected',
  'inline',
  'hidden',
]);

let styleInjected = false;
let autoPanelSeq = 0;

function clampFinite(raw, fallback, min, max) {
  if (raw === null || raw === undefined || raw === '') return fallback;
  const n = Number(raw);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

function parseBoolAttr(raw, fallback) {
  if (raw === null || raw === undefined || raw === '') return fallback;
  const s = String(raw).trim().toLowerCase();
  if (s === 'true' || s === '1') return true;
  if (s === 'false' || s === '0') return false;
  return fallback;
}

/** Parses a space- or comma-separated 3D vector string with finite fallback. */
export function parseSpatialVec3(raw, fallback = [0, 0, 0]) {
  if (!raw || typeof raw !== 'string') return [...fallback];
  const parts = raw.trim().split(/[\s,]+/).map(Number);
  return [
    Number.isFinite(parts[0]) ? parts[0] : fallback[0],
    Number.isFinite(parts[1]) ? parts[1] : fallback[1],
    Number.isFinite(parts[2]) ? parts[2] : fallback[2],
  ];
}

/** Builds a normalized `three-live` `SpatialPanelSpec` from element attribute values. */
export function buildSpatialPanelSpec(panelId, attrs) {
  const id = String(panelId || '').trim() || 'spatial-panel';
  const anchorKind = VALID_ANCHORS.has(attrs.anchor) ? attrs.anchor : 'head';
  const offset = parseSpatialVec3(attrs.offset, [0, 0, 0]);
  let anchor;
  if (anchorKind === 'world') {
    const rotDeg = parseSpatialVec3(attrs.rotation, [0, 0, 0]);
    anchor = {
      kind: 'world',
      position: parseSpatialVec3(attrs.position, [0, 1.4, -0.8]),
      rotation: [rotDeg[0] * DEG_TO_RAD, rotDeg[1] * DEG_TO_RAD, rotDeg[2] * DEG_TO_RAD],
    };
  } else if (anchorKind === 'node') {
    anchor = {kind: 'node', name: String(attrs.node || '').trim(), offset};
  } else if (anchorKind === 'slot') {
    anchor = {kind: 'slot', name: String(attrs.slot || '').trim(), offset};
  } else {
    anchor = {
      kind: 'head',
      distance: clampFinite(attrs.distance, 1.2, 0.25, 10.0),
      offset,
      lazy: true,
    };
  }

  return {
    id,
    anchor,
    widthMeters: clampFinite(attrs.widthMeters, 0.48, MIN_DIM_METERS, MAX_DIM_METERS),
    maxHeightMeters: clampFinite(attrs.maxHeightMeters, 0.6, MIN_DIM_METERS, MAX_DIM_METERS),
    billboard: VALID_BILLBOARDS.has(attrs.billboard) ? attrs.billboard : 'y',
    movable: parseBoolAttr(attrs.movable, false),
    dpi: Math.round(clampFinite(attrs.dpi, 1000, 100, 4096)),
  };
}

/** Clamps a projected viewport pixel point so a 2D callout stays inside the host rect. */
export function computeProjectedPosition(proj, hostRect) {
  if (!proj || !proj.visible || !Number.isFinite(proj.x) || !Number.isFinite(proj.y)) {
    return null;
  }
  const pad = 16;
  const maxX = Math.max(pad, (hostRect?.width || 0) - pad);
  const maxY = Math.max(pad, (hostRect?.height || 0) - pad);
  const x = hostRect && hostRect.width > 0 ? Math.min(maxX, Math.max(pad, proj.x)) : proj.x;
  const y = hostRect && hostRect.height > 0 ? Math.min(maxY, Math.max(pad, proj.y)) : proj.y;
  return {x, y};
}

function isSimulatorActive(el) {
  if (!el || typeof el.getAttribute !== 'function') return false;
  const raw = (el.getAttribute('xr-simulator') || '').trim().toLowerCase();
  return Boolean(raw && raw !== 'none' && raw !== 'false' && raw !== 'off');
}

function isSpatialSessionActive(threeLiveEl) {
  if (!threeLiveEl || typeof threeLiveEl.mountSpatialPanel !== 'function') return false;
  return Boolean(threeLiveEl.activeXRSession) || isSimulatorActive(threeLiveEl);
}

function ensureStyles() {
  if (styleInjected || typeof document === 'undefined' || !document.head) return;
  styleInjected = true;
  const style = document.createElement('style');
  style.setAttribute('data-ae-spatial-panel-styles', 'true');
  style.textContent = [
    'aether-spatial-panel{display:block;box-sizing:border-box;font-family:var(--font-sans,system-ui,-apple-system,sans-serif);}',
    'aether-spatial-panel[data-ae-sp-open="false"],aether-spatial-panel[data-ae-sp-mode="hidden"]{display:none !important;}',
    'aether-spatial-panel[data-ae-sp-mode="bottom-sheet"]{position:fixed;left:50%;bottom:16px;transform:translateX(-50%);width:min(440px,calc(100vw - 24px));max-height:min(55vh,520px);z-index:40;}',
    'aether-spatial-panel[data-ae-sp-mode="top-bar"]{position:fixed;left:50%;top:16px;transform:translateX(-50%);width:min(560px,calc(100vw - 24px));z-index:40;}',
    'aether-spatial-panel[data-ae-sp-mode="floating"]{position:fixed;right:16px;bottom:16px;width:min(360px,calc(100vw - 32px));max-height:min(65vh,560px);z-index:40;}',
    'aether-spatial-panel[data-ae-sp-mode="projected"]{position:fixed;left:0;top:0;width:min(320px,calc(100vw - 32px));transform:translate(-50%,-100%);z-index:40;pointer-events:auto;}',
    'aether-spatial-panel[data-ae-sp-mode="inline"]{position:relative;width:100%;}',
    'aether-spatial-panel[data-ae-sp-mode="spatial"]{position:fixed;left:-10000px;top:0;width:420px;pointer-events:none;opacity:0;}',
    'aether-spatial-panel .ae-sp-surface{background:var(--color-surface,rgba(15,23,42,0.88));color:var(--color-text,#f8fafc);border:1px solid var(--color-border,rgba(148,163,184,0.28));border-radius:16px;box-shadow:0 12px 32px rgba(2,6,23,0.42);backdrop-filter:blur(16px);-webkit-backdrop-filter:blur(16px);overflow:hidden;}',
    'aether-spatial-panel[data-ae-sp-mode="inline"] .ae-sp-surface{background:transparent;border:none;box-shadow:none;backdrop-filter:none;border-radius:0;}',
    'aether-spatial-panel .ae-sp-handle{width:36px;height:4px;border-radius:999px;background:rgba(148,163,184,0.45);margin:8px auto 2px;}',
    'aether-spatial-panel .ae-sp-header{display:flex;align-items:center;justify-content:space-between;gap:8px;padding:10px 14px 4px;}',
    'aether-spatial-panel .ae-sp-title{font-size:13px;font-weight:600;letter-spacing:0.01em;margin:0;}',
    'aether-spatial-panel .ae-sp-dismiss{appearance:none;border:none;background:rgba(148,163,184,0.16);color:inherit;width:26px;height:26px;border-radius:999px;cursor:pointer;font-size:15px;line-height:1;display:inline-flex;align-items:center;justify-content:center;}',
    'aether-spatial-panel .ae-sp-dismiss:hover{background:rgba(148,163,184,0.28);}',
    'aether-spatial-panel .ae-sp-body{padding:12px 14px 14px;overflow:auto;max-height:min(48vh,460px);}',
    'aether-spatial-panel[data-ae-sp-mode="inline"] .ae-sp-body{padding:0;overflow:visible;max-height:none;}',
  ].join('\n');
  document.head.appendChild(style);
}

const BaseHTMLElement = typeof HTMLElement !== 'undefined' ? HTMLElement : class {};

export class AetherSpatialPanelElement extends BaseHTMLElement {
  static get observedAttributes() {
    return [
      'target',
      'anchor',
      'distance',
      'offset',
      'position',
      'rotation',
      'node',
      'slot-name',
      'slot',
      'width-meters',
      'max-height-meters',
      'billboard',
      'movable',
      'dpi',
      'fallback-mode',
      'open',
      'panel-title',
      'title',
      'ae-on-dismiss',
    ];
  }

  constructor() {
    super();
    this._panelId = '';
    this._mountedMode = null;
    this._spatialHandle = null;
    this._targetWrapper = null;
    this._threeLive = null;
    this._targetObserver = null;
    this._docObserver = null;
    this._projRaf = 0;
    this._chromeBuilt = false;
    this._onXrSessionChange = () => this._sync();
    this._onXrSelectEnd = () => this._emitMoveIfChanged();
    this._lastReportedPos = null;
  }

  connectedCallback() {
    ensureStyles();
    if (!this._panelId) {
      const explicit = (this.getAttribute('id') || '').trim();
      this._panelId = explicit || `spatial-panel-${++autoPanelSeq}`;
    }
    this._ensureChrome();
    this._bindTarget();
    this._sync();
  }

  disconnectedCallback() {
    this._stopProjectionLoop();
    this._unmountSpatial();
    this._unbindTarget();
    if (this._mountedMode !== null) {
      this._mountedMode = null;
      this._dispatch('unmount', {panelId: this._panelId});
    }
  }

  attributeChangedCallback(name, oldVal, newVal) {
    if (oldVal === newVal || !this.isConnected) return;
    if (name === 'target') {
      this._unmountSpatial();
      this._unbindTarget();
      this._bindTarget();
    }
    this._sync();
  }

  _attrs() {
    return {
      target: (this.getAttribute('target') || '').trim(),
      anchor: (this.getAttribute('anchor') || 'head').trim().toLowerCase(),
      distance: this.getAttribute('distance'),
      offset: this.getAttribute('offset') || '0 0 0',
      position: this.getAttribute('position') || '0 1.4 -0.8',
      rotation: this.getAttribute('rotation') || '0 0 0',
      node: (this.getAttribute('node') || '').trim(),
      slot: (this.getAttribute('slot-name') || this.getAttribute('slot') || '').trim(),
      widthMeters: this.getAttribute('width-meters'),
      maxHeightMeters: this.getAttribute('max-height-meters'),
      billboard: (this.getAttribute('billboard') || 'y').trim().toLowerCase(),
      movable: this.getAttribute('movable'),
      dpi: this.getAttribute('dpi'),
      fallbackMode: (this.getAttribute('fallback-mode') || 'bottom-sheet').trim().toLowerCase(),
      open: parseBoolAttr(this.getAttribute('open'), true),
      title: (this.getAttribute('panel-title') || this.getAttribute('title') || '').trim(),
    };
  }

  _ensureChrome() {
    if (this._chromeBuilt) return;
    this._chromeBuilt = true;
    const childrenHost = this.querySelector(':scope > [data-ae-nv-children="true"]');
    const fallbackHost = this.querySelector(':scope > [data-ae-nv-fallback="true"]');

    const surface = document.createElement('div');
    surface.className = 'ae-sp-surface';

    const handle = document.createElement('div');
    handle.className = 'ae-sp-handle';
    handle.setAttribute('aria-hidden', 'true');

    const header = document.createElement('div');
    header.className = 'ae-sp-header';

    const titleEl = document.createElement('div');
    titleEl.className = 'ae-sp-title';

    const dismissBtn = document.createElement('button');
    dismissBtn.type = 'button';
    dismissBtn.className = 'ae-sp-dismiss';
    dismissBtn.setAttribute('aria-label', 'Dismiss panel');
    dismissBtn.textContent = '\u00d7';
    dismissBtn.addEventListener('click', () => {
      if (this.getAttribute('ae-on-dismiss')) {
        this._dispatch('dismiss', {panelId: this._panelId});
      } else {
        this.setAttribute('open', 'false');
      }
    });

    header.appendChild(titleEl);
    header.appendChild(dismissBtn);

    const body = document.createElement('div');
    body.className = 'ae-sp-body';

    if (childrenHost) {
      body.appendChild(childrenHost);
    } else {
      const created = document.createElement('div');
      created.setAttribute('data-ae-nv-children', 'true');
      created.className = 'ae-sp-children';
      while (this.firstChild) {
        if (this.firstChild === fallbackHost) break;
        created.appendChild(this.firstChild);
      }
      body.appendChild(created);
    }
    if (fallbackHost) {
      body.appendChild(fallbackHost);
    }

    surface.appendChild(handle);
    surface.appendChild(header);
    surface.appendChild(body);
    this.appendChild(surface);

    this._surface = surface;
    this._handleBar = handle;
    this._headerEl = header;
    this._titleEl = titleEl;
    this._dismissBtn = dismissBtn;
    this._bodyEl = body;
  }

  _childrenHost() {
    return this.querySelector('[data-ae-nv-children="true"]');
  }

  _fallbackHost() {
    return this.querySelector('[data-ae-nv-fallback="true"]');
  }

  _resolveTargetElements() {
    const targetId = (this.getAttribute('target') || '').trim();
    const root = typeof this.getRootNode === 'function' ? this.getRootNode() : document;
    let wrapper = null;
    if (targetId) {
      if (root && typeof root.getElementById === 'function') {
        wrapper = root.getElementById(targetId);
      }
      if (!wrapper && typeof document !== 'undefined') {
        wrapper = document.getElementById(targetId);
      }
    } else if (root && typeof root.querySelector === 'function') {
      wrapper = root.querySelector('ae-three-live, three-live, model-viewer');
    }
    if (!wrapper) return {wrapper: null, threeLive: null};
    const tag = (wrapper.tagName || '').toLowerCase();
    const threeLive =
      tag === 'three-live' || tag === 'model-viewer'
        ? wrapper
        : wrapper.querySelector('three-live, model-viewer');
    return {wrapper, threeLive};
  }

  _bindTarget() {
    const {wrapper, threeLive} = this._resolveTargetElements();
    this._targetWrapper = wrapper;
    this._attachThreeLive(threeLive);

    if (typeof MutationObserver !== 'undefined') {
      if (wrapper && !threeLive) {
        // Wait for <ae-three-live> to upgrade and append <three-live>.
        this._targetObserver = new MutationObserver(() => {
          const found = wrapper.querySelector('three-live, model-viewer');
          if (found) {
            this._attachThreeLive(found);
            this._sync();
          }
        });
        this._targetObserver.observe(wrapper, {childList: true, subtree: true});
      } else if (!wrapper && document.documentElement) {
        // Sibling target may mount slightly later during hydration or subtree patching.
        this._docObserver = new MutationObserver(() => {
          const resolved = this._resolveTargetElements();
          if (resolved.wrapper) {
            this._docObserver?.disconnect();
            this._docObserver = null;
            this._targetWrapper = resolved.wrapper;
            this._attachThreeLive(resolved.threeLive);
            if (!resolved.threeLive) this._bindTarget();
            this._sync();
          }
        });
        this._docObserver.observe(document.documentElement, {childList: true, subtree: true});
      }
    }
  }

  _attachThreeLive(el) {
    if (this._threeLive === el) return;
    this._detachThreeLive();
    this._threeLive = el;
    if (!el) return;
    el.addEventListener('xr-session-start', this._onXrSessionChange);
    el.addEventListener('xr-session-end', this._onXrSessionChange);
    el.addEventListener('xr-select-end', this._onXrSelectEnd);
    if (typeof MutationObserver !== 'undefined') {
      this._targetObserver?.disconnect();
      this._targetObserver = new MutationObserver(() => this._sync());
      this._targetObserver.observe(el, {
        attributes: true,
        attributeFilter: ['xr-simulator', 'xr-mode'],
      });
    }
  }

  _detachThreeLive() {
    if (!this._threeLive) return;
    this._threeLive.removeEventListener('xr-session-start', this._onXrSessionChange);
    this._threeLive.removeEventListener('xr-session-end', this._onXrSessionChange);
    this._threeLive.removeEventListener('xr-select-end', this._onXrSelectEnd);
    this._threeLive = null;
  }

  _unbindTarget() {
    this._detachThreeLive();
    this._targetWrapper = null;
    this._targetObserver?.disconnect();
    this._targetObserver = null;
    this._docObserver?.disconnect();
    this._docObserver = null;
  }

  _unmountSpatial() {
    if (this._spatialHandle) {
      try {
        this._spatialHandle.unmount();
      } catch (_) {}
      this._spatialHandle = null;
    }
  }

  _emitMoveIfChanged() {
    if (!this._spatialHandle || !this._threeLive) return;
    if (!this.getAttribute('ae-on-move')) return;
    const panels =
      typeof this._threeLive.getSpatialPanels === 'function'
        ? this._threeLive.getSpatialPanels()
        : null;
    const current = Array.isArray(panels) ? panels.find((p) => p.id === this._panelId) : null;
    if (!current || !current.anchor) return;
    const pos =
      current.anchor.kind === 'world'
        ? current.anchor.position
        : current.anchor.offset || [0, 0, 0];
    if (!pos || pos.length < 3) return;
    const key = `${pos[0].toFixed(3)},${pos[1].toFixed(3)},${pos[2].toFixed(3)}`;
    if (key !== this._lastReportedPos) {
      this._lastReportedPos = key;
      this._dispatch('move', {x: pos[0], y: pos[1], z: pos[2]});
    }
  }

  _dispatch(trigger, detail) {
    const hash = this.getAttribute(`ae-on-${trigger}`);
    const aether = typeof window !== 'undefined' ? window.Aether : null;
    if (hash && aether && typeof aether.executeAction === 'function') {
      aether.executeAction(hash, this, {type: trigger, ...detail});
    }
  }

  _stopProjectionLoop() {
    if (this._projRaf) {
      cancelAnimationFrame(this._projRaf);
      this._projRaf = 0;
    }
    this.style.left = '';
    this.style.top = '';
    this.style.visibility = '';
  }

  _startProjectionLoop(nodeName, offset) {
    this._stopProjectionLoop();
    if (!nodeName || typeof requestAnimationFrame !== 'function') return;
    const tick = () => {
      if (!this.isConnected || this.getAttribute('data-ae-sp-mode') !== 'projected') {
        this._projRaf = 0;
        return;
      }
      const tl = this._threeLive;
      if (tl && typeof tl.projectNodeToScreen === 'function') {
        const proj = tl.projectNodeToScreen(nodeName, offset);
        if (proj) {
          const rect = tl.getBoundingClientRect();
          const clamped = computeProjectedPosition(proj, rect);
          if (clamped) {
            this.style.visibility = 'visible';
            this.style.left = `${rect.left + clamped.x}px`;
            this.style.top = `${rect.top + clamped.y}px`;
          } else {
            this.style.visibility = 'hidden';
          }
        }
      }
      this._projRaf = requestAnimationFrame(tick);
    };
    this._projRaf = requestAnimationFrame(tick);
  }

  _sync() {
    const attrs = this._attrs();
    this.setAttribute('data-ae-sp-open', attrs.open ? 'true' : 'false');

    const childrenHost = this._childrenHost();
    const fallbackHost = this._fallbackHost();
    const hasChildren = Boolean(childrenHost && childrenHost.childNodes.length > 0);
    if (fallbackHost) {
      fallbackHost.hidden = hasChildren || fallbackHost.childNodes.length === 0;
    }

    if (!attrs.open) {
      this._stopProjectionLoop();
      this._unmountSpatial();
      this.setAttribute('data-ae-sp-mode', 'hidden');
      if (this._mountedMode !== null) {
        this._mountedMode = null;
        this._dispatch('unmount', {panelId: this._panelId});
      }
      return;
    }

    const spec = buildSpatialPanelSpec(this._panelId, attrs);
    const activeSpatial = isSpatialSessionActive(this._threeLive);

    if (activeSpatial && childrenHost) {
      this._stopProjectionLoop();
      this.setAttribute('data-ae-sp-mode', 'spatial');
      if (!this._spatialHandle) {
        this._spatialHandle = this._threeLive.mountSpatialPanel(spec, childrenHost);
      } else {
        this._spatialHandle.update(spec);
      }
      if (this._mountedMode !== 'spatial') {
        this._mountedMode = 'spatial';
        this._dispatch('mount', {mode: 'spatial', panelId: this._panelId});
      }
      return;
    }

    // 2D progressive fallback mode.
    this._unmountSpatial();
    const fallbackMode = VALID_FALLBACK_MODES.has(attrs.fallbackMode)
      ? attrs.fallbackMode
      : 'bottom-sheet';
    const canProject =
      fallbackMode === 'projected' &&
      Boolean(attrs.node) &&
      Boolean(this._threeLive && typeof this._threeLive.projectNodeToScreen === 'function');
    const effectiveMode =
      fallbackMode === 'projected' && !canProject ? 'floating' : fallbackMode;

    this.setAttribute('data-ae-sp-mode', effectiveMode);
    if (this._handleBar) {
      this._handleBar.hidden = effectiveMode !== 'bottom-sheet';
    }
    const showDismiss =
      effectiveMode !== 'inline' &&
      effectiveMode !== 'hidden' &&
      Boolean(this.getAttribute('ae-on-dismiss'));
    const showHeader =
      effectiveMode !== 'inline' &&
      effectiveMode !== 'hidden' &&
      (Boolean(attrs.title) || showDismiss);
    if (this._headerEl) this._headerEl.hidden = !showHeader;
    if (this._titleEl) this._titleEl.textContent = attrs.title;
    if (this._dismissBtn) this._dismissBtn.hidden = !showDismiss;

    if (effectiveMode === 'projected') {
      this._startProjectionLoop(attrs.node, parseSpatialVec3(attrs.offset, [0, 0, 0]));
    } else {
      this._stopProjectionLoop();
    }

    if (effectiveMode === 'hidden') {
      if (this._mountedMode !== null) {
        this._mountedMode = null;
        this._dispatch('unmount', {panelId: this._panelId});
      }
      return;
    }

    if (this._mountedMode !== '2d-fallback') {
      this._mountedMode = '2d-fallback';
      this._dispatch('mount', {mode: '2d-fallback', panelId: this._panelId});
    }
  }
}

if (typeof customElements !== 'undefined' && !customElements.get('aether-spatial-panel')) {
  customElements.define('aether-spatial-panel', AetherSpatialPanelElement);
}
