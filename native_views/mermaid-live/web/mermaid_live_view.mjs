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
 * `@aether/mermaid-live` on the web (`<ae-mermaid-live>`).
 *
 * Runs `mermaid_live.wasm` inside an isolated `sandbox="allow-scripts"` iframe
 * (`./mermaid-live-sandbox.html`) whose CSP permits `'wasm-unsafe-eval'` while
 * denying all network access (`connect-src 'none'`). The host page fetches the
 * `.wasm` bytes as plain data and never invokes `WebAssembly`, keeping Aether's
 * strict `script-src 'self'` CSP unchanged.
 */

const THEME_FLAGS = {
  light: 0,
  dark: 1,
  'css-vars': 2,
  auto: 2,
};
const FLAG_STREAMING = 1 << 4;
// Edges are hit targets too (`MERMAID_LIVE_EDGE_HITS`): only with an `onEdgeClick` handler.
const FLAG_EDGE_HITS = 1 << 5;
const SVG_NS = 'http://www.w3.org/2000/svg';

const OBSERVED_ATTRS = [
  'code',
  'theme',
  'editable',
  'streaming',
  'pan-zoom',
  'show-source',
  'rtl',
  'data-ae-capabilities',
];

const TOKEN_CSS_VARS = [
  '--mermaid-card-bg:var(--color-surface-subtle,#f8fafc)',
  '--mermaid-card-border:var(--color-border,#e4e4e7)',
  '--mermaid-header-text:var(--color-text-muted,#47474a)',
  '--mermaid-subgraph-bg:var(--color-surface-container,#f4f4f5)',
  '--mermaid-subgraph-border:var(--color-border,#d4d4d5)',
  '--mermaid-subgraph-text:var(--color-text-muted,#6d6d71)',
  '--mermaid-node-bg:var(--color-surface-elevated,#f8f8f8)',
  '--mermaid-node-border:var(--color-border-hover,#d4d4d5)',
  '--mermaid-participant-border:var(--color-text-disabled,#d4d4d5)',
  '--mermaid-lifeline:var(--color-border-hover,#d4d4d5)',
  '--mermaid-node-text:var(--color-text,#27272a)',
  '--mermaid-edge-stroke:var(--color-text-muted,#939395)',
  '--mermaid-edge-label-text:var(--color-text-muted,#6d6d71)',
  '--mermaid-message-label-text:var(--color-text-muted,#6d6d71)',
  '--mermaid-fallback-text:var(--color-text-muted,#6d6d71)',
  '--mermaid-inner-stroke:var(--color-border,#e5e5e6)',
  '--mermaid-faint-text:var(--color-text-disabled,#c9c9ca)',
  '--mermaid-key-badge-bg:var(--color-surface-container,#e9e9ea)',
].join(';');

function boolAttr(val) {
  if (val === null || val === undefined) return false;
  const v = String(val).trim().toLowerCase();
  return v === '' || v === 'true' || v === '1';
}

export function mirrorMermaidDirection(code) {
  const swap = (w) => {
    const u = String(w).toUpperCase();
    return u === 'LR' ? 'RL' : u === 'RL' ? 'LR' : null;
  };
  const lines = String(code).split('\n');
  let seenHeader = false;
  const out = [];
  for (const line of lines) {
    const trimmed = line.replace(/^[ \t]+/, '');
    const indent = line.slice(0, line.length - trimmed.length);
    const hasCr = trimmed.endsWith('\r');
    const body = hasCr ? trimmed.slice(0, -1) : trimmed;
    const cr = hasCr ? '\r' : '';
    const words = body.trim().split(/\s+/).filter(Boolean);
    const first = words[0] || '';
    const second = words[1] || '';
    const isHeader =
      !seenHeader &&
      body.length > 0 &&
      !body.startsWith('%%') &&
      (first === 'flowchart' || first === 'graph' || first === 'flowchart-elk');
    const isDirection = first === 'direction';
    if (body.length > 0 && !body.startsWith('%%')) {
      seenHeader = true;
    }
    if (isHeader || isDirection) {
      const clean = second.endsWith(';') ? second.slice(0, -1) : second;
      const swapped = swap(clean);
      if (swapped) {
        const idx = body.indexOf(second);
        if (idx >= 0) {
          out.push(indent + body.slice(0, idx) + swapped + body.slice(idx + 2) + cr);
          continue;
        }
      }
    }
    out.push(line);
  }
  return out.join('\n');
}

/**
 * The outline kind of a report hit: `'polyline'` (open, hit within
 * `strokeSlop`), `'polygon'` (closed) or `'rect'` (the bounds are the shape).
 * Follows `chart_live/crates/chart-scene/src/hit.rs`.
 */
export function hitOutlineKind(hit) {
  const n = Array.isArray(hit.polygon) ? hit.polygon.length : 0;
  if (hit.strokeSlop > 0 && n >= 4 && n % 2 === 0) return 'polyline';
  if (!(hit.strokeSlop > 0) && n >= 6 && n % 2 === 0) return 'polygon';
  return 'rect';
}

/** A report hit's area for ordering overlays: its outline's, else its box's. */
export function hitOutlineArea(hit) {
  const v = hit.polygon;
  const kind = hitOutlineKind(hit);
  let a = 0;
  if (kind === 'polyline') {
    for (let i = 0; i + 3 < v.length; i += 2) {
      a += Math.hypot(v[i + 2] - v[i], v[i + 3] - v[i + 1]) * 2 * hit.strokeSlop;
    }
  } else if (kind === 'polygon') {
    let twice = 0;
    for (let i = 0, j = v.length - 2; i < v.length; j = i, i += 2) {
      twice += v[j] * v[i + 1] - v[i] * v[j + 1];
    }
    a = Math.abs(twice / 2);
  }
  return a > 0 ? a : (hit.width * hit.height || 0);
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

// --- Shared sandboxed Wasm bridge -------------------------------------------

let sandboxPromise = null;
let nextReqId = 1;
const pendingRequests = new Map();

function randomNonce() {
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && crypto.getRandomValues) {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i++) bytes[i] = (Math.random() * 256) | 0;
  }
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

function getSandboxClient() {
  if (sandboxPromise) return sandboxPromise;
  sandboxPromise = new Promise((resolve, reject) => {
    const wasmUrl = new URL('../mermaid_live.wasm', import.meta.url).href;
    const frameUrl = new URL('./mermaid-live-sandbox.html', import.meta.url).href;
    const nonce = randomNonce();

    const iframe = document.createElement('iframe');
    iframe.setAttribute('sandbox', 'allow-scripts');
    iframe.setAttribute('aria-hidden', 'true');
    iframe.tabIndex = -1;
    iframe.style.cssText = 'display:none;width:0;height:0;border:0;position:absolute;';

    let frameLoaded = false;
    let wasmBuffer = null;
    let initialized = false;

    const trySendInit = () => {
      if (!frameLoaded || !wasmBuffer || initialized || !iframe.contentWindow) return;
      initialized = true;
      iframe.contentWindow.postMessage(
        {type: 'MERMAID_INIT', nonce, wasmBytes: wasmBuffer},
        '*',
        [wasmBuffer],
      );
    };

    const onMessage = (ev) => {
      if (ev.source !== iframe.contentWindow) return;
      const msg = ev.data;
      if (!msg || typeof msg !== 'object') return;
      if (msg.type === 'MERMAID_SANDBOX_LOADED') {
        frameLoaded = true;
        trySendInit();
        return;
      }
      if (msg.nonce !== nonce) return;
      if (msg.type === 'MERMAID_READY') {
        resolve({
          render(code, flags) {
            return new Promise((res, rej) => {
              if (!iframe.contentWindow) {
                rej(new Error('Sandbox frame detached'));
                return;
              }
              const reqId = nextReqId++;
              pendingRequests.set(reqId, {res, rej});
              iframe.contentWindow.postMessage(
                {type: 'MERMAID_RENDER', nonce, reqId, code, flags},
                '*',
              );
            });
          },
        });
        return;
      }
      if (msg.type === 'MERMAID_INIT_ERROR') {
        window.removeEventListener('message', onMessage);
        iframe.remove();
        sandboxPromise = null;
        reject(new Error(msg.message || 'Sandbox Wasm init failed'));
        return;
      }
      if (msg.type === 'MERMAID_RESULT' || msg.type === 'MERMAID_ERROR') {
        const entry = pendingRequests.get(msg.reqId);
        if (!entry) return;
        pendingRequests.delete(msg.reqId);
        if (msg.type === 'MERMAID_RESULT') {
          entry.res({svg: msg.svg || '', report: msg.report || null});
        } else {
          entry.rej(new Error(msg.message || 'Sandbox render failed'));
        }
      }
    };

    window.addEventListener('message', onMessage);
    iframe.addEventListener('load', () => {
      frameLoaded = true;
      trySendInit();
    });
    iframe.src = frameUrl;
    (document.body || document.documentElement).appendChild(iframe);

    fetch(wasmUrl, {credentials: 'same-origin'})
      .then((resp) => {
        if (!resp.ok) throw new Error('HTTP ' + resp.status);
        return resp.arrayBuffer();
      })
      .then((buf) => {
        wasmBuffer = buf;
        trySendInit();
      })
      .catch((err) => {
        window.removeEventListener('message', onMessage);
        iframe.remove();
        sandboxPromise = null;
        reject(err);
      });
  });
  return sandboxPromise;
}

// --- Custom Element ---------------------------------------------------------

const ElementBase = typeof HTMLElement !== 'undefined' ? HTMLElement : class {};

class AetherMermaidLiveElement extends ElementBase {
  static get observedAttributes() {
    return OBSERVED_ATTRS;
  }

  constructor() {
    super();
    this._uiRoot = null;
    this._tabRow = null;
    this._editorWrap = null;
    this._textarea = null;
    this._errorLine = null;
    this._stageWrap = null;
    this._svgStage = null;
    this._sourcePre = null;
    this._activeTab = 'diagram';
    this._editorDirty = false;
    this._renderSeq = 0;
    this._hasValidDiagram = false;
    this._zoom = 1;
    this._panX = 0;
    this._panY = 0;
    this._dragging = false;
    this._dragStartX = 0;
    this._dragStartY = 0;
  }

  connectedCallback() {
    this._applyTokenVars();
    this._ensureUi();
    this._scheduleRender();
  }

  attributeChangedCallback(name) {
    if (!this.isConnected) return;
    if (name === 'code' && this._textarea && !this._editorDirty) {
      this._textarea.value = this.getAttribute('code') || '';
    }
    this._ensureUi();
    this._scheduleRender();
  }

  _applyTokenVars() {
    const existing = this.getAttribute('style') || '';
    if (!existing.includes('--mermaid-card-bg')) {
      this.setAttribute('style', TOKEN_CSS_VARS + ';' + existing);
    }
  }

  _isDiagramsAllowed() {
    const aether = window.Aether;
    if (typeof aether?.isCurrentRouteTrusted === 'function' && aether.isCurrentRouteTrusted()) {
      return true;
    }
    const spec = (this.getAttribute('data-ae-capabilities') ?? 'diagrams').trim();
    let allowed = false;
    for (const raw of spec.split(/\s+/)) {
      if (!raw) continue;
      const neg = raw.length > 1 && raw.startsWith('-');
      const tok = (neg ? raw.slice(1) : raw).split('@')[0].split(':')[0].toLowerCase();
      if (tok === 'none' && !neg) allowed = false;
      else if (tok === 'all' || tok === '*') allowed = !neg;
      else if (tok === 'diagrams') allowed = !neg;
    }
    return allowed;
  }

  _dispatch(trigger, payload) {
    const hash = this.getAttribute('ae-on-' + trigger);
    const aether = window.Aether;
    if (hash && aether && typeof aether.executeAction === 'function') {
      aether.executeAction(hash, this, {type: trigger, ...payload});
    }
  }

  _ensureUi() {
    if (!this._uiRoot) {
      const root = document.createElement('div');
      root.className = 'ae-mermaid-live-ui';
      root.style.cssText = 'display:none;flex-direction:column;gap:8px;width:100%;';

      const tabRow = document.createElement('div');
      tabRow.setAttribute('role', 'tablist');
      tabRow.style.cssText = 'display:none;gap:6px;align-items:center;';
      const makeTab = (id, label) => {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.setAttribute('role', 'tab');
        btn.textContent = label;
        btn.dataset.tabId = id;
        btn.style.cssText =
          'padding:4px 10px;border-radius:6px;border:1px solid var(--color-border,#e4e4e7);' +
          'background:transparent;color:var(--color-text,#27272a);font-size:12px;cursor:pointer;';
        btn.addEventListener('click', () => {
          this._activeTab = id;
          this._syncTabsAndVisibility();
        });
        return btn;
      };
      tabRow.appendChild(makeTab('diagram', 'Diagram'));
      tabRow.appendChild(makeTab('source', 'Source'));

      const editorWrap = document.createElement('div');
      editorWrap.style.cssText = 'display:none;flex-direction:column;gap:4px;';
      const textarea = document.createElement('textarea');
      textarea.rows = 5;
      textarea.setAttribute('aria-label', 'Mermaid diagram source editor');
      textarea.style.cssText =
        'width:100%;box-sizing:border-box;padding:10px;border-radius:8px;' +
        'border:1px solid var(--color-border,#e4e4e7);' +
        'background:var(--color-surface-subtle,#f8fafc);' +
        'color:var(--color-text,#27272a);font-family:monospace;font-size:13px;';
      textarea.value = this.getAttribute('code') || '';
      textarea.addEventListener('input', () => {
        this._editorDirty = true;
        this._scheduleRender();
      });
      const errorLine = document.createElement('div');
      errorLine.setAttribute('role', 'status');
      errorLine.style.cssText = 'display:none;color:#dc2626;font-size:12px;';
      editorWrap.appendChild(textarea);
      editorWrap.appendChild(errorLine);

      const stageWrap = document.createElement('div');
      stageWrap.style.cssText = 'position:relative;width:100%;overflow:hidden;';
      const svgStage = document.createElement('div');
      svgStage.style.cssText = 'width:100%;transform-origin:0 0;';
      stageWrap.appendChild(svgStage);

      stageWrap.addEventListener(
        'wheel',
        (e) => {
          if (!boolAttr(this.getAttribute('pan-zoom'))) return;
          e.preventDefault();
          const factor = e.deltaY < 0 ? 1.1 : 0.9;
          this._zoom = Math.min(8, Math.max(0.25, this._zoom * factor));
          this._applyPanZoom();
        },
        {passive: false},
      );
      stageWrap.addEventListener('pointerdown', (e) => {
        if (!boolAttr(this.getAttribute('pan-zoom'))) return;
        if (e.target && e.target.getAttribute && e.target.getAttribute('role') === 'button') {
          return;
        }
        this._dragging = true;
        this._dragStartX = e.clientX - this._panX;
        this._dragStartY = e.clientY - this._panY;
        stageWrap.setPointerCapture?.(e.pointerId);
      });
      stageWrap.addEventListener('pointermove', (e) => {
        if (!this._dragging) return;
        this._panX = e.clientX - this._dragStartX;
        this._panY = e.clientY - this._dragStartY;
        this._applyPanZoom();
      });
      const stopDrag = () => {
        this._dragging = false;
      };
      stageWrap.addEventListener('pointerup', stopDrag);
      stageWrap.addEventListener('pointercancel', stopDrag);

      const sourcePre = document.createElement('pre');
      sourcePre.style.cssText =
        'display:none;margin:0;padding:12px;border-radius:8px;overflow-x:auto;' +
        'border:1px solid var(--color-border,#e4e4e7);' +
        'background:var(--color-surface-subtle,#f8fafc);' +
        'color:var(--color-text,#27272a);font-family:monospace;font-size:13px;';

      root.appendChild(tabRow);
      root.appendChild(editorWrap);
      root.appendChild(stageWrap);
      root.appendChild(sourcePre);
      this.appendChild(root);

      this._uiRoot = root;
      this._tabRow = tabRow;
      this._editorWrap = editorWrap;
      this._textarea = textarea;
      this._errorLine = errorLine;
      this._stageWrap = stageWrap;
      this._svgStage = svgStage;
      this._sourcePre = sourcePre;
    }
    this._syncTabsAndVisibility();
  }

  _applyPanZoom() {
    if (!this._svgStage) return;
    if (!boolAttr(this.getAttribute('pan-zoom'))) {
      this._svgStage.style.transform = '';
      return;
    }
    this._svgStage.style.transform =
      'translate(' + this._panX + 'px,' + this._panY + 'px) scale(' + this._zoom + ')';
  }

  _showFallback(show) {
    for (const child of Array.from(this.children)) {
      if (child === this._uiRoot) {
        child.style.display = show ? 'none' : 'flex';
      } else {
        child.style.display = show ? '' : 'none';
      }
    }
  }

  _syncTabsAndVisibility() {
    if (!this._uiRoot) return;
    const showSource = boolAttr(this.getAttribute('show-source'));
    const editable = boolAttr(this.getAttribute('editable'));
    this._tabRow.style.display = showSource ? 'flex' : 'none';
    for (const btn of Array.from(this._tabRow.children)) {
      const sel = btn.dataset.tabId === this._activeTab;
      btn.setAttribute('aria-selected', sel ? 'true' : 'false');
      btn.style.background = sel ? 'var(--color-surface-subtle,#f4f4f5)' : 'transparent';
    }
    this._editorWrap.style.display = editable ? 'flex' : 'none';
    const showingSource = showSource && this._activeTab === 'source';
    this._stageWrap.style.display = showingSource ? 'none' : '';
    this._sourcePre.style.display = showingSource ? 'block' : 'none';
    this._applyPanZoom();
  }

  async _scheduleRender() {
    const seq = ++this._renderSeq;
    const editable = boolAttr(this.getAttribute('editable'));
    if (!this._isDiagramsAllowed()) {
      this._showFallback(true);
      return;
    }
    const rawCode = editable ? this._textarea?.value || '' : this.getAttribute('code') || '';
    if (this._sourcePre) {
      this._sourcePre.textContent = rawCode.trim();
    }
    if (!rawCode.trim() && !editable) {
      this._showFallback(true);
      return;
    }
    if (!this._hasValidDiagram && !editable) {
      this._showFallback(true);
    } else {
      this._showFallback(false);
    }

    const rtl = boolAttr(this.getAttribute('rtl'));
    const streaming = boolAttr(this.getAttribute('streaming'));
    const themeName = (this.getAttribute('theme') || 'auto').trim().toLowerCase();
    const themeFlag = THEME_FLAGS[themeName] ?? THEME_FLAGS.auto;
    const edgeHits = !!this.getAttribute('ae-on-edge-click');
    const flags = themeFlag | (streaming ? FLAG_STREAMING : 0) | (edgeHits ? FLAG_EDGE_HITS : 0);
    const effectiveCode = rtl ? mirrorMermaidDirection(rawCode) : rawCode;

    try {
      const client = await getSandboxClient();
      const {svg, report} = await client.render(effectiveCode, flags);
      if (seq !== this._renderSeq) return;

      const diags = Array.isArray(report?.diagnostics) ? report.diagnostics : [];
      const errors = diags.filter((d) => d && d.severity === 'error');
      if (this._errorLine) {
        if (errors.length > 0) {
          this._errorLine.textContent = 'Line ' + errors[0].line + ': ' + errors[0].message;
          this._errorLine.style.display = 'block';
        } else {
          this._errorLine.textContent = '';
          this._errorLine.style.display = 'none';
        }
      }
      for (const err of errors) {
        this._dispatch('error', {
          code: String(err.code || ''),
          line: Number(err.line || 1),
          message: String(err.message || ''),
          suggestedFix: String(err.suggestedFix || ''),
        });
      }

      if (report?.drawn && svg) {
        const doc = new DOMParser().parseFromString(svg, 'image/svg+xml');
        const parsedSvg = doc.documentElement;
        if (parsedSvg && parsedSvg.tagName.toLowerCase() === 'svg') {
          const cleanSvg = sanitizeSvgTree(document.importNode(parsedSvg, true));
          cleanSvg.style.width = '100%';
          cleanSvg.style.height = 'auto';
          cleanSvg.style.display = 'block';
          this._attachHitOverlays(cleanSvg, Array.isArray(report.hits) ? report.hits : []);
          this._svgStage.replaceChildren(cleanSvg);
          this._hasValidDiagram = true;
          this._showFallback(false);
          this._dispatch('render', {
            width: Number(report.width || 0),
            height: Number(report.height || 0),
          });
        }
      }
    } catch (err) {
      if (seq !== this._renderSeq) return;
      this._dispatch('error', {
        code: 'ML000',
        line: 1,
        message: String(err?.message || err),
        suggestedFix: '',
      });
    }
  }

  _attachHitOverlays(svgEl, hits) {
    const onNode = !!this.getAttribute('ae-on-node-click');
    const onEdge = !!this.getAttribute('ae-on-edge-click');
    // Overlays only for kinds with a handler (edges are reported only with one).
    hits = hits.filter((h) => (h.kind === 'edge' ? onEdge : onNode));
    if (!hits.length) return;
    // Topmost last: groups under everything, then larger under smaller; the
    // stable sort keeps later targets above equal earlier ones. Outlined
    // targets draw as their outline, so the browser hit-tests the true shape.
    // Paint order is hit order here: subgraphs under edges under nodes.
    const paintRank = (h) => (h.kind === 'subgraph' ? 0 : h.kind === 'edge' ? 1 : 2);
    const ordered = [...hits].sort((a, b) => {
      const rankA = paintRank(a);
      const rankB = paintRank(b);
      if (rankA !== rankB) return rankA - rankB;
      return hitOutlineArea(b) - hitOutlineArea(a);
    });
    for (const hit of ordered) {
      if (!(hit.width > 0 && hit.height > 0)) continue;
      const kind = hitOutlineKind(hit);
      const target = document.createElementNS(SVG_NS, kind);
      if (kind === 'target') {
        target.setAttribute('x', String(hit.x));
        target.setAttribute('y', String(hit.y));
        target.setAttribute('width', String(hit.width));
        target.setAttribute('height', String(hit.height));
      } else {
        const points = [];
        for (let i = 0; i + 1 < hit.polygon.length; i += 2) {
          points.push(`${hit.polygon[i]},${hit.polygon[i + 1]}`);
        }
        target.setAttribute('points', points.join(' '));
      }
      if (kind === 'polyline') {
        target.setAttribute('fill', 'none');
        target.setAttribute('stroke', 'transparent');
        target.setAttribute('stroke-width', String(2 * hit.strokeSlop));
        target.setAttribute('stroke-linecap', 'round');
        target.setAttribute('stroke-linejoin', 'round');
        target.setAttribute('pointer-events', 'stroke');
      } else {
        target.setAttribute('fill', 'transparent');
        target.setAttribute('pointer-events', 'all');
      }
      target.setAttribute('role', 'button');
      target.setAttribute('tabindex', '0');
      const isEdge = hit.kind === 'edge';
      const edgeName = isEdge && hit.from && hit.to ? `${hit.from} → ${hit.to}` : '';
      const label = String(hit.tooltip || hit.label || edgeName || hit.id || '');
      if (label) target.setAttribute('aria-label', label);
      target.style.cursor = 'pointer';
      const fire = (ev) => {
        ev.stopPropagation();
        if (isEdge) {
          this._dispatch('edge-click', {
            id: String(hit.id || ''),
            kind: 'edge',
            label: String(hit.label || ''),
            from: String(hit.from || ''),
            to: String(hit.to || ''),
          });
          return;
        }
        this._dispatch('node-click', {
          id: String(hit.id || ''),
          kind: String(hit.kind || ''),
          label: String(hit.label || ''),
          callback: String(hit.callback || ''),
          tooltip: String(hit.tooltip || ''),
        });
      };
      target.addEventListener('click', fire);
      target.addEventListener('keydown', (ev) => {
        if (ev.key === 'Enter' || ev.key === ' ') {
          ev.preventDefault();
          fire(ev);
        }
      });
      svgEl.appendChild(target);
    }
  }
}

if (typeof customElements !== 'undefined' && !customElements.get('ae-mermaid-live')) {
  customElements.define('ae-mermaid-live', AetherMermaidLiveElement);
}
