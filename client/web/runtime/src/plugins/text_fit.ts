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

// client/web/runtime/src/plugins/text_fit.ts
//
// Lazy chunk for text truncation and font sizing that CSS can't express
// (`TextStyle.truncation`, `UINode.truncation_indicator`,
// `TextStyle.auto_size`). The SSR renders the full text (for crawlers and
// assistive tech) and stamps `ae-fit` with a JSON spec:
//
//   {"t": "end" | "start" | "middle" | "word",  // the cut, when there is one
//    "l": lines,                                 // the line limit
//    "a": [min, max, step], "c": [sizes]}        // auto-size, px
//
// plus, for a custom indicator ("…more"), a `<template ae-fit-i>` holding it
// as real markup (its run actions stay clickable). This chunk shrinks the font
// to the largest size that fits, then cuts the text at the largest length
// that fits, re-running when the element's width changes. The cut keeps the
// element structure (styled runs, attachments) of the text it keeps. Nothing
// is evaluated: the spec is data (CSP-safe).
//
// A plain end cut with "…" stays pure CSS (`line-clamp`) and never loads this
// chunk. The SSR emits a cut only for static text: rewriting a bound slot's
// DOM would fight its updates, so bound text keeps the CSS end cut.

import {AE} from '../constants';

/** The parsed `ae-fit` attribute. */
export interface FitSpec {
  t?: 'end' | 'start' | 'middle' | 'word';
  l?: number;
  a?: [number, number, number];
  c?: number[];
}

/** Layout queries, swappable for tests (jsdom does no layout). */
export interface FitMeasure {
  /** Lines `el`'s content occupies. */
  lines(el: HTMLElement): number;
  /** Whether `el`'s content overflows its box horizontally. */
  overflowsX(el: HTMLElement): boolean;
  /** Whether `el`'s content overflows its box at all. */
  overflows(el: HTMLElement): boolean;
}

const ELLIPSIS = '\u2026';
const ELEMENT_NODE = 1;
const TEXT_NODE = 3;
/** Most auto-size steps tried, so a bad spec can't stall the page. */
const MAX_SIZES = 256;

/** Counts lines from the content's client rects: a rect starting below the current line's
 * bottom starts a new line. */
function rectLines(el: HTMLElement): number {
  const range = el.ownerDocument.createRange();
  range.selectNodeContents(el);
  const rects = Array.from(range.getClientRects())
    .filter((r) => r.width > 0 || r.height > 0)
    .sort((a, b) => a.top - b.top);
  let lines = 0;
  let bottom = -Infinity;
  for (const r of rects) {
    if (r.top >= bottom - 1) {
      lines++;
      bottom = r.bottom;
    } else {
      bottom = Math.max(bottom, r.bottom);
    }
  }
  return lines;
}

let measure: FitMeasure = {
  lines: rectLines,
  overflowsX: (el) => el.scrollWidth > el.clientWidth + 0.5,
  overflows: (el) =>
    el.scrollWidth > el.clientWidth + 0.5 ||
    el.scrollHeight > el.clientHeight + 0.5,
};

/** Replaces the layout queries (tests); returns the previous ones. */
export function setTextFitMeasure(m: FitMeasure): FitMeasure {
  const prev = measure;
  measure = m;
  return prev;
}

interface FitState {
  spec: FitSpec;
  /** The server-rendered content, without the indicator template. */
  original: Node[];
  indicator: DocumentFragment | null;
  /** The indicator template's `ae-runs` (a bound indicator's runs), for `setFitIndicator`. */
  indicatorRuns: string | null;
  width: number;
}

const states = new WeakMap<HTMLElement, FitState>();

export function parseFitSpec(raw: string | null): FitSpec | null {
  if (!raw) return null;
  try {
    const v = JSON.parse(raw);
    if (!v || typeof v !== 'object') return null;
    const spec: FitSpec = {};
    if (['end', 'start', 'middle', 'word'].includes(v.t)) spec.t = v.t;
    if (Number.isInteger(v.l) && v.l > 0) spec.l = v.l;
    const nums = (a: unknown) =>
      Array.isArray(a) && a.every((n) => Number.isFinite(n) && n > 0);
    if (nums(v.a) && v.a.length === 3) spec.a = v.a;
    if (nums(v.c) && v.c.length > 0) spec.c = v.c;
    return spec;
  } catch (_) {
    return null;
  }
}

/** Takes `el`'s content and indicator template the first time it is fitted. */
function stateOf(el: HTMLElement): FitState | null {
  let st = states.get(el);
  if (st) return st;
  const spec = parseFitSpec(el.getAttribute(AE.ATTR_FIT));
  if (!spec) return null;
  let indicator: DocumentFragment | null = null;
  let indicatorRuns: string | null = null;
  const original: Node[] = [];
  for (const n of Array.from(el.childNodes)) {
    const tpl = n as HTMLTemplateElement;
    if (
      n.nodeType === ELEMENT_NODE &&
      tpl.tagName === 'TEMPLATE' &&
      tpl.hasAttribute(AE.ATTR_FIT_INDICATOR)
    ) {
      indicator = tpl.content;
      indicatorRuns = tpl.getAttribute(AE.ATTR_RUNS);
      el.removeChild(n);
    } else {
      original.push(n.cloneNode(true));
    }
  }
  st = {spec, original, indicator, indicatorRuns, width: -1};
  states.set(el, st);
  return st;
}

/** Text length in UTF-16 units of `nodes`, an inline image counting as one. */
function unitsOf(nodes: Node[]): number {
  let n = 0;
  const walk = (node: Node) => {
    if (node.nodeType === TEXT_NODE) n += (node as Text).data.length;
    else if ((node as Element).tagName === 'IMG') n += 1;
    else node.childNodes.forEach(walk);
  };
  nodes.forEach(walk);
  return n;
}

/** The flattened text of `nodes` (an inline image as U+FFFC). */
function textOf(nodes: Node[]): string {
  let s = '';
  const walk = (node: Node) => {
    if (node.nodeType === TEXT_NODE) s += (node as Text).data;
    else if ((node as Element).tagName === 'IMG') s += '\uFFFC';
    else node.childNodes.forEach(walk);
  };
  nodes.forEach(walk);
  return s;
}

const isLowSurrogate = (c: number) => c >= 0xdc00 && c <= 0xdfff;

/** Clones of `nodes` keeping only the units in `[from, to)`, with emptied elements dropped
 * and surrogate pairs kept whole. */
function keepRange(nodes: Node[], from: number, to: number): Node[] {
  let offset = 0;
  // Returns whether `node` keeps any content.
  const trim = (node: Node): boolean => {
    if (node.nodeType === TEXT_NODE) {
      const t = node as Text;
      const len = t.data.length;
      let s = Math.max(from - offset, 0);
      let e = Math.min(to - offset, len);
      offset += len;
      if (s > 0 && s < len && isLowSurrogate(t.data.charCodeAt(s))) s++;
      if (e > 0 && e < len && isLowSurrogate(t.data.charCodeAt(e))) e--;
      if (e <= s) return false;
      t.data = t.data.slice(s, e);
      return true;
    }
    if ((node as Element).tagName === 'IMG') {
      const keep = offset >= from && offset < to;
      offset += 1;
      return keep;
    }
    if ((node as Element).tagName === 'BR') return offset > from && offset < to;
    let any = false;
    for (const child of Array.from(node.childNodes)) {
      if (trim(child)) any = true;
      else node.removeChild(child);
    }
    return any;
  };
  const out: Node[] = [];
  for (const n of nodes) {
    const c = n.cloneNode(true);
    if (trim(c)) out.push(c);
  }
  return out;
}

/** Drops trailing (`end`) or leading whitespace of the kept text next to the indicator. */
function trimEdge(nodes: Node[], end: boolean): Node[] {
  const text = textOf(nodes);
  const trimmed = end ? text.trimEnd() : text.trimStart();
  if (trimmed.length === text.length) return nodes;
  return end
    ? keepRange(nodes, 0, trimmed.length)
    : keepRange(nodes, text.length - trimmed.length, text.length);
}

function indicatorNodes(st: FitState, doc: Document): Node[] {
  if (st.indicator && st.indicator.childNodes.length > 0) {
    return Array.from(st.indicator.childNodes).map((n) => n.cloneNode(true));
  }
  return [doc.createTextNode(ELLIPSIS)];
}

/** The content for a cut keeping `n` units. */
function cutContent(st: FitState, n: number, total: number, doc: Document): Node[] {
  const ind = indicatorNodes(st, doc);
  switch (st.spec.t) {
    case 'start':
      return [...ind, ...trimEdge(keepRange(st.original, total - n, total), false)];
    case 'middle': {
      const head = Math.ceil(n / 2);
      const tail = n - head;
      return [
        ...trimEdge(keepRange(st.original, 0, head), true),
        ...ind,
        ...trimEdge(keepRange(st.original, total - tail, total), false),
      ];
    }
    default:
      return [...trimEdge(keepRange(st.original, 0, n), true), ...ind];
  }
}

/** Whether `el`'s current content fits its line limit (or, without one, its box). */
function fits(el: HTMLElement, lines: number | undefined): boolean {
  if (!lines) return !measure.overflows(el);
  return (
    measure.lines(el) <= lines && (lines > 1 || !measure.overflowsX(el))
  );
}

/** The auto-size candidates, largest first. */
function sizesOf(spec: FitSpec): number[] {
  if (spec.c) return [...spec.c].sort((a, b) => b - a).slice(0, MAX_SIZES);
  if (!spec.a) return [];
  const [min, max, step] = spec.a;
  const out: number[] = [];
  for (let s = max; s >= min - 1e-6 && out.length < MAX_SIZES; s -= step) {
    out.push(Math.round(s * 1000) / 1000);
  }
  if (out.length && out[out.length - 1] > min && out.length < MAX_SIZES) out.push(min);
  return out;
}

/**
 * Fits `el` (an `ae-fit` element): the largest auto-size candidate that fits,
 * then the longest cut that fits. Idempotent: it starts again from the
 * server-rendered content each time.
 */
export function fitElement(el: HTMLElement): void {
  const st = stateOf(el);
  if (!st) return;
  const {spec} = st;
  const doc = el.ownerDocument;
  const style = el.style;
  // Measure without `line-clamp`, which would hide the overflow being measured; the CSS clamp
  // returns afterwards and has nothing left to clamp.
  const savedClamp = style.getPropertyValue('-webkit-line-clamp');
  const savedDisplay = style.display;
  style.setProperty('-webkit-line-clamp', 'none');
  const view = doc.defaultView;
  if (view?.getComputedStyle(el).display === '-webkit-box') style.display = 'block';
  try {
    if (spec.t) el.replaceChildren(...st.original.map((n) => n.cloneNode(true)));
    const sizes = sizesOf(spec);
    if (sizes.length) {
      // The first (largest) size that fits; the smallest when none does.
      let lo = 0;
      let hi = sizes.length - 1;
      style.fontSize = `${sizes[hi]}px`;
      if (fits(el, spec.l)) {
        while (lo < hi) {
          const mid = (lo + hi) >> 1;
          style.fontSize = `${sizes[mid]}px`;
          if (fits(el, spec.l)) hi = mid;
          else lo = mid + 1;
        }
      } else {
        lo = hi;
      }
      style.fontSize = `${sizes[lo]}px`;
    }
    if (spec.t && spec.l && !fits(el, spec.l)) {
      const total = unitsOf(st.original);
      // The longest kept length that fits, at least nothing but the indicator.
      let lo = 0;
      let hi = total;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        el.replaceChildren(...cutContent(st, mid, total, doc));
        if (fits(el, spec.l)) lo = mid;
        else hi = mid - 1;
      }
      let keep = lo;
      if (spec.t === 'word') {
        const head = textOf(st.original).slice(0, keep + 1);
        const brk = head.search(/\s\S*$/);
        if (brk > 0) keep = brk;
      }
      el.replaceChildren(...cutContent(st, keep, total, doc));
    }
  } finally {
    if (savedClamp) style.setProperty('-webkit-line-clamp', savedClamp);
    else style.removeProperty('-webkit-line-clamp');
    style.display = savedDisplay;
  }
}

/**
 * Applies `edit` to the content the chunk keeps for `el` (the uncut server-rendered nodes and
 * the indicator), so a change the kernel makes to the page (a `run:` binding) survives the next
 * cut, and refits. False when `el` is not fitted, where the page is all there is.
 */
export function editFitContent(el: HTMLElement, edit: (root: ParentNode) => void): boolean {
  const st = states.get(el);
  if (!st) return false;
  const holder = el.ownerDocument.createDocumentFragment();
  holder.append(...st.original);
  edit(holder);
  st.original = Array.from(holder.childNodes);
  if (st.indicator) edit(st.indicator);
  schedule(el);
  return true;
}

/**
 * Re-renders `el`'s truncation indicator (its bound text changed) with `render`, given the
 * fragment to fill and the indicator's runs, and refits. False when `el` is not fitted.
 */
export function setFitIndicator(
  el: HTMLElement,
  render: (frag: DocumentFragment, runs: string | null) => void,
): boolean {
  const st = states.get(el);
  if (!st) return false;
  st.indicator ??= el.ownerDocument.createDocumentFragment();
  render(st.indicator, st.indicatorRuns);
  schedule(el);
  return true;
}

let resizeObserver: ResizeObserver | null = null;
const scheduled = new Set<HTMLElement>();
let frame = 0;

function schedule(el: HTMLElement): void {
  scheduled.add(el);
  if (frame) return;
  const run = () => {
    frame = 0;
    const els = Array.from(scheduled);
    scheduled.clear();
    els.forEach((e) => e.isConnected && fitElement(e));
  };
  frame =
    typeof requestAnimationFrame === 'function'
      ? requestAnimationFrame(run)
      : (setTimeout(run, 0) as unknown as number);
}

function track(el: HTMLElement): void {
  if (states.has(el)) return;
  fitElement(el);
  const st = states.get(el);
  if (!st) return;
  st.width = el.clientWidth;
  resizeObserver?.observe(el);
  // Bound text (auto-size only: the SSR never cuts it) refits when its slot updates.
  if (!st.spec.t && typeof MutationObserver !== 'undefined') {
    new MutationObserver(() => schedule(el)).observe(el, {
      childList: true,
      characterData: true,
      subtree: true,
    });
  }
}

export function initTextFit(ctx?: any): void {
  if (typeof window === 'undefined') return;
  const root: ParentNode = ctx?.root ?? document;
  if (!resizeObserver && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const el = entry.target as HTMLElement;
        const st = states.get(el);
        if (!st) continue;
        const width = entry.contentRect.width;
        if (Math.abs(width - st.width) > 0.5) {
          st.width = width;
          schedule(el);
        }
      }
    });
  }
  const scan = (r: ParentNode) => {
    if ((r as Element).hasAttribute?.(AE.ATTR_FIT)) track(r as HTMLElement);
    r.querySelectorAll?.<HTMLElement>(`[${AE.ATTR_FIT}]`).forEach(track);
  };
  scan(root);
  // Late web fonts change every measurement.
  (document as any).fonts?.ready?.then(() =>
    document.querySelectorAll<HTMLElement>(`[${AE.ATTR_FIT}]`).forEach(schedule),
  );
  if (typeof MutationObserver !== 'undefined') {
    new MutationObserver((mutations) => {
      for (const m of mutations) {
        m.addedNodes.forEach((n) => {
          if (n.nodeType === ELEMENT_NODE) scan(n as Element);
        });
      }
    }).observe(document.body, {childList: true, subtree: true});
  }
}

const textFitPlugin = {
  name: 'text_fit',
  init: initTextFit,
  editFitContent,
  setFitIndicator,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.text_fit = textFitPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('text_fit', textFitPlugin);
  }
}
