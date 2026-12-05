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
 * @fileoverview `<mermaid-live>`: a custom element that draws a Mermaid diagram
 * with the Mermaid-Live compiler (WebAssembly), in Shadow DOM.
 *
 *     <mermaid-live theme="auto" pan-zoom>
 *       <script type="text/mermaid">
 *         flowchart LR
 *           A([Client]) -->|gRPC| B[(DB)]
 *       </script>
 *     </mermaid-live>
 *
 * Attributes: `code`, `theme` (`auto` | `light` | `dark`), `streaming`,
 * `pan-zoom`, `editable`, `label`, `edge-hits` (edges, transitions and
 * relationships are targets too). Events: `render`, `error`, `node-click`,
 * `node-hover`, `edge-click`, `edge-hover`. The last drawn diagram stays on
 * screen until new source draws (atomic swap), so streaming and editing never
 * flash an error.
 */

import {hitTest, render} from './wasm.js';

/** Dark values of the `--mermaid-*` tokens, for `theme="auto"`. */
export const DARK_TOKENS = Object.freeze({
  'card-bg': '#18181b',
  'card-border': '#3f3f46',
  'header-text': '#d8d8db',
  'subgraph-bg': '#232326',
  'subgraph-border': '#454548',
  'subgraph-text': '#9f9fa2',
  'node-bg': '#1f1f22',
  'node-border': '#454548',
  'participant-border': '#52525b',
  'lifeline': '#3f3f46',
  'node-text': '#fafafa',
  'edge-stroke': '#89898b',
  'edge-label-text': '#9f9fa2',
  'message-label-text': '#9f9fa2',
  'fallback-text': '#9f9fa2',
  'inner-stroke': '#333336',
  'faint-text': '#515153',
  'key-badge-bg': '#2e2e31',
});

/**
 * The `theme` attribute as a compiler theme: `auto` (and anything unknown)
 * draws with CSS variables, so the page's dark mode applies without a redraw.
 * @param {?string} value
 * @return {string}
 */
export function compilerTheme(value) {
  return value === 'light' || value === 'dark' ? value : 'css-vars';
}

/**
 * Parses an SVG `viewBox`.
 * @param {?string} value
 * @return {?Array<number>} `[x, y, width, height]`, or null if invalid.
 */
export function parseViewBox(value) {
  const n = String(value ?? '').trim().split(/[\s,]+/).map(Number);
  return n.length === 4 && n.every(Number.isFinite) && n[2] > 0 && n[3] > 0 ?
      n :
      null;
}

/**
 * Maps a client point to diagram units for an `<svg>` drawn in `rect` with
 * `viewBox` and the default `preserveAspectRatio="xMidYMid meet"`.
 * @param {number} clientX
 * @param {number} clientY
 * @param {{left: number, top: number, width: number, height: number}} rect
 * @param {!Array<number>} viewBox
 * @return {?{x: number, y: number}} null when the element has no size.
 */
export function clientToDiagram(clientX, clientY, rect, viewBox) {
  const [vx, vy, vw, vh] = viewBox;
  if (!(rect.width > 0 && rect.height > 0)) return null;
  const scale = Math.min(rect.width / vw, rect.height / vh);
  const offsetX = (rect.width - vw * scale) / 2;
  const offsetY = (rect.height - vh * scale) / 2;
  return {
    x: vx + (clientX - rect.left - offsetX) / scale,
    y: vy + (clientY - rect.top - offsetY) / scale,
  };
}

/**
 * Zooms `viewBox` by `factor` (> 1 zooms in) around the diagram point
 * `(cx, cy)`, which stays where it is on screen. Zoom is clamped between the
 * whole diagram × 4 and 1/20 of it.
 * @param {!Array<number>} viewBox
 * @param {!Array<number>} home the viewBox of the whole diagram
 * @param {number} factor
 * @param {number} cx
 * @param {number} cy
 * @return {!Array<number>}
 */
export function zoomViewBox(viewBox, home, factor, cx, cy) {
  const [x, y, w, h] = viewBox;
  const nw = Math.min(home[2] * 4, Math.max(home[2] / 20, w / factor));
  const k = nw / w;
  return [cx - (cx - x) * k, cy - (cy - y) * k, nw, h * k];
}

/**
 * Whether `report` has an error (nothing new can be drawn from it).
 * @param {!Object} report
 * @return {boolean}
 */
function hasError(report) {
  return report.diagnostics.some((d) => d.severity === 'error');
}

/**
 * The trimmed, dedented text of the first `<script type="text/mermaid">`.
 * @param {!Element} host
 * @return {?string}
 */
function inlineSource(host) {
  const script = host.querySelector?.('script[type="text/mermaid"]');
  if (!script) return null;
  const lines =
      script.textContent.replace(/^\s*\n/, '').replace(/\s+$/, '').split('\n');
  const indent = Math.min(...lines.filter((l) => l.trim())
                              .map((l) => l.match(/^[ \t]*/)[0].length));
  return lines.map((l) => l.slice(Number.isFinite(indent) ? indent : 0))
             .join('\n') +
      '\n';
}

let trustedPolicy;
/**
 * Compiler SVG as trusted HTML where Trusted Types are enforced.
 * @param {string} svg
 * @return {string|!TrustedHTML}
 */
function trustedSvg(svg) {
  const tt = globalThis.trustedTypes;
  if (!tt?.createPolicy) return svg;
  // The compiler escapes every string it writes; its output has no scripts,
  // event handlers or links.
  trustedPolicy ??= tt.createPolicy('mermaid-live', {createHTML: (s) => s});
  return trustedPolicy.createHTML(svg);
}

/**
 * The shadow root's stylesheet.
 * @return {string}
 */
function styles() {
  const dark = Object.entries(DARK_TOKENS)
                   .map(([k, v]) => `--mermaid-${k}: ${v};`)
                   .join(' ');
  return `
    :host { display: block; position: relative; outline: none; }
    :host([hidden]) { display: none; }
    @media (prefers-color-scheme: dark) { :host(:not([theme="light"])) { ${
      dark} } }
    .diagram { position: relative; touch-action: none; }
    .diagram > svg { display: block; width: 100%; height: auto; max-width: var(--natural-width, 100%); margin: auto; }
    .diagram.pan-zoom { cursor: grab; overflow: hidden; }
    .focus { position: absolute; inset: 0; pointer-events: none; width: 100%; height: 100%; }
    .focus > * { fill: none; stroke: Highlight; stroke-width: 2; vector-effect: non-scaling-stroke; }
    textarea { box-sizing: border-box; width: 100%; min-height: 8em; font: 13px/1.4 ui-monospace, monospace; }
    .diagnostics { margin: 4px 0; padding: 0; list-style: none; font: 12px/1.4 ui-monospace, monospace; }
    .diagnostics .error { color: #b3261e; }
    .diagnostics .warning { color: #8a6100; }
    .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); }
  `;
}

const Base = globalThis.HTMLElement ?? class {};

/**
 * The event a target fires: `edge-click` / `edge-hover` for edges, else
 * `node-click` / `node-hover`.
 * @param {!Object} hit
 * @param {string} action `click` or `hover`
 * @return {string}
 */
function eventName(hit, action) {
  return `${hit.kind === 'edge' ? 'edge' : 'node'}-${action}`;
}

/** The `<mermaid-live>` element. */
export class MermaidLiveElement extends Base {
  static get observedAttributes() {
    return [
      'code', 'theme', 'streaming', 'pan-zoom', 'editable', 'label', 'edge-hits'
    ];
  }

  constructor() {
    super();
    /** @private {number} */ this.generation_ = 0;
    /** @private {?Object} */ this.report_ = null;
    /** @private {?Array<number>} */ this.home_ = null;
    /** @private {?Array<number>} */ this.view_ = null;
    /** @private {number} */ this.focused_ = -1;
    /** @private {?string} */ this.code_ = null;
    /** @private {?{x: number, y: number, view: !Array<number>}} */ this.drag_ =
        null;
    /** @private {boolean} */ this.dragged_ = false;
    /** @private {?MutationObserver} */ this.observer_ = null;

    const root = this.attachShadow({mode: 'open'});
    root.innerHTML = `<style>${styles()}</style>
      <textarea part="editor" hidden spellcheck="false" aria-label="Mermaid source"></textarea>
      <div class="diagram" part="diagram" role="img"></div>
      <svg class="focus" aria-hidden="true">
        <rect style="display: none"></rect>
        <polygon style="display: none"></polygon>
        <polyline style="display: none"></polyline>
      </svg>
      <ul class="diagnostics" part="diagnostics" hidden></ul>
      <div class="sr" aria-live="polite"></div>`;
    this.diagram_ = root.querySelector('.diagram');
    this.focusRing_ = root.querySelector('.focus');
    this.editor_ = root.querySelector('textarea');
    this.list_ = root.querySelector('.diagnostics');
    this.live_ = root.querySelector('.sr');

    this.diagram_.addEventListener('click', (e) => this.onClick_(e));
    this.diagram_.addEventListener(
        'pointermove', (e) => this.onPointerMove_(e));
    this.diagram_.addEventListener(
        'pointerdown', (e) => this.onPointerDown_(e));
    this.diagram_.addEventListener('pointerup', () => this.drag_ = null);
    this.diagram_.addEventListener('pointercancel', () => this.drag_ = null);
    this.diagram_.addEventListener(
        'wheel', (e) => this.onWheel_(e), {passive: false});
    this.addEventListener('keydown', (e) => this.onKey_(e));
    this.editor_.addEventListener('input', () => {
      this.code_ = this.editor_.value;
      this.scheduleRender_();
    });
  }

  /**
   * Mermaid source; setting it redraws.
   * @return {string}
   */
  get code() {
    return this.code_ ?? this.getAttribute('code') ?? inlineSource(this) ?? '';
  }
  set code(value) {
    this.code_ = String(value ?? '');
    if (!this.editor_.hidden && this.editor_.value !== this.code_)
      this.editor_.value = this.code_;
    this.scheduleRender_();
  }

  /**
   * The last drawn report (kind, size, counts, diagnostics, hit targets).
   * @return {?Object}
   */
  get report() {
    return this.report_;
  }

  /**
   * Resolves when the current source has been drawn (or refused).
   * @return {!Promise<void>}
   */
  get updateComplete() {
    return this.pending_ ?? Promise.resolve();
  }

  connectedCallback() {
    if (!this.observer_ && globalThis.MutationObserver) {
      // A `<script type="text/mermaid">` added or edited later redraws.
      this.observer_ = new MutationObserver(() => {
        if (this.code_ === null && !this.hasAttribute('code'))
          this.scheduleRender_();
      });
      this.observer_.observe(
          this, {childList: true, subtree: true, characterData: true});
    }
    this.syncEditor_();
    this.scheduleRender_();
  }

  disconnectedCallback() {
    this.observer_?.disconnect();
    this.observer_ = null;
  }

  attributeChangedCallback(name, oldValue, newValue) {
    if (oldValue === newValue) return;
    if (name === 'code') this.code_ = null;
    if (name === 'editable') this.syncEditor_();
    if (name === 'pan-zoom') {
      this.diagram_.classList.toggle('pan-zoom', this.hasAttribute('pan-zoom'));
      if (!this.hasAttribute('pan-zoom') && this.home_)
        this.setView_(this.home_);
      return;
    }
    if (name === 'label') {
      this.updateLabel_();
      return;
    }
    this.scheduleRender_();
  }

  /** Resets pan and zoom to the whole diagram. */
  resetView() {
    if (this.home_) this.setView_(this.home_);
  }

  /** @private */
  syncEditor_() {
    const editable = this.hasAttribute('editable');
    this.editor_.hidden = !editable;
    this.list_.hidden = !editable || !this.list_.childElementCount;
    if (editable && this.editor_.value !== this.code)
      this.editor_.value = this.code;
  }

  /** Renders on the next microtask, once per batch of changes. @private */
  scheduleRender_() {
    if (this.scheduled_) return;
    this.scheduled_ = true;
    this.pending_ = Promise.resolve().then(() => {
      this.scheduled_ = false;
      return this.draw_();
    });
  }

  /** @private */
  async draw_() {
    const generation = ++this.generation_;
    const code = this.code;
    let result;
    try {
      result = await render(code, {
        theme: compilerTheme(this.getAttribute('theme')),
        streaming: this.hasAttribute('streaming'),
        edgeHits: this.hasAttribute('edge-hits'),
      });
    } catch (e) {
      if (generation !== this.generation_) return;
      const report = {
        kind: 'unknown',
        drawn: false,
        width: 0,
        height: 0,
        nodeCount: 0,
        edgeCount: 0,
        diagnostics: [{
          code: 'ML000',
          severity: 'error',
          line: 1,
          column: 1,
          message: String(e?.message ?? e),
          suggestedFix: null,
        }],
        hits: [],
      };
      this.showDiagnostics_(report);
      this.dispatch_('error', {diagnostics: report.diagnostics, report});
      return;
    }
    if (generation !== this.generation_) return;  // A newer source won.
    const {svg, report} = result;
    this.showDiagnostics_(report);
    if (report.drawn && svg) {
      // Atomic swap: only a drawn diagram replaces the one on screen.
      this.report_ = report;
      this.diagram_.innerHTML = trustedSvg(svg);
      const el = this.diagram_.firstElementChild;
      el?.setAttribute('aria-hidden', 'true');
      this.diagram_.style.setProperty('--natural-width', `${report.width}px`);
      const home = parseViewBox(el?.getAttribute('viewBox')) ??
          [0, 0, report.width, report.height];
      const keepView = this.view_ && this.home_ &&
          this.hasAttribute('pan-zoom') &&
          home.every((v, i) => v === this.home_[i]);
      this.home_ = home;
      this.setView_(keepView ? this.view_ : home);
      if (this.focused_ >= report.hits.length) this.focused_ = -1;
      this.tabIndex =
          report.hits.length && this.tabIndex < 0 ? 0 : this.tabIndex;
      this.updateFocus_();
      this.updateLabel_();
      this.dispatch_('render', {
        kind: report.kind,
        width: report.width,
        height: report.height,
        nodeCount: report.nodeCount,
        edgeCount: report.edgeCount,
        report,
      });
    }
    if (!report.drawn || hasError(report)) {
      this.dispatch_('error', {diagnostics: report.diagnostics, report});
    }
  }

  /** @private */
  showDiagnostics_(report) {
    this.list_.replaceChildren(...report.diagnostics.map((d) => {
      const li = this.ownerDocument.createElement('li');
      li.className = d.severity;
      li.textContent = `${d.line}:${d.column} ${d.code} ${d.message}` +
          (d.suggestedFix ? ` (try: ${d.suggestedFix})` : '');
      return li;
    }));
    this.list_.hidden =
        !this.hasAttribute('editable') || !report.diagnostics.length;
  }

  /** @private */
  updateLabel_() {
    const r = this.report_;
    const label = this.getAttribute('label') ??
        (r ? `${r.kind} diagram, ${r.nodeCount} nodes, ${r.edgeCount} edges` :
             'Diagram');
    this.diagram_.setAttribute('aria-label', label);
  }

  /** @private */
  setView_(view) {
    this.view_ = view;
    this.diagram_.firstElementChild?.setAttribute('viewBox', view.join(' '));
    this.focusRing_.setAttribute('viewBox', view.join(' '));
    this.positionFocusRing_();
  }

  /** @private */
  positionFocusRing_() {
    const svg = this.diagram_.firstElementChild;
    if (!svg?.getBoundingClientRect) return;
    const box = svg.getBoundingClientRect();
    const host = this.getBoundingClientRect();
    Object.assign(this.focusRing_.style, {
      left: `${box.left - host.left}px`,
      top: `${box.top - host.top}px`,
      width: `${box.width}px`,
      height: `${box.height}px`,
    });
  }

  /**
   * The hit target under a pointer event.
   * @param {!MouseEvent} e
   * @return {?Object}
   * @private
   */
  hitAt_(e) {
    const svg = this.diagram_.firstElementChild;
    if (!this.report_ || !svg?.getBoundingClientRect || !this.view_)
      return null;
    const p = clientToDiagram(
        e.clientX, e.clientY, svg.getBoundingClientRect(), this.view_);
    return p ? hitTest(this.report_.hits, p.x, p.y) : null;
  }

  /** @private */
  onClick_(e) {
    if (this.dragged_) {
      this.dragged_ = false;
      return;
    }
    const hit = this.hitAt_(e);
    if (hit) {
      this.focused_ = this.report_.hits.indexOf(hit);
      this.updateFocus_();
      this.dispatch_(eventName(hit, 'click'), {...hit});
    }
  }

  /** @private */
  onPointerMove_(e) {
    if (this.drag_) {
      const svg = this.diagram_.firstElementChild;
      const rect = svg.getBoundingClientRect();
      const [, , w, h] = this.drag_.view;
      const scale = Math.min(rect.width / w, rect.height / h);
      const dx = (e.clientX - this.drag_.x) / scale;
      const dy = (e.clientY - this.drag_.y) / scale;
      if (Math.abs(dx) + Math.abs(dy) > 2 / scale) this.dragged_ = true;
      const [x, y] = this.drag_.view;
      this.setView_([x - dx, y - dy, w, h]);
      return;
    }
    const hit = this.hitAt_(e);
    if (hit !== this.hovered_) {
      // Leaving a target reports `null` on its kind's event.
      const left = this.hovered_;
      this.hovered_ = hit;
      this.diagram_.style.cursor = hit ? 'pointer' : '';
      const leftEvent = left && eventName(left, 'hover');
      if (leftEvent && (!hit || leftEvent !== eventName(hit, 'hover'))) {
        this.dispatch_(leftEvent, null);
      }
      if (hit) this.dispatch_(eventName(hit, 'hover'), {...hit});
    }
  }

  /** @private */
  onPointerDown_(e) {
    this.dragged_ = false;
    if (!this.hasAttribute('pan-zoom') || !this.view_ || e.button !== 0) return;
    this.drag_ = {x: e.clientX, y: e.clientY, view: this.view_};
    this.diagram_.setPointerCapture?.(e.pointerId);
  }

  /** @private */
  onWheel_(e) {
    if (!this.hasAttribute('pan-zoom') || !this.view_ || !this.home_) return;
    e.preventDefault();
    const svg = this.diagram_.firstElementChild;
    const p = clientToDiagram(
        e.clientX, e.clientY, svg.getBoundingClientRect(), this.view_);
    if (!p) return;
    this.setView_(zoomViewBox(
        this.view_, this.home_, Math.exp(-e.deltaY / 300), p.x, p.y));
  }

  /** Arrow keys move between targets; Enter or Space clicks one. @private */
  onKey_(e) {
    const hits = this.report_?.hits ?? [];
    if (!hits.length) return;
    if (['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp'].includes(e.key)) {
      const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1;
      this.focused_ = this.focused_ < 0 ?
          (step > 0 ? 0 : hits.length - 1) :
          (this.focused_ + step + hits.length) % hits.length;
      this.updateFocus_();
      e.preventDefault();
    } else if ((e.key === 'Enter' || e.key === ' ') && this.focused_ >= 0) {
      const hit = hits[this.focused_];
      this.dispatch_(eventName(hit, 'click'), {...hit});
      e.preventDefault();
    } else if (e.key === 'Escape') {
      this.focused_ = -1;
      this.updateFocus_();
    } else if (e.key === '0' && this.hasAttribute('pan-zoom')) {
      this.resetView();
    }
  }

  /** @private */
  updateFocus_() {
    const [rect, polygon, polyline] = this.focusRing_.children;
    const hit = this.report_?.hits[this.focused_];
    // The ring follows the target's outline when it has one (see
    // `hitContains`).
    const n = hit?.polygon?.length ?? 0;
    const open = hit?.strokeSlop > 0;
    let shape = hit ? rect : null;
    if (hit && n % 2 === 0 && n >= (open ? 4 : 6))
      shape = open ? polyline : polygon;
    for (const el of [rect, polygon, polyline]) {
      el.style.display = el === shape ? '' : 'none';
    }
    if (!hit) return;
    if (shape === rect) {
      for (const [k, v] of Object.entries(
               {x: hit.x, y: hit.y, width: hit.width, height: hit.height})) {
        rect.setAttribute(k, String(v));
      }
    } else {
      const points = [];
      for (let i = 0; i + 1 < n; i += 2) {
        points.push(`${hit.polygon[i]},${hit.polygon[i + 1]}`);
      }
      shape.setAttribute('points', points.join(' '));
    }
    this.live_.textContent = `${hit.kind} ${hit.label || hit.id}`;
    this.positionFocusRing_();
  }

  /** @private */
  dispatch_(type, detail) {
    this.dispatchEvent(
        new CustomEvent(type, {detail, bubbles: true, composed: true}));
  }
}

/**
 * Registers `<mermaid-live>` (or `name`) once.
 * @param {string=} name
 */
export function defineMermaidLive(name = 'mermaid-live') {
  if (globalThis.customElements && !customElements.get(name)) {
    customElements.define(name, class extends MermaidLiveElement {});
  }
}

defineMermaidLive();
