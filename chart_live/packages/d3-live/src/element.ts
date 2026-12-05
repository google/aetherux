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
 * `<d3-live>`: a custom element that runs a D3 v7 script with the D3-Live
 * engine and draws it as SVG in Shadow DOM.
 *
 *     <d3-live theme="auto" selectable edge-hits width="640" height="400">
 *       <script type="text/d3">svg.append('circle')...</script>
 *     </d3-live>
 *
 * Attributes: `code`, `width`, `height`, `theme` (`auto` | `light` | `dark` |
 * `css-vars`), `label`, `edge-hits` (edges are click, hover, and keyboard
 * targets), `selectable`, `multi-select`, `selected-marks` (JSON array or
 * comma-separated ids), `pan-zoom`, `editable`, `streaming`.
 *
 * Events: `d3-render`, `d3-error`, `d3-emit`, `d3-mark-click`,
 * `d3-mark-hover`, `d3-edge-click`, `d3-edge-hover`, `d3-select`, `d3-zoom`,
 * `d3-brush`, `d3-change` (editor). Pick events carry `{id, kind, label,
 * tooltip, from, to, datum}`; hover events report `null` on leave.
 *
 * Keyboard: arrows, Home, and End move focus between targets; Enter or Space
 * activates (Shift toggles with `multi-select`); Escape clears; `0` resets
 * pan and zoom. The last good chart stays on screen when new code fails
 * (atomic swap), so streaming and editing never flash an error.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {
  compile,
  dispatch as dispatchSceneEvent,
  drop,
  isChunkLoaded,
  preloadChunks,
  requiredChunks,
  step,
  type DispatchResult,
  type InputEventSpec,
} from './engine';
import {
  announcement,
  applySelection,
  brushSelection,
  clientToChart,
  createLiveRegion,
  createRingLayer,
  focusOrder,
  isEdge,
  isInteractive,
  nextFocusIndex,
  OVERLAY_CSS,
  parseIdList,
  parseViewBox,
  pickDetail,
  renderRings,
  type SelectMode,
  type SelectSource,
  zoomViewBox,
} from './interaction';
import {darkTokenCss} from './theme';
import type {D3BehaviorEntry, D3Diagnostic, D3PickRegion, D3Scene} from './vdom';

let nextElementSeq = 0;

const BaseHtmlElement: typeof HTMLElement =
  typeof HTMLElement !== 'undefined'
    ? HTMLElement
    : (class {} as unknown as typeof HTMLElement);

const DRAG_THRESHOLD_PX = 3;

const STYLE = [
  ':host{display:inline-block;position:relative;user-select:none;color:var(--chart-text,#18181b)}',
  `:host([theme="dark"]){${darkTokenCss()}}`,
  `@media (prefers-color-scheme: dark){:host(:not([theme])),:host([theme="auto"]){${darkTokenCss()}}}`,
  ':host(:focus-visible){outline:2px solid var(--chart-focus-ring,#2563eb);outline-offset:2px}',
  '.wrap{position:relative;width:100%;height:100%;background:var(--chart-bg,transparent);border-radius:inherit}',
  '.stage svg{display:block;max-width:100%;height:auto}',
  '.tip{position:absolute;pointer-events:none;padding:4px 8px;border-radius:6px;font:12px/1.3 sans-serif;background:rgba(15,23,42,0.92);color:#f8fafc;white-space:pre-line;display:none;z-index:2}',
  '.editor{display:none;width:100%;box-sizing:border-box;min-height:8em;font:12px/1.4 ui-monospace,monospace;margin-top:6px}',
  ':host([editable]) .editor{display:block}',
  '.diags{display:none;margin:4px 0 0;padding-left:1.2em;font:12px/1.4 sans-serif;color:#dc2626}',
  ':host([editable]) .diags:not(:empty){display:block}',
  OVERLAY_CSS,
].join('\n');

type Gesture =
  | {kind: 'drag'; targetId: string; last: {x: number; y: number}; moved: boolean}
  | {kind: 'brush'; behavior: D3BehaviorEntry; start: {x: number; y: number}; moved: boolean}
  | {kind: 'zoom-pan'; lastClient: {x: number; y: number}; scale: number; moved: boolean}
  | {kind: 'view-pan'; startClient: {x: number; y: number}; view: [number, number, number, number]; moved: boolean};

export class D3LiveElement extends BaseHtmlElement {
  static get observedAttributes(): string[] {
    return [
      'width',
      'height',
      'theme',
      'code',
      'label',
      'edge-hits',
      'selected-marks',
      'streaming',
    ];
  }

  private readonly sceneId = `d3-el-${++nextElementSeq}`;
  private readonly wrap: HTMLDivElement | null = null;
  private readonly stage: HTMLDivElement | null = null;
  private readonly tooltipBox: HTMLDivElement | null = null;
  private readonly rings: SVGSVGElement | null = null;
  private readonly live: HTMLElement | null = null;
  private readonly editor: HTMLTextAreaElement | null = null;
  private readonly diagList: HTMLUListElement | null = null;
  private chartData: unknown = [];
  private chartState: Record<string, unknown> = {};
  private codeOverride: string | null = null;
  private scene: D3Scene | null = null;
  private selected: string[] = [];
  private focusedId: string | null = null;
  private hoveredId: string | null = null;
  private gesture: Gesture | null = null;
  private suppressClick = false;
  private home: [number, number, number, number] | null = null;
  private view: [number, number, number, number] | null = null;
  private rafHandle = 0;
  private hoverRaf = 0;
  private pendingHover: {x: number; y: number} | null = null;
  private renderTimer: ReturnType<typeof setTimeout> | null = null;
  private renderGen = 0;
  private lastTickMs = 0;
  private resizeObserver: ResizeObserver | null = null;

  constructor() {
    super();
    if (typeof this.attachShadow !== 'function') return;
    const sr = this.attachShadow({mode: 'open'});
    const styleEl = document.createElement('style');
    styleEl.textContent = STYLE;
    const wrap = document.createElement('div');
    wrap.className = 'wrap';
    wrap.setAttribute('part', 'container');
    const stage = document.createElement('div');
    stage.className = 'stage';
    stage.setAttribute('role', 'img');
    const rings = createRingLayer(document);
    const tip = document.createElement('div');
    tip.className = 'tip';
    tip.setAttribute('part', 'tooltip');
    const live = createLiveRegion(document);
    wrap.append(stage, rings, tip, live);
    const editor = document.createElement('textarea');
    editor.className = 'editor';
    editor.setAttribute('part', 'editor');
    editor.setAttribute('aria-label', 'D3 chart source');
    editor.spellcheck = false;
    const diags = document.createElement('ul');
    diags.className = 'diags';
    diags.setAttribute('part', 'diagnostics');
    sr.append(styleEl, wrap, editor, diags);
    this.wrap = wrap;
    this.stage = stage;
    this.rings = rings;
    this.tooltipBox = tip;
    this.live = live;
    this.editor = editor;
    this.diagList = diags;
    editor.addEventListener('input', () => {
      this.codeOverride = editor.value;
      this.fire('d3-change', {code: editor.value});
      this.scheduleRender(150);
    });
    this.bindDomInteractions(wrap);
  }

  get data(): unknown {
    return this.chartData;
  }

  set data(next: unknown) {
    this.chartData = next;
    this.renderChart();
  }

  get state(): Record<string, unknown> {
    return this.chartState;
  }

  set state(next: Record<string, unknown>) {
    this.chartState = next ?? {};
    this.renderChart();
  }

  /** The chart source: the editor's or a set value, else `code`, else the element's text. */
  get code(): string {
    return (
      this.codeOverride ??
      this.getAttribute('code') ??
      (this.textContent || '').trim()
    );
  }

  set code(next: string) {
    this.codeOverride = String(next ?? '');
    if (this.editor && this.editor.value !== this.codeOverride) {
      this.editor.value = this.codeOverride;
    }
    this.scheduleRender(this.hasAttribute('streaming') ? 60 : 0);
  }

  /** The current scene's picks (hit targets). */
  get picks(): readonly D3PickRegion[] {
    return this.scene?.picks ?? [];
  }

  /** Selected pick ids, in selection order. */
  get selectedMarks(): string[] {
    return this.selected.slice();
  }

  set selectedMarks(ids: readonly string[]) {
    this.setSelection(ids, {mode: 'replace', source: 'api', silent: true});
  }

  /**
   * Changes the selection and fires `d3-select` (unless `silent`).
   * @return the new selection
   */
  setSelection(
    ids: readonly string[] | string,
    opts: {mode?: SelectMode; source?: SelectSource; silent?: boolean} = {},
  ): string[] {
    const list = typeof ids === 'string' ? parseIdList(ids) : ids.map(String);
    const mode = opts.mode ?? 'replace';
    const next = applySelection(this.selected, list, mode);
    const changed =
      next.length !== this.selected.length ||
      next.some((id, i) => id !== this.selected[i]);
    this.selected = next;
    this.updateRings();
    if (changed && !opts.silent) {
      const byId = new Map(this.picks.map((p) => [p.id, p]));
      const primary = next.length ? byId.get(next[next.length - 1]) : undefined;
      this.fire('d3-select', {
        ids: next.slice(),
        primaryId: primary?.id ?? '',
        source: opts.source ?? 'api',
        picks: next
          .map((id) => byId.get(id))
          .filter((p): p is D3PickRegion => Boolean(p))
          .map(pickDetail),
      });
      if (primary && this.live) {
        this.live.textContent = announcement(primary, true);
      }
    }
    return next.slice();
  }

  /** Moves keyboard focus to `id` (or clears it with null). */
  focusMark(id: string | null): void {
    this.focusedId = id;
    this.updateRings();
    const p = id !== null ? this.picks.find((x) => x.id === id) : undefined;
    if (p && this.live) {
      this.live.textContent = announcement(p, this.selected.includes(p.id));
    }
  }

  /**
   * Compiles `code` (with this element's data, state, size and theme) without
   * touching the shown chart: `{ok, diagnostics, pickIds}`. AI editing uses it
   * to check candidates before swapping them in.
   */
  validateCode(code: string, data: unknown = this.chartData): {
    ok: boolean;
    diagnostics: D3Diagnostic[];
    pickIds: string[];
    svg?: string;
  } {
    const probe = `${this.sceneId}-probe`;
    const res = compile({
      sceneId: probe,
      code,
      data,
      state: this.chartState,
      width: Number(this.getAttribute('width')) || 360,
      height: Number(this.getAttribute('height')) || 240,
      theme: this.engineTheme(),
      includeSvg: true,
    });
    drop(probe);
    return {
      ok: res.ok && !res.diagnostics.some((d) => d.severity === 'error'),
      diagnostics: res.diagnostics.slice(),
      pickIds: res.scene?.picks.map((p) => p.id) ?? [],
      ...(res.svg ? {svg: res.svg} : {}),
    };
  }

  /** Async variant of `validateCode` that preloads any required specialist chunks first. */
  async validateCodeAsync(
    code: string,
    data: unknown = this.chartData,
  ): Promise<{
    ok: boolean;
    diagnostics: D3Diagnostic[];
    pickIds: string[];
    svg?: string;
  }> {
    await preloadChunks(code);
    return this.validateCode(code, data);
  }

  /** SVG markup for `code` and `data` without touching the shown chart (null on failure). */
  renderSvg(code: string, data: unknown = this.chartData): string | null {
    const v = this.validateCode(code, data);
    return v.ok ? (v.svg ?? null) : null;
  }

  private engineTheme(): string {
    const raw = (this.getAttribute('theme') || 'auto').trim().toLowerCase();
    return raw === 'light' || raw === 'dark' ? raw : 'css-vars';
  }

  /** Restores the whole chart after `pan-zoom` panning or zooming. */
  resetView(): void {
    if (this.home) this.setView(this.home);
  }

  connectedCallback(): void {
    if (!this.hasAttribute('tabindex')) this.tabIndex = 0;
    if (this.editor && !this.editor.value) this.editor.value = this.code;
    this.selected = parseIdList(this.getAttribute('selected-marks'));
    if (typeof ResizeObserver !== 'undefined' && !this.resizeObserver) {
      this.resizeObserver = new ResizeObserver(() => this.updateRings());
      this.resizeObserver.observe(this);
    }
    this.renderChart();
  }

  disconnectedCallback(): void {
    this.renderGen++;
    if (this.rafHandle && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(this.rafHandle);
      this.rafHandle = 0;
    }
    if (this.renderTimer) clearTimeout(this.renderTimer);
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    drop(this.sceneId);
  }

  attributeChangedCallback(name: string): void {
    if (name === 'selected-marks') {
      this.selected = parseIdList(this.getAttribute('selected-marks'));
      this.updateRings();
      return;
    }
    if (name === 'label') {
      this.updateLabel();
      return;
    }
    if (name === 'edge-hits') return;
    if (this.isConnected) {
      this.scheduleRender(this.hasAttribute('streaming') ? 60 : 0);
    }
  }

  private scheduleRender(delayMs: number): void {
    if (this.renderTimer) clearTimeout(this.renderTimer);
    if (delayMs <= 0) {
      this.renderTimer = null;
      this.renderChart();
      return;
    }
    this.renderTimer = setTimeout(() => {
      this.renderTimer = null;
      this.renderChart();
    }, delayMs);
  }

  renderChart(): void {
    if (!this.stage) return;
    const gen = ++this.renderGen;
    const width = Number(this.getAttribute('width')) || 360;
    const height = Number(this.getAttribute('height')) || 240;
    const theme = this.engineTheme();
    const code = this.code;
    if (!code) {
      this.stage.textContent = '';
      this.scene = null;
      this.updateRings();
      return;
    }

    const missing = requiredChunks(code).filter((id) => !isChunkLoaded(id));
    if (missing.length > 0) {
      preloadChunks(missing).then(
        () => {
          if (gen !== this.renderGen || !this.isConnected) return;
          this.compileAndSwap(code, width, height, theme);
        },
        (err: unknown) => {
          if (gen !== this.renderGen || !this.isConnected) return;
          const diag: D3Diagnostic = {
            code: 'DL305',
            severity: 'error',
            message: `Failed to load D3-Live chunks (${missing.join(', ')}): ${String(
              err instanceof Error ? err.message : err,
            )}`,
            hint: 'Serve d3-live-chunk-*.min.mjs alongside d3-live-element.min.mjs.',
          };
          this.showDiagnostics([diag]);
          this.fire('d3-error', {
            diagnostics: [diag],
            streaming: this.hasAttribute('streaming'),
          });
        },
      );
      return;
    }
    this.compileAndSwap(code, width, height, theme);
  }

  private compileAndSwap(
    code: string,
    width: number,
    height: number,
    theme: string,
  ): void {
    const res = compile({
      sceneId: this.sceneId,
      code,
      data: this.chartData,
      state: this.chartState,
      width,
      height,
      theme,
      includeSvg: true,
    });
    this.showDiagnostics(res.diagnostics);

    if (!res.ok || !res.scene) {
      // Atomic swap: the last good chart (and its engine session) stays.
      this.fire('d3-error', {
        diagnostics: res.diagnostics,
        streaming: this.hasAttribute('streaming'),
      });
      return;
    }
    this.applyRenderedSvg(res.svg ?? '', res.scene, true);
    this.fire('d3-render', {
      width: res.scene.width,
      height: res.scene.height,
      pickCount: res.scene.picks.length,
      diagnostics: res.diagnostics,
    });
    for (const em of res.emitted) this.fire('d3-emit', em);
    if (res.scene.tweens.length > 0 || res.scene.hasTimers) {
      this.scheduleAnimationLoop();
    }
  }

  private showDiagnostics(diags: readonly D3Diagnostic[]): void {
    if (!this.diagList) return;
    this.diagList.replaceChildren(
      ...diags.map((d) => {
        const li = document.createElement('li');
        li.textContent = `${d.code}: ${d.message}${d.hint ? ` (${d.hint})` : ''}`;
        return li;
      }),
    );
  }

  private applyRenderedSvg(svgMarkup: string, scene: D3Scene, fresh = false): void {
    if (!this.stage) return;
    this.scene = scene;
    if (svgMarkup) {
      const doc = new DOMParser().parseFromString(svgMarkup, 'image/svg+xml');
      const parsedSvg = doc.documentElement;
      if (parsedSvg && parsedSvg.tagName.toLowerCase() === 'svg') {
        this.stage.replaceChildren(document.importNode(parsedSvg, true));
      }
    }
    const svg = this.chartSvg();
    const vb = svg ? parseViewBox(svg.getAttribute('viewBox')) : null;
    if (fresh || !this.home) {
      this.home = vb;
      if (fresh) this.view = null;
    }
    if (this.view && svg) svg.setAttribute('viewBox', this.view.join(' '));
    this.updateLabel();
    if (this.tooltipBox) {
      if (scene.tooltip?.visible) {
        this.tooltipBox.style.display = 'block';
        this.tooltipBox.style.left = `${scene.tooltip.x}px`;
        this.tooltipBox.style.top = `${scene.tooltip.y}px`;
        this.tooltipBox.textContent = scene.tooltip.text;
      } else {
        this.tooltipBox.style.display = 'none';
      }
    }
    this.updateRings();
  }

  private applyResult(out: DispatchResult): void {
    if (out.mutated && out.svg) {
      this.applyRenderedSvg(out.svg, out.scene);
    } else {
      this.scene = out.scene;
    }
    for (const em of out.emitted) this.fire('d3-emit', em);
    if (out.scene.tweens.length > 0 || out.scene.hasTimers) {
      this.scheduleAnimationLoop();
    }
  }

  private updateLabel(): void {
    if (!this.stage) return;
    const n = this.picks.length;
    const label =
      this.getAttribute('label') ??
      (n ? `D3 chart, ${n} interactive ${n === 1 ? 'mark' : 'marks'}` : 'D3 chart');
    this.stage.setAttribute('aria-label', label);
  }

  private chartSvg(): SVGSVGElement | null {
    return (this.stage?.querySelector('svg') as SVGSVGElement | null) ?? null;
  }

  private updateRings(): void {
    if (!this.rings || !this.wrap) return;
    renderRings(
      this.rings,
      this.chartSvg(),
      this.wrap,
      this.picks,
      this.selected,
      this.focusedId,
    );
  }

  private setView(view: [number, number, number, number]): void {
    this.view = view;
    this.chartSvg()?.setAttribute('viewBox', view.join(' '));
    this.updateRings();
  }

  private scheduleAnimationLoop(): void {
    if (this.rafHandle || typeof requestAnimationFrame !== 'function') return;
    this.lastTickMs =
      typeof performance !== 'undefined' ? performance.now() : Date.now();
    const tick = (now: number) => {
      const dt = Math.min(64, Math.max(1, now - this.lastTickMs));
      this.lastTickMs = now;
      this.rafHandle = 0;
      const out = step(this.sceneId, dt, {includeSvg: true});
      this.applyResult(out);
      if (out.scene.tweens.length > 0 || out.scene.hasTimers) {
        this.rafHandle = requestAnimationFrame(tick);
      }
    };
    this.rafHandle = requestAnimationFrame(tick);
  }

  private fire(type: string, detail: unknown): void {
    this.dispatchEvent(
      new CustomEvent(type, {detail, bubbles: true, composed: true}),
    );
  }

  private edgeHits(): boolean {
    return this.hasAttribute('edge-hits');
  }

  private selectable(): boolean {
    return this.hasAttribute('selectable') || this.hasAttribute('multi-select');
  }

  private behavior(kind: D3BehaviorEntry['kind']): D3BehaviorEntry | undefined {
    return this.scene?.behaviors.find((b) => b.kind === kind);
  }

  private send(ev: InputEventSpec): DispatchResult | null {
    if (!this.scene) return null;
    try {
      return dispatchSceneEvent(this.sceneId, ev, {includeSvg: true});
    } catch {
      return null;
    }
  }

  private chartPoint(ev: {clientX: number; clientY: number}): {x: number; y: number} | null {
    const svg = this.chartSvg();
    if (!svg) return null;
    const vb = parseViewBox(svg.getAttribute('viewBox')) ?? [0, 0, this.scene?.width ?? 1, this.scene?.height ?? 1];
    return clientToChart(ev.clientX, ev.clientY, svg.getBoundingClientRect(), vb);
  }

  private svgScale(): number {
    const svg = this.chartSvg();
    const vb = svg ? parseViewBox(svg.getAttribute('viewBox')) : null;
    if (!svg || !vb) return 1;
    const r = svg.getBoundingClientRect();
    return Math.min(r.width / vb[2], r.height / vb[3]) || 1;
  }

  /** Reports a pick as a target (or null when edges are not targets here). */
  private target(hit: D3PickRegion | null): D3PickRegion | null {
    return hit && isInteractive(hit, this.edgeHits()) ? hit : null;
  }

  private activate(p: D3PickRegion, toggle: boolean, source: SelectSource): void {
    this.fire(isEdge(p) ? 'd3-edge-click' : 'd3-mark-click', pickDetail(p));
    if (this.selectable()) {
      const multi = this.hasAttribute('multi-select');
      this.setSelection([p.id], {mode: multi && toggle ? 'toggle' : 'replace', source});
    }
  }

  private updateHover(hit: D3PickRegion | null): void {
    const id = hit?.id ?? null;
    if (id === this.hoveredId) return;
    const prev = this.hoveredId !== null ? this.picks.find((p) => p.id === this.hoveredId) : undefined;
    this.hoveredId = id;
    if (this.stage) this.stage.style.cursor = hit ? 'pointer' : '';
    const prevType = prev ? (isEdge(prev) ? 'd3-edge-hover' : 'd3-mark-hover') : null;
    const nextType = hit ? (isEdge(hit) ? 'd3-edge-hover' : 'd3-mark-hover') : null;
    if (prevType && prevType !== nextType) this.fire(prevType, null);
    if (hit && nextType) this.fire(nextType, pickDetail(hit));
  }

  private bindDomInteractions(wrap: HTMLDivElement): void {
    wrap.addEventListener('click', (ev) => {
      if (this.suppressClick) {
        this.suppressClick = false;
        return;
      }
      const pt = this.chartPoint(ev);
      if (!pt) return;
      const out = this.send({type: 'click', x: pt.x, y: pt.y});
      if (!out) return;
      this.applyResult(out);
      const hit = this.target(out.hit);
      if (hit) {
        this.focusedId = hit.id;
        this.activate(hit, ev.shiftKey || ev.metaKey || ev.ctrlKey, 'pointer');
        this.updateRings();
      } else if (this.selectable() && this.selected.length) {
        this.setSelection([], {mode: 'clear', source: 'pointer'});
      }
    });

    wrap.addEventListener('pointerdown', (ev) => {
      if (ev.button !== 0 || !this.scene) return;
      const pt = this.chartPoint(ev);
      if (!pt) return;
      const hit = this.target(
        this.scene.picks.length ? this.send({type: 'pointerdown', x: pt.x, y: pt.y})?.hit ?? null : null,
      );
      const brush = this.behavior('brush');
      if (hit && this.behavior('drag')) {
        this.gesture = {kind: 'drag', targetId: hit.nodeId, last: pt, moved: false};
      } else if (brush) {
        this.gesture = {kind: 'brush', behavior: brush, start: pt, moved: false};
      } else if (this.behavior('zoom')) {
        this.gesture = {kind: 'zoom-pan', lastClient: {x: ev.clientX, y: ev.clientY}, scale: this.svgScale(), moved: false};
      } else if (this.hasAttribute('pan-zoom') && (this.view ?? this.home)) {
        this.gesture = {
          kind: 'view-pan',
          startClient: {x: ev.clientX, y: ev.clientY},
          view: (this.view ?? this.home)!,
          moved: false,
        };
      } else {
        return;
      }
      wrap.setPointerCapture?.(ev.pointerId);
    });

    wrap.addEventListener('pointermove', (ev) => {
      const g = this.gesture;
      if (g) {
        this.continueGesture(g, ev);
        return;
      }
      const pt = this.chartPoint(ev);
      if (!pt) return;
      this.pendingHover = pt;
      if (this.hoverRaf) return;
      const flush = () => {
        this.hoverRaf = 0;
        const p = this.pendingHover;
        this.pendingHover = null;
        if (!p) return;
        const out = this.send({type: 'pointermove', x: p.x, y: p.y});
        if (!out) return;
        this.applyResult(out);
        this.updateHover(this.target(out.hit));
      };
      if (typeof requestAnimationFrame === 'function') {
        this.hoverRaf = requestAnimationFrame(flush);
      } else {
        flush();
      }
    });

    const endGesture = (ev: PointerEvent) => {
      const g = this.gesture;
      if (!g) return;
      this.gesture = null;
      wrap.releasePointerCapture?.(ev.pointerId);
      if (g.kind === 'drag' && g.moved) {
        const pt = this.chartPoint(ev) ?? g.last;
        const out = this.send({type: 'dragend', x: pt.x, y: pt.y, targetId: g.targetId});
        if (out) this.applyResult(out);
      }
      if (g.moved) this.suppressClick = true;
    };
    wrap.addEventListener('pointerup', endGesture);
    wrap.addEventListener('pointercancel', endGesture);

    wrap.addEventListener('pointerleave', () => {
      if (this.gesture) return;
      if (this.hoveredId !== null) {
        const p = this.picks.find((x) => x.id === this.hoveredId);
        const out = p ? this.send({type: 'pointerleave', targetId: p.nodeId}) : null;
        if (out) this.applyResult(out);
      }
      this.updateHover(null);
    });

    wrap.addEventListener(
      'wheel',
      (ev) => {
        const pt = this.chartPoint(ev);
        if (!pt) return;
        if (this.behavior('zoom')) {
          ev.preventDefault();
          const dk = Math.exp(-ev.deltaY / 300);
          const out = this.send({type: 'zoom', cx: pt.x, cy: pt.y, dk});
          if (out) {
            this.applyResult(out);
            this.fireZoom();
          }
        } else if (this.hasAttribute('pan-zoom') && this.home) {
          ev.preventDefault();
          this.setView(zoomViewBox(this.view ?? this.home, this.home, Math.exp(-ev.deltaY / 300), pt.x, pt.y));
        }
      },
      {passive: false},
    );

    this.addEventListener('keydown', (ev) => this.onKey(ev));
  }

  private continueGesture(g: Gesture, ev: PointerEvent): void {
    if (g.kind === 'view-pan') {
      const s = this.svgScale();
      const dx = (ev.clientX - g.startClient.x) / s;
      const dy = (ev.clientY - g.startClient.y) / s;
      if (Math.abs(dx) + Math.abs(dy) > DRAG_THRESHOLD_PX / s) g.moved = true;
      this.setView([g.view[0] - dx, g.view[1] - dy, g.view[2], g.view[3]]);
      return;
    }
    if (g.kind === 'zoom-pan') {
      const dxc = ev.clientX - g.lastClient.x;
      const dyc = ev.clientY - g.lastClient.y;
      if (!g.moved && Math.abs(dxc) + Math.abs(dyc) < DRAG_THRESHOLD_PX) return;
      g.moved = true;
      g.lastClient = {x: ev.clientX, y: ev.clientY};
      const out = this.send({type: 'zoom', dk: 1, dx: dxc / g.scale, dy: dyc / g.scale});
      if (out) {
        this.applyResult(out);
        this.fireZoom();
      }
      return;
    }
    const pt = this.chartPoint(ev);
    if (!pt) return;
    if (g.kind === 'brush') {
      if (!g.moved && Math.abs(pt.x - g.start.x) + Math.abs(pt.y - g.start.y) < DRAG_THRESHOLD_PX) return;
      g.moved = true;
      const selection = brushSelection(g.behavior.brushAxis, g.start, pt);
      const out = this.send({type: 'brush', selection});
      if (out) {
        this.applyResult(out);
        this.fire('d3-brush', {selection});
      }
      return;
    }
    const dx = pt.x - g.last.x;
    const dy = pt.y - g.last.y;
    if (!g.moved) {
      if (Math.abs(dx) + Math.abs(dy) < DRAG_THRESHOLD_PX) return;
      g.moved = true;
      const start = this.send({type: 'dragstart', x: g.last.x, y: g.last.y, targetId: g.targetId});
      if (start) this.applyResult(start);
    }
    g.last = pt;
    const out = this.send({type: 'drag', x: pt.x, y: pt.y, dx, dy, targetId: g.targetId});
    if (out) this.applyResult(out);
  }

  private fireZoom(): void {
    const t = this.behavior('zoom')?.zoomTransform;
    if (t) this.fire('d3-zoom', {k: t.k, x: t.x, y: t.y});
  }

  private onKey(ev: KeyboardEvent): void {
    if (ev.target === this.editor || ev.composedPath?.()[0] === this.editor) return;
    const order = focusOrder(this.picks, this.edgeHits());
    const cur = this.focusedId === null ? -1 : order.findIndex((p) => p.id === this.focusedId);
    const next = nextFocusIndex(order.length, cur, ev.key);
    if (next !== null) {
      this.focusMark(order[next].id);
      ev.preventDefault();
      return;
    }
    if ((ev.key === 'Enter' || ev.key === ' ') && cur >= 0) {
      const p = order[cur];
      const out = this.send({type: 'click', targetId: p.nodeId});
      if (out) this.applyResult(out);
      this.activate(p, ev.shiftKey, 'keyboard');
      ev.preventDefault();
    } else if (ev.key === 'Escape') {
      this.focusMark(null);
      if (this.selectable() && this.selected.length) {
        this.setSelection([], {mode: 'clear', source: 'keyboard'});
      }
    } else if (ev.key === '0' && (this.hasAttribute('pan-zoom') || this.behavior('zoom'))) {
      this.resetView();
      if (this.behavior('zoom')) {
        const out = this.send({type: 'zoom', k: 1, x: 0, y: 0});
        if (out) {
          this.applyResult(out);
          this.fireZoom();
        }
      }
    }
  }
}

export function defineD3LiveElement(tagName = 'd3-live'): void {
  if (typeof customElements !== 'undefined' && !customElements.get(tagName)) {
    customElements.define(tagName, class extends D3LiveElement {});
  }
}

defineD3LiveElement();
