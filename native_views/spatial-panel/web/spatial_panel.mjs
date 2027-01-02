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
 * Contract 4 container native view (`"children": true`). Preserves
 * `[data-ae-nv-children="true"]` and `[data-ae-nv-fallback="true"]` as direct
 * children of `<aether-spatial-panel>` so Aether's `subtree.ts`
 * (`:scope > [data-ae-nv-children="true"]`) patches live DOM cleanly.
 *
 * When the target `<ae-three-live>` / `<three-live>` host is in an active
 * WebXR session or desktop `xr-simulator` and exposes `mountSpatialPanel()`,
 * this element mounts its live `[data-ae-nv-children="true"]` container into
 * 3D stereo space. Otherwise it renders the exact same live children in the
 * requested 2D progressive fallback mode (`bottom-sheet`, `top-bar`,
 * `floating`, `projected`, `inline`, or `hidden`).
 */

const MIN_DIM_METERS = 0.05;
const MAX_DIM_METERS = 4.0;
const DEG_TO_RAD = Math.PI / 180;
const HANDLERS_INSTALLED_KEY = '__aetherSpatialPanelAttrHandlers';

const VALID_ANCHORS = new Set(['head', 'world', 'node', 'slot']);
const VALID_FALLBACK_MODES = new Set([
  'bottom-sheet',
  'top-bar',
  'floating',
  'projected',
  'inline',
  'hidden',
]);
const ACTIVE_AR_STATUSES = new Set(['session-started', 'object-placed']);

let styleInjected = false;
let autoPanelSeq = 0;

function clampFinite(raw, fallback, min, max) {
  if (raw === null || raw === undefined || raw === '') return fallback;
  const n = Number(raw);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

function parseBoolAttr(raw, fallback) {
  if (raw === null || raw === undefined) return fallback;
  const s = String(raw).trim().toLowerCase();
  // HTML boolean attribute presence (`open=""`) means true.
  if (s === '' || s === 'true' || s === '1') return true;
  if (s === 'false' || s === '0') return false;
  return fallback;
}

function normalizeBillboard(raw) {
  const s = String(raw || '').trim().toLowerCase();
  if (s === 'none') return 'none';
  if (s === 'full' || s === 'spherical') return 'full';
  if (s === 'capsule') return 'capsule';
  if (s === 'y' || s === 'cylindrical') return 'y';
  return 'y';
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
    billboard: normalizeBillboard(attrs.billboard),
    movable: parseBoolAttr(attrs.movable, false),
    dpi: Math.round(clampFinite(attrs.dpi, 1000, 100, 4096)),
  };
}

/** Computes a minimal patch between `prev` and `next`, omitting unchanged `anchor` to preserve user grabs. */
export function diffSpatialPanelSpec(prev, next) {
  if (!prev) return {...next};
  const patch = {};
  let changed = false;
  if (JSON.stringify(prev.anchor) !== JSON.stringify(next.anchor)) {
    patch.anchor = next.anchor;
    changed = true;
  }
  for (const key of ['widthMeters', 'maxHeightMeters', 'billboard', 'movable', 'dpi']) {
    if (prev[key] !== next[key]) {
      patch[key] = next[key];
      changed = true;
    }
  }
  return changed ? patch : null;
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

function isArSessionStatusActive(el, eventStatus = null) {
  if (typeof eventStatus === 'string' && eventStatus.length > 0) {
    return ACTIVE_AR_STATUSES.has(eventStatus);
  }
  if (!el || typeof el.getAttribute !== 'function') return false;
  const raw = (el.getAttribute('ar-status') || '').trim().toLowerCase();
  return ACTIVE_AR_STATUSES.has(raw);
}

function isSpatialIntentActive(el, eventStatus = null) {
  if (!el) return false;
  const sessionActive = Boolean(
    el.activeXRSession &&
      (typeof el.activeXRSession.isSessionActive !== 'function' ||
        el.activeXRSession.isSessionActive()),
  );
  return sessionActive || isArSessionStatusActive(el, eventStatus) || isSimulatorActive(el);
}

function isSpatialSessionActive(threeLiveEl, eventStatus = null) {
  if (!threeLiveEl || typeof threeLiveEl.mountSpatialPanel !== 'function') return false;
  return isSpatialIntentActive(threeLiveEl, eventStatus);
}

function isSpatialHostCandidate(el) {
  if (!el || typeof el !== 'object') return false;
  const tag = String(el.tagName || el.localName || '').toLowerCase();
  return (
    tag === 'ae-three-live' ||
    tag === 'three-live' ||
    tag === 'model-viewer' ||
    typeof el.mountSpatialPanel === 'function' ||
    typeof el.projectNodeToScreen === 'function'
  );
}

function isSpatialPanelEl(el) {
  return Boolean(
    el && String(el.localName || el.tagName || '').toLowerCase() === 'aether-spatial-panel',
  );
}

function hasMeaningfulChildren(container) {
  if (!container || !container.childNodes) return false;
  for (let i = 0; i < container.childNodes.length; i++) {
    const n = container.childNodes[i];
    if (n.nodeType === 1) return true; // Element
    if (n.nodeType === 3 && String(n.nodeValue || '').trim().length > 0) return true; // Non-empty text
  }
  return false;
}

/**
 * Installs `Aether.attributeHandlers` entries scoped to `<aether-spatial-panel>` so:
 * - Reactive `open={false}` sets `open="false"` instead of `HTML_BOOLEAN_ATTRIBUTE` `removeAttribute('open')`.
 * - Reactive `title` and `slot` route to `panel-title` and `slot-name` without browser tooltip or
 *   Shadow DOM slot collisions, and without being shadowed by initial SSR attributes.
 * - Reactive `widthmeters`, `maxheightmeters`, and `fallbackmode` update cleanly (including `null` clears).
 */
export function installSpatialPanelAttributeHandlers(win = typeof window !== 'undefined' ? window : null) {
  if (!win) return;
  const aether = (win.Aether = win.Aether || {});
  const handlers = (aether.attributeHandlers = aether.attributeHandlers || {});
  if (handlers[HANDLERS_INSTALLED_KEY]) return;
  handlers[HANDLERS_INSTALLED_KEY] = true;

  const wrap = (attrName, onPanel) => {
    const prev = handlers[attrName];
    handlers[attrName] = (el, value, evalExpr, spec) => {
      if (!isSpatialPanelEl(el)) {
        if (typeof prev === 'function') {
          prev(el, value, evalExpr, spec);
          return;
        }
        if (el && typeof el.setAttribute === 'function') {
          if (attrName === 'open') {
            if (value === false || value === null || value === undefined || value === '' || value === 'false' || value === '0') {
              el.removeAttribute('open');
            } else {
              el.setAttribute('open', '');
            }
          } else if (value == null) {
            el.removeAttribute(attrName);
          } else {
            const s = typeof value === 'object' ? JSON.stringify(value) : String(value);
            if (el.getAttribute(attrName) !== s) el.setAttribute(attrName, s);
          }
        }
        return;
      }
      onPanel(el, value);
    };
  };

  wrap('open', (el, value) => {
    const truthy =
      value !== false &&
      value !== null &&
      value !== undefined &&
      value !== 0 &&
      String(value).trim().toLowerCase() !== 'false' &&
      String(value).trim() !== '0';
    const next = truthy ? 'true' : 'false';
    if (el.getAttribute('open') !== next) el.setAttribute('open', next);
  });

  wrap('title', (el, value) => {
    const next = value == null ? '' : String(value);
    if (el.getAttribute('panel-title') !== next) el.setAttribute('panel-title', next);
    if (el.hasAttribute('title')) el.removeAttribute('title');
  });

  wrap('slot', (el, value) => {
    const next = value == null ? '' : String(value);
    if (el.getAttribute('slot-name') !== next) el.setAttribute('slot-name', next);
    if (el.hasAttribute('slot')) el.removeAttribute('slot');
  });

  for (const [lower, fallback] of [
    ['widthmeters', '0.48'],
    ['maxheightmeters', '0.6'],
    ['fallbackmode', 'bottom-sheet'],
  ]) {
    wrap(lower, (el, value) => {
      const next = value == null ? fallback : String(value);
      if (el.getAttribute(lower) !== next) el.setAttribute(lower, next);
    });
  }
}

function ensureStyles() {
  if (styleInjected || typeof document === 'undefined' || !document.head) return;
  styleInjected = true;
  const style = document.createElement('style');
  style.setAttribute('data-ae-spatial-panel-styles', 'true');
  style.textContent = [
    'aether-spatial-panel{display:flex;flex-direction:column;box-sizing:border-box;font-family:var(--font-sans,system-ui,-apple-system,sans-serif);background:var(--color-surface,rgba(15,23,42,0.88));color:var(--color-text,#f8fafc);border:1px solid var(--color-border,rgba(148,163,184,0.28));border-radius:16px;box-shadow:0 12px 32px rgba(2,6,23,0.42);backdrop-filter:blur(16px);-webkit-backdrop-filter:blur(16px);overflow:hidden;}',
    'aether-spatial-panel[data-ae-sp-open="false"],aether-spatial-panel[data-ae-sp-mode="hidden"]{display:none !important;}',
    'aether-spatial-panel[data-ae-sp-mode="bottom-sheet"]{position:fixed;left:50%;bottom:16px;transform:translateX(-50%);width:min(440px,calc(100vw - 24px));max-height:min(55vh,520px);z-index:40;}',
    'aether-spatial-panel[data-ae-sp-mode="top-bar"]{position:fixed;left:50%;top:16px;transform:translateX(-50%);width:min(560px,calc(100vw - 24px));z-index:40;}',
    'aether-spatial-panel[data-ae-sp-mode="floating"]{position:fixed;right:16px;bottom:16px;width:min(360px,calc(100vw - 32px));max-height:min(65vh,560px);z-index:40;}',
    'aether-spatial-panel[data-ae-sp-mode="projected"]{position:fixed;left:0;top:0;width:min(320px,calc(100vw - 32px));transform:translate(-50%,-100%);z-index:40;pointer-events:auto;}',
    'aether-spatial-panel[data-ae-sp-mode="inline"]{position:relative;width:100%;background:transparent;border:none;box-shadow:none;backdrop-filter:none;-webkit-backdrop-filter:none;border-radius:0;overflow:visible;}',
    'aether-spatial-panel[data-ae-sp-mode="spatial"]{position:fixed;left:-10000px;top:0;background:transparent;border:none;box-shadow:none;backdrop-filter:none;-webkit-backdrop-filter:none;border-radius:0;overflow:visible;pointer-events:none;opacity:0;}',
    'aether-spatial-panel > .ae-sp-handle{width:36px;height:4px;border-radius:999px;background:rgba(148,163,184,0.45);margin:8px auto 2px;flex-shrink:0;}',
    'aether-spatial-panel > .ae-sp-header{display:flex;align-items:center;justify-content:space-between;gap:8px;padding:10px 14px 4px;flex-shrink:0;}',
    'aether-spatial-panel > .ae-sp-header[hidden],aether-spatial-panel > .ae-sp-handle[hidden]{display:none;}',
    'aether-spatial-panel > .ae-sp-header .ae-sp-title{font-size:13px;font-weight:600;letter-spacing:0.01em;margin:0;}',
    'aether-spatial-panel > .ae-sp-header .ae-sp-dismiss{appearance:none;border:none;background:rgba(148,163,184,0.16);color:inherit;width:26px;height:26px;border-radius:999px;cursor:pointer;font-size:15px;line-height:1;display:inline-flex;align-items:center;justify-content:center;}',
    'aether-spatial-panel > .ae-sp-header .ae-sp-dismiss:hover{background:rgba(148,163,184,0.28);}',
    'aether-spatial-panel > [data-ae-nv-children="true"],aether-spatial-panel > [data-ae-nv-fallback="true"]{padding:12px 14px 14px;overflow:auto;max-height:min(48vh,460px);}',
    'aether-spatial-panel[data-ae-sp-mode="inline"] > [data-ae-nv-children="true"],aether-spatial-panel[data-ae-sp-mode="inline"] > [data-ae-nv-fallback="true"]{padding:0;overflow:visible;max-height:none;}',
    'aether-spatial-panel[data-ae-sp-mode="spatial"] > [data-ae-nv-children="true"],aether-spatial-panel[data-ae-sp-mode="spatial"] > [data-ae-nv-fallback="true"]{padding:0;max-height:var(--ae-sp-max-height,none);overflow-y:auto;overflow-x:hidden;pointer-events:auto;}',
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
      'widthmeters',
      'width-meters',
      'maxheightmeters',
      'max-height-meters',
      'billboard',
      'movable',
      'dpi',
      'fallbackmode',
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
    this._lastSpatialSpec = null;
    this._targetWrapper = null;
    this._threeLive = null;
    this._targetObserver = null;
    this._docObserver = null;
    this._childrenObserver = null;
    this._projRaf = 0;
    this._xrRetryTimer = 0;
    this._xrRetryAttempts = 0;
    this._chromeBuilt = false;
    this._childrenEl = null;
    this._fallbackEl = null;
    this._hadOpenAttr = false;
    this._savedInlineProjStyle = null;
    this._lastProjStyle = null;
    this._pendingEvents = [];
    this._waitingForBoot = false;
    this._onXrSessionChange = (ev) => {
      if (ev && ev.type === 'ar-status' && typeof ev.detail?.status === 'string') {
        this._lastArEventStatus = ev.detail.status.trim().toLowerCase();
      } else if (ev && ev.type === 'xr-session-start') {
        this._lastArEventStatus = 'session-started';
      } else if (ev && ev.type === 'xr-session-end') {
        this._lastArEventStatus = 'not-presenting';
      }
      this._sync();
    };
    this._onXrPluginError = (ev) => {
      if (ev?.detail?.id && ev.detail.id !== 'xr') return;
      this._xrPluginFailed = true;
      this._clearXrRetry();
    };
    this._onXrSelectStart = (ev) => {
      if (!this._spatialHandle || !this._lastSpatialSpec?.movable) return;
      const hitMesh = ev?.detail?.hit?.mesh;
      if (!hitMesh || hitMesh.spatialElement !== this._childrenEl) return;
      const ts = this._threeLive?.traitSystem;
      if (ts && typeof ts.isGrabbing === 'function' && !ts.isGrabbing(hitMesh)) return;
      this._grabbingHands.add(ev?.detail?.hand ?? 'screen');
      const pos = this._readCurrentSpatialPosition();
      if (pos) {
        this._lastReportedPos = `${pos[0].toFixed(3)},${pos[1].toFixed(3)},${pos[2].toFixed(3)}`;
      }
    };
    this._onXrSelectEnd = (ev) => {
      if (!this._spatialHandle || !this._lastSpatialSpec?.movable) return;
      if (ev && ev.detail !== undefined && ev.detail !== null) {
        const hand = ev.detail.hand ?? 'screen';
        if (!this._grabbingHands.delete(hand)) return;
      }
      this._emitMoveIfChanged();
    };
    this._onAetherInitComplete = () => {
      this._waitingForBoot = false;
      installSpatialPanelAttributeHandlers();
      this._flushPendingEvents();
      if (!this.getAttribute('target') && this._docObserver && !this._threeLive) {
        this._docObserver.disconnect();
        this._docObserver = null;
      }
      if (this.isConnected) this._sync();
    };
    this._lastArEventStatus = null;
    this._xrPluginRequested = false;
    this._xrPluginFailed = false;
    this._grabbingHands = new Set();
    this._lastReportedPos = null;
    this._spatialSubtreeObserver = null;
  }

  connectedCallback() {
    ensureStyles();
    installSpatialPanelAttributeHandlers();
    if (!this._panelId) {
      const explicit = (this.getAttribute('id') || '').trim();
      this._panelId = explicit || `spatial-panel-${++autoPanelSeq}`;
    }
    this._hadOpenAttr = this.hasAttribute('open');
    this._ensureChrome();
    this._attachChildrenObserver();
    this._bindTarget();
    if (typeof window !== 'undefined' && (!window.Aether || window.Aether.ready === false)) {
      this._waitingForBoot = true;
      window.addEventListener('aether:init-complete', this._onAetherInitComplete, {once: true});
    }
    this._sync();
  }

  disconnectedCallback() {
    this._clearXrRetry();
    this._stopProjectionLoop();
    this._unmountSpatial();
    this._unbindTarget();
    this._childrenObserver?.disconnect();
    this._childrenObserver = null;
    if (typeof window !== 'undefined') {
      window.removeEventListener('aether:init-complete', this._onAetherInitComplete);
    }
    this._waitingForBoot = false;
    this._pendingEvents = [];
    if (this._mountedMode !== null) {
      this._mountedMode = null;
      this._dispatch('unmount', {panelId: this._panelId});
    }
  }

  attributeChangedCallback(name, oldVal, newVal) {
    if (oldVal === newVal) return;
    // Normalize raw `title`/`slot` attributes written directly to DOM (bypassing attributeHandlers)
    // so they never trigger browser tooltips / Shadow DOM slot collisions or get shadowed.
    if (name === 'title' && newVal !== null) {
      this.setAttribute('panel-title', newVal);
      this.removeAttribute('title');
      return;
    }
    if (name === 'slot' && newVal !== null) {
      this.setAttribute('slot-name', newVal);
      this.removeAttribute('slot');
      return;
    }
    if (name === 'open') {
      if (newVal !== null) this._hadOpenAttr = true;
    }
    if (!this.isConnected) return;
    if (name === 'target') {
      this._unmountSpatial();
      this._unbindTarget();
      this._bindTarget();
    }
    if (
      this._xrPluginFailed &&
      (name === 'fallbackmode' || name === 'fallback-mode' || name === 'node' || name === 'open')
    ) {
      this._xrPluginFailed = false;
      this._xrPluginRequested = false;
    }
    this._sync();
  }

  _readAttr(primary, legacy, fallback = '') {
    if (this.hasAttribute(primary)) return this.getAttribute(primary);
    if (legacy && this.hasAttribute(legacy)) return this.getAttribute(legacy);
    return fallback;
  }

  _attrs() {
    const rawOpen = this.getAttribute('open');
    // If `open` was explicitly removed (e.g. legacy boolean attribute removal), treat as false.
    const open = rawOpen === null ? !this._hadOpenAttr : parseBoolAttr(rawOpen, true);
    return {
      target: (this.getAttribute('target') || '').trim(),
      anchor: (this.getAttribute('anchor') || 'head').trim().toLowerCase(),
      distance: this.getAttribute('distance'),
      offset: this.getAttribute('offset') || '0 0 0',
      position: this.getAttribute('position') || '0 1.4 -0.8',
      rotation: this.getAttribute('rotation') || '0 0 0',
      node: (this.getAttribute('node') || '').trim(),
      slot: (this.getAttribute('slot-name') || '').trim(),
      widthMeters: this._readAttr('widthmeters', 'width-meters', '0.48'),
      maxHeightMeters: this._readAttr('maxheightmeters', 'max-height-meters', '0.6'),
      billboard: (this.getAttribute('billboard') || 'y').trim().toLowerCase(),
      movable: this.getAttribute('movable'),
      dpi: this.getAttribute('dpi'),
      fallbackMode: String(this._readAttr('fallbackmode', 'fallback-mode', 'bottom-sheet'))
        .trim()
        .toLowerCase(),
      open,
      title: (this.getAttribute('panel-title') || '').trim(),
    };
  }

  _ensureChrome() {
    if (this._chromeBuilt) return;
    this._chromeBuilt = true;

    // Locate direct children ONLY so nested Contract 4 containers are never captured,
    // and keep both containers as direct children of `<aether-spatial-panel>` so
    // `subtree.ts` `:scope > [data-ae-nv-children="true"]` always resolves cleanly.
    let childrenHost = null;
    let fallbackHost = null;
    for (let i = 0; i < this.children.length; i++) {
      const c = this.children[i];
      if (!childrenHost && c.getAttribute('data-ae-nv-children') === 'true') {
        childrenHost = c;
      } else if (!fallbackHost && c.getAttribute('data-ae-nv-fallback') === 'true') {
        fallbackHost = c;
      }
    }

    if (!childrenHost) {
      childrenHost = document.createElement('div');
      childrenHost.setAttribute('data-ae-nv-children', 'true');
      childrenHost.className = 'ae-sp-children';
      const toMove = [];
      for (let i = 0; i < this.childNodes.length; i++) {
        const n = this.childNodes[i];
        if (n !== fallbackHost) toMove.push(n);
      }
      for (const n of toMove) childrenHost.appendChild(n);
      if (fallbackHost) {
        this.insertBefore(childrenHost, fallbackHost);
      } else {
        this.appendChild(childrenHost);
      }
    }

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

    // Insert chrome BEFORE childrenHost without reparenting childrenHost!
    this.insertBefore(header, childrenHost);
    this.insertBefore(handle, header);

    this._handleBar = handle;
    this._headerEl = header;
    this._titleEl = titleEl;
    this._dismissBtn = dismissBtn;
    this._childrenEl = childrenHost;
    this._fallbackEl = fallbackHost;
  }

  _attachChildrenObserver() {
    if (this._childrenObserver || !this._childrenEl || typeof MutationObserver === 'undefined') {
      return;
    }
    this._childrenObserver = new MutationObserver(() => this._syncFallbackVisibility());
    this._childrenObserver.observe(this._childrenEl, {childList: true, characterData: true});
  }

  _syncFallbackVisibility() {
    if (!this._fallbackEl) return;
    const hasKids = hasMeaningfulChildren(this._childrenEl);
    const hasFb = hasMeaningfulChildren(this._fallbackEl);
    this._fallbackEl.hidden = hasKids || !hasFb;
  }

  _resolveTargetElements() {
    const targetId = (this.getAttribute('target') || '').trim();
    const root = typeof this.getRootNode === 'function' ? this.getRootNode() : document;
    let candidate = null;
    if (targetId) {
      if (root && typeof root.getElementById === 'function') {
        candidate = root.getElementById(targetId);
      } else if (root && typeof root.querySelector === 'function') {
        const escaped =
          typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
            ? CSS.escape(targetId)
            : targetId.replace(/[^A-Za-z0-9_-]/g, '\\$&');
        candidate = root.querySelector(`#${escaped}`);
      }
      if (!candidate && typeof document !== 'undefined') {
        candidate = document.getElementById(targetId);
      }
    } else if (root && typeof root.querySelector === 'function') {
      candidate = root.querySelector('three-live, model-viewer, ae-three-live');
    }
    if (!candidate || !isSpatialHostCandidate(candidate)) {
      return {wrapper: null, threeLive: null};
    }
    const tag = String(candidate.tagName || candidate.localName || '').toLowerCase();
    if (tag === 'ae-three-live') {
      const inner =
        typeof candidate.querySelector === 'function'
          ? candidate.querySelector('three-live, model-viewer')
          : null;
      return {wrapper: candidate, threeLive: inner};
    }
    return {wrapper: candidate, threeLive: candidate};
  }

  _bindTarget() {
    const {wrapper, threeLive} = this._resolveTargetElements();
    this._targetWrapper = wrapper;
    this._attachThreeLive(threeLive);

    if (typeof MutationObserver !== 'undefined') {
      if (wrapper && !threeLive) {
        // `<ae-three-live>` materializes by calling `placeholder.replaceWith(<three-live>)`,
        // so observe `wrapper.parentNode` (not just `wrapper` itself) to catch replacement.
        const observeRoot = wrapper.parentNode || (typeof document !== 'undefined' ? document.documentElement : null);
        if (observeRoot) {
          this._targetObserver = new MutationObserver(() => {
            const resolved = this._resolveTargetElements();
            if (resolved.threeLive) {
              this._targetObserver?.disconnect();
              this._targetObserver = null;
              this._targetWrapper = resolved.wrapper;
              this._attachThreeLive(resolved.threeLive);
              this._sync();
            }
          });
          this._targetObserver.observe(observeRoot, {childList: true, subtree: true});
        }
      } else if (!wrapper && typeof document !== 'undefined' && document.documentElement) {
        const root = typeof this.getRootNode === 'function' ? this.getRootNode() : document;
        const observeRoot =
          root && root.nodeType === 11 ? root : this.parentNode || document.documentElement;
        this._docObserver = new MutationObserver(() => {
          const resolved = this._resolveTargetElements();
          if (resolved.wrapper) {
            this._docObserver?.disconnect();
            this._docObserver = null;
            this._targetWrapper = resolved.wrapper;
            if (resolved.threeLive) {
              this._attachThreeLive(resolved.threeLive);
            } else {
              this._bindTarget();
            }
            this._sync();
          }
        });
        this._docObserver.observe(observeRoot, {childList: true, subtree: true});
      }
    }
  }

  _attachThreeLive(el) {
    if (this._threeLive === el) return;
    this._detachThreeLive();
    this._threeLive = el;
    if (!el) return;
    el.addEventListener('ar-status', this._onXrSessionChange);
    el.addEventListener('xr-session-start', this._onXrSessionChange);
    el.addEventListener('xr-session-end', this._onXrSessionChange);
    el.addEventListener('aether:three-live-plugin-ready', this._onXrSessionChange);
    el.addEventListener('aether:three-live-plugin-error', this._onXrPluginError);
    el.addEventListener('xr-select-start', this._onXrSelectStart);
    el.addEventListener('xr-select-end', this._onXrSelectEnd);
    el.addEventListener('xr-select-cancel', this._onXrSelectEnd);
    if (typeof MutationObserver !== 'undefined') {
      this._targetObserver?.disconnect();
      this._targetObserver = new MutationObserver((records) => {
        if (
          Array.isArray(records) &&
          records.some((r) => r && r.attributeName === 'ar-status')
        ) {
          this._lastArEventStatus = null;
        }
        this._sync();
      });
      this._targetObserver.observe(el, {
        attributes: true,
        attributeFilter: ['xr-simulator', 'xr-mode', 'ar-status'],
      });
    }
  }

  _detachThreeLive() {
    if (!this._threeLive) return;
    this._threeLive.removeEventListener('ar-status', this._onXrSessionChange);
    this._threeLive.removeEventListener('xr-session-start', this._onXrSessionChange);
    this._threeLive.removeEventListener('xr-session-end', this._onXrSessionChange);
    this._threeLive.removeEventListener('aether:three-live-plugin-ready', this._onXrSessionChange);
    this._threeLive.removeEventListener('aether:three-live-plugin-error', this._onXrPluginError);
    this._threeLive.removeEventListener('xr-select-start', this._onXrSelectStart);
    this._threeLive.removeEventListener('xr-select-end', this._onXrSelectEnd);
    this._threeLive.removeEventListener('xr-select-cancel', this._onXrSelectEnd);
    this._threeLive = null;
    this._lastArEventStatus = null;
    this._xrPluginRequested = false;
    this._xrPluginFailed = false;
    this._grabbingHands.clear();
  }

  _unbindTarget() {
    this._detachThreeLive();
    this._targetWrapper = null;
    this._targetObserver?.disconnect();
    this._targetObserver = null;
    this._docObserver?.disconnect();
    this._docObserver = null;
  }

  _clearXrRetry() {
    if (this._xrRetryTimer) {
      clearTimeout(this._xrRetryTimer);
      this._xrRetryTimer = 0;
    }
    this._xrRetryAttempts = 0;
  }

  _scheduleXrPluginRetry() {
    if (this._xrRetryTimer || this._xrRetryAttempts >= 25) return;
    this._xrRetryAttempts++;
    this._xrRetryTimer = setTimeout(() => {
      this._xrRetryTimer = 0;
      if (this.isConnected) this._sync();
    }, 200);
  }

  _unmountSpatial() {
    if (this._spatialSubtreeObserver) {
      try {
        this._spatialSubtreeObserver.disconnect();
      } catch (_) {}
      this._spatialSubtreeObserver = null;
    }
    if (this._spatialDomCleanup) {
      try {
        this._spatialDomCleanup();
      } catch (_) {}
      this._spatialDomCleanup = null;
    }
    if (this._spatialHandle) {
      try {
        this._spatialHandle.unmount();
      } catch (_) {}
      this._spatialHandle = null;
    }
    this._lastSpatialSpec = null;
    this._lastReportedPos = null;
    this._grabbingHands.clear();
    if (this._spatialWidthApplied) {
      this.style.width = this._savedWidthStyle || '';
      if (typeof this.style.removeProperty === 'function') {
        this.style.removeProperty('--ae-sp-max-height');
      } else {
        delete this.style['--ae-sp-max-height'];
      }
      this._spatialWidthApplied = false;
      this._savedWidthStyle = null;
    }
  }

  _readCurrentSpatialPosition() {
    if (!this._spatialHandle || !this._threeLive) return null;
    let pos = null;
    if (typeof this._threeLive.getSpatialPanelPose === 'function') {
      pos = this._threeLive.getSpatialPanelPose(this._panelId)?.position || null;
    }
    if (!pos && typeof this._threeLive.getSpatialPanels === 'function') {
      const panels = this._threeLive.getSpatialPanels();
      const current = Array.isArray(panels) ? panels.find((p) => p.id === this._panelId) : null;
      if (current && current.anchor) {
        pos =
          current.anchor.kind === 'world'
            ? current.anchor.position
            : current.anchor.offset || null;
      }
    }
    if (!pos || pos.length < 3 || !Number.isFinite(pos[0] + pos[1] + pos[2])) return null;
    return pos;
  }

  _emitMoveIfChanged() {
    if (!this._spatialHandle || !this._threeLive || !this._lastSpatialSpec?.movable) return;
    if (!this.getAttribute('ae-on-move')) return;
    const pos = this._readCurrentSpatialPosition();
    if (!pos) return;
    const key = `${pos[0].toFixed(3)},${pos[1].toFixed(3)},${pos[2].toFixed(3)}`;
    if (key !== this._lastReportedPos) {
      this._lastReportedPos = key;
      this._dispatch('move', {x: pos[0], y: pos[1], z: pos[2]});
    }
  }

  _dispatch(trigger, detail) {
    const hash = this.getAttribute(`ae-on-${trigger}`);
    if (!hash) return;
    const aether = typeof window !== 'undefined' ? window.Aether : null;
    if (
      !aether ||
      aether.ready === false ||
      typeof aether.executeAction !== 'function'
    ) {
      // Queue until `aether:init-complete` registers the route expression manifest.
      if (trigger === 'mount') {
        this._pendingEvents = this._pendingEvents.filter((e) => e.trigger !== 'mount');
      }
      this._pendingEvents.push({trigger, detail});
      if (!this._waitingForBoot && typeof window !== 'undefined') {
        this._waitingForBoot = true;
        window.addEventListener('aether:init-complete', this._onAetherInitComplete, {once: true});
      }
      return;
    }
    try {
      aether.executeAction(hash, this, {type: trigger, ...detail});
    } catch (_) {
      // Ignore unregistered handler during teardown/navigation transitions.
    }
  }

  _flushPendingEvents() {
    if (!this.isConnected || this._pendingEvents.length === 0) return;
    const queued = this._pendingEvents.splice(0, this._pendingEvents.length);
    for (const ev of queued) {
      this._dispatch(ev.trigger, ev.detail);
    }
  }

  _stopProjectionLoop() {
    if (this._projRaf) {
      cancelAnimationFrame(this._projRaf);
      this._projRaf = 0;
    }
    if (this._savedInlineProjStyle) {
      this.style.left = this._savedInlineProjStyle.left;
      this.style.top = this._savedInlineProjStyle.top;
      this.style.visibility = this._savedInlineProjStyle.visibility;
      this._savedInlineProjStyle = null;
      this._lastProjStyle = null;
    }
  }

  _startProjectionLoop(nodeName, offset) {
    this._stopProjectionLoop();
    if (!nodeName || typeof requestAnimationFrame !== 'function') return;
    this._savedInlineProjStyle = {
      left: this.style.left,
      top: this.style.top,
      visibility: this.style.visibility,
    };
    const applyStyle = (vis, left, top) => {
      const key = `${vis}|${left}|${top}`;
      if (key === this._lastProjStyle) return;
      this._lastProjStyle = key;
      this.style.visibility = vis;
      if (left !== null) this.style.left = left;
      if (top !== null) this.style.top = top;
    };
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
            applyStyle('visible', `${Math.round(rect.left + clamped.x)}px`, `${Math.round(rect.top + clamped.y)}px`);
          } else {
            applyStyle('hidden', null, null);
          }
        } else {
          applyStyle('hidden', null, null);
        }
      } else {
        applyStyle('hidden', null, null);
      }
      this._projRaf = requestAnimationFrame(tick);
    };
    this._projRaf = requestAnimationFrame(tick);
  }

  _sync() {
    const attrs = this._attrs();
    this.setAttribute('data-ae-sp-open', attrs.open ? 'true' : 'false');
    this._syncFallbackVisibility();

    if (!attrs.open) {
      this._clearXrRetry();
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
    const activeSpatial = isSpatialSessionActive(this._threeLive, this._lastArEventStatus);

    if (activeSpatial && this._childrenEl) {
      this._clearXrRetry();
      this._stopProjectionLoop();
      this.setAttribute('data-ae-sp-mode', 'spatial');
      if (!this._spatialWidthApplied) {
        this._savedWidthStyle = this.style.width;
        this._spatialWidthApplied = true;
      }
      const targetCssWidth = Math.min(2048, Math.max(240, Math.round(spec.widthMeters * spec.dpi)));
      const targetCssMaxHeight = Math.min(
        2048,
        Math.max(48, Math.round(targetCssWidth * (spec.maxHeightMeters / spec.widthMeters))),
      );
      const nextWidth = `${targetCssWidth}px`;
      if (this.style.width !== nextWidth) this.style.width = nextWidth;
      const nextMaxH = `${targetCssMaxHeight}px`;
      if (typeof this.style.setProperty === 'function') {
        if (this.style.getPropertyValue?.('--ae-sp-max-height') !== nextMaxH) {
          this.style.setProperty('--ae-sp-max-height', nextMaxH);
        }
      } else {
        this.style['--ae-sp-max-height'] = nextMaxH;
      }
      if (this._handleBar) this._handleBar.hidden = true;
      if (this._headerEl) this._headerEl.hidden = true;

      if (!this._spatialHandle) {
        this._spatialHandle = this._threeLive.mountSpatialPanel(spec, this._childrenEl);
        this._lastSpatialSpec = spec;
        const initialPos = this._readCurrentSpatialPosition();
        this._lastReportedPos = initialPos
          ? `${initialPos[0].toFixed(3)},${initialPos[1].toFixed(3)},${initialPos[2].toFixed(3)}`
          : null;
        // On pre-M3 three-live hosts (lacking built-in getSpatialPanelPose / DOM listeners),
        // forward interactive input/scroll/mutation activity to `markDirty()`.
        const hostHasNativeM3Repaint = typeof this._threeLive.getSpatialPanelPose === 'function';
        if (!hostHasNativeM3Repaint) {
          const onDomActivity = () => {
            if (this._spatialHandle && typeof this._spatialHandle.markDirty === 'function') {
              this._spatialHandle.markDirty();
            }
          };
          if (!this._spatialSubtreeObserver && typeof MutationObserver !== 'undefined') {
            this._spatialSubtreeObserver = new MutationObserver(onDomActivity);
            this._spatialSubtreeObserver.observe(this._childrenEl, {
              childList: true,
              subtree: true,
              attributes: true,
              characterData: true,
            });
          }
          if (!this._spatialDomCleanup && typeof this._childrenEl.addEventListener === 'function') {
            const opts = {capture: true, passive: true};
            for (const ev of ['input', 'change', 'scroll']) {
              this._childrenEl.addEventListener(ev, onDomActivity, opts);
            }
            const targetEl = this._childrenEl;
            this._spatialDomCleanup = () => {
              for (const ev of ['input', 'change', 'scroll']) {
                targetEl.removeEventListener(ev, onDomActivity, opts);
              }
            };
          }
        }
      } else {
        const patch = diffSpatialPanelSpec(this._lastSpatialSpec, spec);
        if (patch) {
          this._spatialHandle.update(patch);
          this._lastSpatialSpec = spec;
          if (patch.anchor !== undefined) {
            const rebasedPos = this._readCurrentSpatialPosition();
            this._lastReportedPos = rebasedPos
              ? `${rebasedPos[0].toFixed(3)},${rebasedPos[1].toFixed(3)},${rebasedPos[2].toFixed(3)}`
              : null;
          }
        }
      }
      if (this._mountedMode !== 'spatial') {
        this._mountedMode = 'spatial';
        this._dispatch('mount', {mode: 'spatial', panelId: this._panelId});
      }
      return;
    }

    // If the target `<three-live>` needs the XR plugin (spatial intent or projected 2D callout)
    // and `three-live-xr.min.js` has not yet finished attaching its helpers, request on-demand
    // load once and retry briefly.
    const wantsXrMount =
      isSpatialIntentActive(this._threeLive, this._lastArEventStatus) &&
      typeof this._threeLive?.mountSpatialPanel !== 'function';
    const wantsXrProject =
      attrs.fallbackMode === 'projected' &&
      Boolean(attrs.node) &&
      typeof this._threeLive?.projectNodeToScreen !== 'function';
    if (this._threeLive && (wantsXrMount || wantsXrProject) && !this._xrPluginFailed) {
      if (!this._xrPluginRequested && typeof this._threeLive.dispatchEvent === 'function') {
        this._xrPluginRequested = true;
        try {
          const ev =
            typeof CustomEvent !== 'undefined'
              ? new CustomEvent('aether:three-live-load-plugin', {detail: {id: 'xr'}})
              : {type: 'aether:three-live-load-plugin', detail: {id: 'xr'}};
          this._threeLive.dispatchEvent(ev);
        } catch (_) {}
      }
      this._scheduleXrPluginRetry();
    } else {
      this._clearXrRetry();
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

installSpatialPanelAttributeHandlers();
if (typeof customElements !== 'undefined' && !customElements.get('aether-spatial-panel')) {
  customElements.define('aether-spatial-panel', AetherSpatialPanelElement);
}
