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

// client/web/runtime/src/plugins/transitions.ts
// Declarative transitions (STATE_SEMANTICS.md §17) on the web.
//
// The browser runs the transitions themselves: SSR writes each node's tracks as a
// CSS `transition` and its mount start as an `@starting-style` rule, which applies on
// first paint, on insertion and when `display: none` is lifted. This module only
// dispatches `onTransitionComplete` (`ae-tx-complete`, §17.5): once per batch, when
// the last running transition of the element ends, with `$event.phase` "mount" for
// the batch that follows the element appearing and "change" otherwise. A batch that
// starts nothing (no `transitionrun`) dispatches nothing, as the spec
// requires. Under reduced motion `reset.css` shortens transitions to 0.01ms rather
// than 0, and drops their delay, so the events, and the completion, still happen.
//
// A lazy chunk (`"load": ["lazy"]` in plugins.json): the SSR
// preloads it only on pages with an `ae-tx` / `ae-tx-complete` node
// (`required_plugins`). The kernel reaches it through generic plugin hooks:
// `afterState` (completion tracking for a hydrated root), `beforeUpdate` /
// `afterUpdate` (the layout-bounds snapshot around each state update), and
// attr_spec.ts's visibility sink calls `shown` / `unmount`.

import {AE} from '../constants';
import {resolvePlatformStyle} from '../platform_style';
import {
  springCssLinear,
  springSettleMs,
  type SpringParams,
} from '../spring';

type ExecuteFn = (expr: string, el: HTMLElement, ev?: unknown) => void;

interface TxTrackJson {
  p: string;
  d: number;
  dl?: number;
  c?: string;
  chg?: number;
  mnt?: number;
  from?: number;
  /** `1`: `from` is a fraction of the element's own size (a `%` translate). */
  fromf?: number;
  unm?: number;
  to?: number;
  /** `1`: `to` is a fraction of the element's own size (a `%` translate). */
  tof?: number;
  /** `1`: a `bx`/`by` track measured in the bounds root (`BOUNDS_ORIGIN_ROOT`). */
  o?: number;
  /**
   * A spring track (§30): its spring per platform style (`m` material, `a`
   * apple). `parseTracks` replaces `d` / `c` with the page style's settle time
   * and `linear()` easing.
   */
  sp?: {m: SpringParams; a: SpringParams};
}

interface BoundsBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface SavedExitStyle {
  pointerEvents: string;
  opacity: string;
  transform: string;
  width: string;
  height: string;
  overflow: string;
  transition: string;
  ariaHidden: string | null;
  hadInert: boolean;
}

interface SavedBoundsStyle {
  width: string;
  height: string;
  overflow: string;
  transform: string;
  transition: string;
}

interface TxState {
  /** CSS properties with a running transition. */
  running: Set<string>;
  /** The phase of the current batch. */
  phase: 'mount' | 'change' | 'unmount';
  /** Whether the next batch is the element's mount (first paint or re-shown). */
  mountPending: boolean;
  /** Whether the element is currently retained in the DOM for an unmount transition. */
  exiting?: boolean;
  /** Timer ID for completing the active unmount batch. */
  exitTimer?: ReturnType<typeof setTimeout>;
  /** Pre-exit inline styles/attributes to restore on unmount completion or re-show cancellation. */
  savedExit?: SavedExitStyle;
  /** Timer ID for completing an active layout-bounds (`bx`/`by`/`bw`/`bh`) transition batch. */
  boundsTimer?: ReturnType<typeof setTimeout>;
  /** Post-binding inline styles to restore when `boundsTimer` settles. */
  savedBounds?: SavedBoundsStyle;
  /** Bounds tracks currently active in the in-flight `boundsTimer` batch. */
  activeBoundsTracks?: Map<string, TxTrackJson>;
  /** The node's own transform (without the FLIP offset) while `boundsTimer` runs. */
  boundsBase?: Transform2D;
  /** Whether `initTransitions` has already processed this element's initial mount. */
  initialized?: boolean;
}

const states = new WeakMap<HTMLElement, TxState>();
const boundDocs = new WeakSet<Document>();
const pendingBoundsSnapshots = new Map<HTMLElement, BoundsBox>();
let executeFn: ExecuteFn | undefined;

function isBoundsProp(p: string): boolean {
  return p === 'bx' || p === 'by' || p === 'bw' || p === 'bh';
}

function parseTracks(el: HTMLElement): TxTrackJson[] {
  const raw = el.getAttribute(AE.ATTR_TX);
  if (!raw) return [];
  try {
    const list = JSON.parse(raw);
    if (!Array.isArray(list)) return [];
    const style = resolvePlatformStyle();
    for (const t of list as TxTrackJson[]) {
      const p = t && t.sp && (style === 'apple' ? t.sp.a : t.sp.m);
      if (p && p.length === 4) {
        t.d = springSettleMs(p);
        t.c = springCssLinear(p);
      }
    }
    return list as TxTrackJson[];
  } catch {
    return [];
  }
}

/** Whether `el`'s `ae-tx` list has a mount track. */
function hasMountTrack(el: HTMLElement): boolean {
  return parseTracks(el).some((t) => Boolean(t && t.mnt));
}

function stateOf(el: HTMLElement): TxState {
  let st = states.get(el);
  if (!st) {
    st = {running: new Set(), phase: 'change', mountPending: hasMountTrack(el)};
    states.set(el, st);
  }
  return st;
}

interface AetherWindow {
  Aether?: {executeAction?: ExecuteFn};
}

interface CssTransitionLike extends Animation {
  transitionProperty?: string;
}

function winOf(
  el: Element,
): (Window & typeof globalThis & AetherWindow) | undefined {
  return (el.ownerDocument?.defaultView ||
    (typeof window !== 'undefined' ? window : undefined)) as
    | (Window & typeof globalThis & AetherWindow)
    | undefined;
}

function dispatch(
  el: HTMLElement,
  phase: 'mount' | 'change' | 'unmount',
): void {
  const expr = el.getAttribute(AE.ATTR_TX_COMPLETE);
  if (!expr) return;
  const win = winOf(el);
  const run = executeFn || win?.Aether?.executeAction;
  if (run) run(expr, el, {type: 'transitioncomplete', phase});
}

function targetOf(e: Event): HTMLElement | null {
  const el = e.target as HTMLElement | null;
  return el &&
    typeof el.hasAttribute === 'function' &&
    el.hasAttribute(AE.ATTR_TX_COMPLETE)
    ? el
    : null;
}

function onRun(e: Event): void {
  const el = targetOf(e);
  if (!el) return;
  const st = stateOf(el);
  if (st.exiting) return;
  if (st.running.size === 0) {
    st.phase = st.mountPending ? 'mount' : 'change';
  }
  st.mountPending = false;
  st.running.add((e as TransitionEvent).propertyName || '');
}

function onEnd(e: Event): void {
  const el = targetOf(e);
  if (!el) return;
  const st = states.get(el);
  if (!st || st.exiting) return;
  if (!st.running.delete((e as TransitionEvent).propertyName || '')) {
    return;
  }
  if (st.running.size === 0) dispatch(el, st.phase);
}

interface Transform2D {
  tx: number;
  ty: number;
  r: number;
  sx: number;
  sy: number;
}

function readCurrentTransform(
  cs: CSSStyleDeclaration | null,
  inlineTransform: string,
): Transform2D {
  const raw = (cs && cs.transform) || inlineTransform || 'none';
  if (!raw || raw === 'none') {
    return {tx: 0, ty: 0, r: 0, sx: 1, sy: 1};
  }
  const m = raw.match(/^matrix\(([^)]+)\)$/);
  if (m) {
    const nums = m[1].split(',').map((s) => Number(s.trim()));
    if (nums.length === 6 && nums.every((n) => Number.isFinite(n))) {
      const [a, b, c, d, tx, ty] = nums;
      const sx = Math.hypot(a, b);
      const det = a * d - b * c;
      const sy = Math.hypot(c, d) * (det < 0 ? -1 : 1);
      const r = sx > 1e-6 ? Math.atan2(b, a) * (180 / Math.PI) : 0;
      return {tx, ty, r, sx, sy};
    }
  }
  let tx = 0;
  let ty = 0;
  let r = 0;
  let sx = 1;
  let sy = 1;
  const trMatch = raw.match(
    /translate\(\s*([+-]?\d*\.?\d+)px(?:\s*,\s*([+-]?\d*\.?\d+)px)?\s*\)/,
  );
  if (trMatch) {
    tx = Number(trMatch[1]) || 0;
    ty = trMatch[2] !== undefined ? Number(trMatch[2]) || 0 : 0;
  }
  const rotMatch = raw.match(/rotate\(\s*([+-]?\d*\.?\d+)deg\s*\)/);
  if (rotMatch) {
    r = Number(rotMatch[1]) || 0;
  }
  const scMatch = raw.match(
    /scale\(\s*([+-]?\d*\.?\d+)(?:\s*,\s*([+-]?\d*\.?\d+))?\s*\)/,
  );
  if (scMatch) {
    sx = Number(scMatch[1]);
    sy = scMatch[2] !== undefined ? Number(scMatch[2]) : sx;
  }
  return {tx, ty, r, sx, sy};
}

function formatTransform(t: Transform2D): string {
  const parts = [`translate(${t.tx}px, ${t.ty}px)`];
  if (Math.abs(t.r) > 1e-4) {
    parts.push(`rotate(${t.r}deg)`);
  }
  parts.push(`scale(${t.sx}, ${t.sy})`);
  return parts.join(' ');
}

function parsePx(raw: string | undefined | null): number {
  if (!raw) return 0;
  const trimmed = raw.trim().replace(/px$/i, '');
  if (!trimmed) return 0;
  const n = Number(trimmed);
  return Number.isFinite(n) ? n : 0;
}

const IDENTITY_TRANSFORM: Transform2D = {tx: 0, ty: 0, r: 0, sx: 1, sy: 1};

function isIdentity(t: Transform2D): boolean {
  return (
    t.tx === IDENTITY_TRANSFORM.tx &&
    t.ty === IDENTITY_TRANSFORM.ty &&
    t.r === IDENTITY_TRANSFORM.r &&
    t.sx === IDENTITY_TRANSFORM.sx &&
    t.sy === IDENTITY_TRANSFORM.sy
  );
}

/**
 * Reads `el`'s border box `(x, y, w, h)`, its position relative to its parent's
 * content box (inside the parent's border and padding, §17.7), with the
 * translation `tr` taken off, falling back to inline/computed CSS lengths when
 * layout engines return zero rects (e.g. JSDOM).
 */
function readLayoutBounds(
  el: HTMLElement,
  cs: CSSStyleDeclaration | null,
  tr: Transform2D,
  rootOrigin = false,
): BoundsBox {
  const rect = el.getBoundingClientRect();
  // The origin: the parent's content box, or (`BOUNDS_ORIGIN_ROOT`) the bounds
  // root's scrolled content box, so its scroll offset never reads as a move.
  const parent = rootOrigin ? boundsRootOf(el) : el.parentElement;
  const parentBox = parent ? parent.getBoundingClientRect() : {left: 0, top: 0};
  const parentCs = parent ? computedStyleOf(parent) : null;
  const scrollLeft = rootOrigin && parent ? parent.scrollLeft || 0 : 0;
  const scrollTop = rootOrigin && parent ? parent.scrollTop || 0 : 0;
  const parentRect = {
    left:
      parentBox.left -
      scrollLeft +
      parsePx(parentCs?.borderLeftWidth) +
      parsePx(parentCs?.paddingLeft),
    top:
      parentBox.top -
      scrollTop +
      parsePx(parentCs?.borderTopWidth) +
      parsePx(parentCs?.paddingTop),
  };
  // Without a layout engine, the CSS length (plus content-box edges) stands in.
  const w =
    rect.width > 0
      ? rect.width
      : parsePx(el.style.width || cs?.width || '0') + contentBoxEdges(cs, 'w');
  const h =
    rect.height > 0
      ? rect.height
      : parsePx(el.style.height || cs?.height || '0') +
        contentBoxEdges(cs, 'h');
  const x =
    rect.left !== 0 || parentBox.left !== 0
      ? rect.left - parentRect.left - tr.tx
      : parsePx(el.style.left || cs?.left || '0');
  const y =
    rect.top !== 0 || parentBox.top !== 0
      ? rect.top - parentRect.top - tr.ty
      : parsePx(el.style.top || cs?.top || '0');
  return {x, y, w, h};
}

/** Whether `el`'s `bx`/`by` tracks measure in the bounds root (§17.7). */
function usesRootOrigin(tracks: TxTrackJson[]): boolean {
  return tracks.some(
    (t) => Boolean(t) && (t.p === 'bx' || t.p === 'by') && t.o === 1,
  );
}

/**
 * The bounds root of `el` (§17.7): its nearest scroll-container ancestor, else
 * the viewport root.
 */
function boundsRootOf(el: HTMLElement): HTMLElement | null {
  let cur = el.parentElement;
  while (cur) {
    if (cur.id === 'ae-root' || cur === el.ownerDocument?.body) return cur;
    const cs = computedStyleOf(cur);
    const ox = cs?.overflowX || cs?.overflow || '';
    const oy = cs?.overflowY || cs?.overflow || '';
    if (/(auto|scroll|overlay)/.test(ox) || /(auto|scroll|overlay)/.test(oy)) {
      return cur;
    }
    cur = cur.parentElement;
  }
  return el.ownerDocument?.documentElement ?? null;
}

/**
 * The node's own (non-FLIP) transform: captured when a bounds batch starts, so
 * an in-flight FLIP offset is never mistaken for part of it.
 */
function staticTransform(
  el: HTMLElement,
  st: TxState | undefined,
  cs: CSSStyleDeclaration | null,
): Transform2D {
  if (st?.boundsTimer !== undefined && st.boundsBase) return st.boundsBase;
  return readCurrentTransform(cs, el.style.transform);
}

/** The node's laid-out bounds (its whole current transform taken off). */
function readTargetBounds(
  el: HTMLElement,
  cs: CSSStyleDeclaration | null,
): BoundsBox {
  return readLayoutBounds(
    el,
    cs,
    readCurrentTransform(cs, el.style.transform),
    usesRootOrigin(parseTracks(el)),
  );
}

/**
 * The node's presented bounds: its laid-out bounds plus any in-flight FLIP
 * offset and animated width/height (§17.7 "current presented" values).
 */
function readPresentedBounds(
  el: HTMLElement,
  st: TxState | undefined,
  cs: CSSStyleDeclaration | null,
): BoundsBox {
  return readLayoutBounds(
    el,
    cs,
    staticTransform(el, st, cs),
    usesRootOrigin(parseTracks(el)),
  );
}

/**
 * The inline `width`/`height` length that gives `el` a `borderPx` border box
 * (content-box elements exclude their padding and border).
 */
function boxLength(
  cs: CSSStyleDeclaration | null,
  borderPx: number,
  axis: 'w' | 'h',
): string {
  return `${Math.max(0, Math.max(0, borderPx) - contentBoxEdges(cs, axis))}px`;
}

/** The padding + border a `content-box` element's `width`/`height` excludes. */
function contentBoxEdges(
  cs: CSSStyleDeclaration | null,
  axis: 'w' | 'h',
): number {
  if (cs?.boxSizing !== 'content-box') return 0;
  const edges =
    axis === 'w'
      ? [
          cs.paddingLeft,
          cs.paddingRight,
          cs.borderLeftWidth,
          cs.borderRightWidth,
        ]
      : [
          cs.paddingTop,
          cs.paddingBottom,
          cs.borderTopWidth,
          cs.borderBottomWidth,
        ];
  let px = 0;
  for (const e of edges) px += parsePx(e);
  return px;
}

function computedStyleOf(el: HTMLElement): CSSStyleDeclaration | null {
  const win = winOf(el);
  return win && typeof win.getComputedStyle === 'function'
    ? win.getComputedStyle(el)
    : null;
}

function restoreBoundsStyle(el: HTMLElement, saved: SavedBoundsStyle): void {
  el.style.width = saved.width;
  el.style.height = saved.height;
  el.style.overflow = saved.overflow;
  el.style.transform = saved.transform;
  el.style.transition = saved.transition;
}

function clearBoundsTimer(el: HTMLElement, st: TxState): void {
  if (st.boundsTimer !== undefined) {
    const win = winOf(el);
    const clearTimer = win?.clearTimeout
      ? win.clearTimeout.bind(win)
      : clearTimeout;
    clearTimer(st.boundsTimer);
    st.boundsTimer = undefined;
  }
  st.running.delete(':bounds');
}

function restoreExitStyle(el: HTMLElement, saved: SavedExitStyle): void {
  el.style.pointerEvents = saved.pointerEvents;
  el.style.opacity = saved.opacity;
  el.style.transform = saved.transform;
  el.style.width = saved.width;
  el.style.height = saved.height;
  el.style.overflow = saved.overflow;
  el.style.transition = saved.transition;
  if (saved.ariaHidden === null) {
    el.removeAttribute('aria-hidden');
  } else {
    el.setAttribute('aria-hidden', saved.ariaHidden);
  }
  if (!saved.hadInert) {
    el.removeAttribute('inert');
  }
}

function prefersReducedMotion(el: HTMLElement): boolean {
  const win = winOf(el);
  return (
    win !== undefined &&
    typeof win.matchMedia === 'function' &&
    win.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

/** Class prefix of the SSR mount hold (`html.rs` `bounds_hold_css`). */
const BOUNDS_HOLD_PREFIX = 'ae-txb-';

/**
 * Drops the server-rendered hold that keeps a `bw`/`bh` mount at `enter_from`
 * until the runtime takes the transition over, so the final size can be read.
 */
function releaseBoundsHold(el: HTMLElement): void {
  for (const c of Array.from(el.classList)) {
    if (c.startsWith(BOUNDS_HOLD_PREFIX)) el.classList.remove(c);
  }
}

/**
 * Animates `el`'s `bx`/`by`/`bw`/`bh` tracks for `phase` (`'mount'` or `'change'`),
 * laying out children at the final target size with `overflow: hidden` and
 * dispatching `onTransitionComplete` when the batch settles (§17.7).
 */
function runBoundsTracks(
  el: HTMLElement,
  tracks: TxTrackJson[],
  fromBounds: BoundsBox,
  toBounds: BoundsBox,
  phase: 'mount' | 'change',
): {dx: number; dy: number} {
  const none = {dx: 0, dy: 0};
  const st = stateOf(el);
  const candidates = tracks.filter(
    (t) =>
      Boolean(t && (phase === 'mount' ? t.mnt : t.chg)) && isBoundsProp(t.p),
  );
  if (candidates.length === 0) return none;

  let startX = fromBounds.x;
  let startY = fromBounds.y;
  let startW = fromBounds.w;
  let startH = fromBounds.h;
  let hasX = false;
  let hasY = false;
  let hasW = false;
  let hasH = false;
  const started: TxTrackJson[] = [];

  for (const t of candidates) {
    const startVal =
      phase === 'mount'
        ? typeof t.from === 'number' && Number.isFinite(t.from)
          ? t.from
          : 0
        : t.p === 'bx'
          ? fromBounds.x
          : t.p === 'by'
            ? fromBounds.y
            : t.p === 'bw'
              ? fromBounds.w
              : fromBounds.h;
    const endVal =
      t.p === 'bx'
        ? toBounds.x
        : t.p === 'by'
          ? toBounds.y
          : t.p === 'bw'
            ? toBounds.w
            : toBounds.h;
    if (Math.abs(startVal - endVal) <= 1e-4) continue;
    started.push(t);
    if (t.p === 'bx') {
      startX = startVal;
      hasX = true;
    } else if (t.p === 'by') {
      startY = startVal;
      hasY = true;
    } else if (t.p === 'bw') {
      startW = startVal;
      hasW = true;
    } else if (t.p === 'bh') {
      startH = startVal;
      hasH = true;
    }
  }

  if (started.length === 0) return none;

  const win = winOf(el);
  const cs = computedStyleOf(el);
  // The node's own transform, without an in-flight FLIP offset (read before the
  // running batch's timer is cleared).
  const baseTransform = staticTransform(el, st, cs);
  clearBoundsTimer(el, st);
  if (!st.savedBounds) {
    st.savedBounds = {
      width: el.style.width,
      height: el.style.height,
      overflow: el.style.overflow,
      transform: el.style.transform,
      transition: el.style.transition,
    };
  } else {
    // A state update may have written new inline sizes mid-flight: they are the
    // values to restore once this batch settles.
    if (hasW) st.savedBounds.width = el.style.width;
    if (hasH) st.savedBounds.height = el.style.height;
  }
  st.boundsBase = baseTransform;

  const activeTracks = (st.activeBoundsTracks ??= new Map<
    string,
    TxTrackJson
  >());
  for (const t of started) {
    activeTracks.set(t.p, t);
  }

  const dx = hasX ? startX - toBounds.x : 0;
  const dy = hasY ? startY - toBounds.y : 0;

  // Reduced motion (§17.6): durations are 0, completion still dispatches.
  const reduced = prefersReducedMotion(el);
  const byProp = new Map<string, TxTrackJson>();
  let batchEndMs = 0;
  activeTracks.forEach((t) => {
    const cssProp =
      t.p === 'bw' ? 'width' : t.p === 'bh' ? 'height' : 'transform';
    const endMs = Math.max(0, t.dl || 0) + Math.max(0, t.d || 0);
    if (endMs > batchEndMs) batchEndMs = endMs;
    const prev = byProp.get(cssProp);
    if (!prev || endMs > Math.max(0, prev.dl || 0) + Math.max(0, prev.d || 0)) {
      byProp.set(cssProp, t);
    }
  });
  const decls: string[] = [];
  if (st.savedBounds.transition) {
    decls.push(st.savedBounds.transition);
  } else if (cs?.transition && cs.transition !== 'all 0s ease 0s') {
    decls.push(cs.transition);
  }
  byProp.forEach((t, cssProp) => {
    const d = reduced ? 0 : Math.max(0, t.d || 0);
    const dl = reduced ? 0 : Math.max(0, t.dl || 0);
    const c = t.c || 'ease-in-out';
    decls.push(`${cssProp} ${d}ms ${c} ${dl}ms`);
  });

  const keepOverflowHidden =
    hasW || hasH || activeTracks.has('bw') || activeTracks.has('bh');
  el.style.transition = 'none';
  if (keepOverflowHidden) {
    el.style.overflow = 'hidden';
  }
  if (hasW) {
    el.style.width = boxLength(cs, startW, 'w');
  }
  if (hasH) {
    el.style.height = boxLength(cs, startH, 'h');
  }
  if (hasX || hasY) {
    el.style.transform = formatTransform({
      ...baseTransform,
      tx: baseTransform.tx + dx,
      ty: baseTransform.ty + dy,
    });
  }
  el.getBoundingClientRect();

  el.style.transition = decls.join(', ');
  if (hasW) {
    el.style.width = boxLength(cs, toBounds.w, 'w');
  }
  if (hasH) {
    el.style.height = boxLength(cs, toBounds.h, 'h');
  }
  if (hasX || hasY) {
    el.style.transform =
      st.savedBounds.transform ||
      (isIdentity(baseTransform) ? '' : formatTransform(baseTransform));
  }

  st.phase = phase;
  st.mountPending = false;
  st.running.add(':bounds');

  const waitMs = reduced ? 0 : batchEndMs;
  const setTimer = win?.setTimeout ? win.setTimeout.bind(win) : setTimeout;
  st.boundsTimer = setTimer(() => {
    st.boundsTimer = undefined;
    st.boundsBase = undefined;
    st.activeBoundsTracks?.clear();
    st.running.delete(':bounds');
    st.running.delete('width');
    st.running.delete('height');
    if (hasX || hasY) {
      st.running.delete('transform');
    }
    if (!el.isConnected || st.exiting) return;
    const saved = st.savedBounds;
    st.savedBounds = undefined;
    if (saved) {
      restoreBoundsStyle(el, saved);
    }
    if (st.running.size === 0) {
      dispatch(el, st.phase);
    }
  }, waitMs);
  return {dx, dy};
}

/**
 * Snapshots pre-update layout bounds for visible elements with `bx`/`by`/`bw`/`bh`
 * change tracks so `commitBoundsAfterUpdate` can animate any layout delta (§17.7).
 */
export function snapshotBoundsBeforeUpdate(root?: ParentNode): void {
  if (typeof document === 'undefined') return;
  const scope: ParentNode = root || document;
  if (typeof scope.querySelectorAll !== 'function') return;
  const els = scope.querySelectorAll(`[${AE.ATTR_TX}*='"b']`);
  if (els.length === 0) return;

  for (let i = 0; i < els.length; i++) {
    const el = els[i] as HTMLElement;
    if (!el.isConnected) continue;
    // A nested update keeps the outermost (pre-update) snapshot.
    if (pendingBoundsSnapshots.has(el)) continue;
    const st = states.get(el);
    if (!st?.initialized || st.exiting) continue;
    const cs = computedStyleOf(el);
    if ((cs && cs.display === 'none') || el.style.display === 'none') continue;
    const tracks = parseTracks(el);
    if (!tracks.some((t) => Boolean(t && t.chg) && isBoundsProp(t.p))) continue;

    pendingBoundsSnapshots.set(el, readPresentedBounds(el, st, cs));
  }
}

/**
 * Compares post-update layout bounds against the snapshot taken by
 * `snapshotBoundsBeforeUpdate` and starts any triggered `bx`/`by`/`bw`/`bh`
 * change transitions (§17.7).
 */
export function commitBoundsAfterUpdate(root?: ParentNode): void {
  if (pendingBoundsSnapshots.size === 0) return;
  const entries = Array.from(pendingBoundsSnapshots.entries());
  pendingBoundsSnapshots.clear();
  // Read every new layout before any batch writes styles (a started width
  // would reflow its descendants), then start batches in document order.
  const targets: Array<[HTMLElement, BoundsBox, BoundsBox, TxTrackJson[]]> = [];
  for (const [el, fromBounds] of entries) {
    if (!el.isConnected) continue;
    if (root && typeof (root as Node).contains === 'function') {
      if (!(root as Node).contains(el)) continue;
    }
    const st = stateOf(el);
    if (st.exiting) continue;
    const cs = computedStyleOf(el);
    if ((cs && cs.display === 'none') || el.style.display === 'none') continue;
    targets.push([el, fromBounds, readTargetBounds(el, cs), parseTracks(el)]);
  }
  const startOffsets = new Map<HTMLElement, {dx: number; dy: number}>();
  for (const [el, fromBounds, toBounds, tracks] of targets) {
    let from = fromBounds;
    if (usesRootOrigin(tracks)) {
      // An ancestor's FLIP offset started in this update carries `el` too, so
      // `el` only adds the rest of its root-space move (§17.7).
      let adx = 0;
      let ady = 0;
      for (let a = el.parentElement; a; a = a.parentElement) {
        const o = startOffsets.get(a);
        if (o) {
          adx += o.dx;
          ady += o.dy;
        }
      }
      from = {...fromBounds, x: fromBounds.x - adx, y: fromBounds.y - ady};
    }
    const applied = runBoundsTracks(el, tracks, from, toBounds, 'change');
    if (applied.dx !== 0 || applied.dy !== 0) startOffsets.set(el, applied);
  }
}

/**
 * Starts an unmount exit transition (§17.4) if `el` has any `animate_on_unmount`
 * track whose current value differs from its `exit_to` target. Returns `true`
 * when `el` is retained in the DOM while exiting, or `false` if the caller
 * should hide `el` immediately (`display: none`).
 */
export function startTransitionUnmount(el: HTMLElement): boolean {
  if (!el.isConnected) return false;
  const unmTracks = parseTracks(el).filter(
    (t) => Boolean(t && t.unm) && t.p !== 'bg' && t.p !== 'fg',
  );
  if (unmTracks.length === 0) return false;

  const st = stateOf(el);
  if (st.exiting) return true;

  const win = winOf(el);
  const cs =
    win && typeof win.getComputedStyle === 'function'
      ? win.getComputedStyle(el)
      : null;
  if (cs && cs.display === 'none') return false;

  const curOpacityRaw = cs ? Number(cs.opacity || '1') : 1;
  const curOpacity = Number.isFinite(curOpacityRaw) ? curOpacityRaw : 1;
  const curTransform = readCurrentTransform(cs, el.style.transform);
  const curBounds = readPresentedBounds(el, st, cs);

  const started: TxTrackJson[] = [];
  let targetOpacity = curOpacity;
  let hasOpacity = false;
  const targetTransform: Transform2D = {...curTransform};
  let hasTransform = false;
  let targetWidth = curBounds.w;
  let hasWidth = false;
  let targetHeight = curBounds.h;
  let hasHeight = false;

  for (const t of unmTracks) {
    const raw = typeof t.to === 'number' && Number.isFinite(t.to) ? t.to : 0;
    // A fraction endpoint is an offset of that fraction of the element's own
    // (untransformed) border box from its current translate (§17.3).
    const to = !t.tof
      ? raw
      : t.p === 'ty'
        ? curTransform.ty + raw * (el.offsetHeight || 0)
        : curTransform.tx + raw * (el.offsetWidth || 0);
    switch (t.p) {
      case 'opacity':
        if (Math.abs(curOpacity - to) > 1e-4) {
          started.push(t);
          targetOpacity = to;
          hasOpacity = true;
        }
        break;
      case 'tx':
        if (Math.abs(curTransform.tx - to) > 1e-4) {
          started.push(t);
          targetTransform.tx = to;
          hasTransform = true;
        }
        break;
      case 'ty':
        if (Math.abs(curTransform.ty - to) > 1e-4) {
          started.push(t);
          targetTransform.ty = to;
          hasTransform = true;
        }
        break;
      case 'r':
        if (Math.abs(curTransform.r - to) > 1e-4) {
          started.push(t);
          targetTransform.r = to;
          hasTransform = true;
        }
        break;
      case 's':
        if (
          Math.abs(curTransform.sx - to) > 1e-4 ||
          Math.abs(curTransform.sy - to) > 1e-4
        ) {
          started.push(t);
          targetTransform.sx = to;
          targetTransform.sy = to;
          hasTransform = true;
        }
        break;
      case 'sx':
        if (Math.abs(curTransform.sx - to) > 1e-4) {
          started.push(t);
          targetTransform.sx = to;
          hasTransform = true;
        }
        break;
      case 'sy':
        if (Math.abs(curTransform.sy - to) > 1e-4) {
          started.push(t);
          targetTransform.sy = to;
          hasTransform = true;
        }
        break;
      case 'bx':
        if (Math.abs(curBounds.x - to) > 1e-4) {
          started.push(t);
          targetTransform.tx += to - curBounds.x;
          hasTransform = true;
        }
        break;
      case 'by':
        if (Math.abs(curBounds.y - to) > 1e-4) {
          started.push(t);
          targetTransform.ty += to - curBounds.y;
          hasTransform = true;
        }
        break;
      case 'bw':
        if (Math.abs(curBounds.w - to) > 1e-4) {
          started.push(t);
          targetWidth = Math.max(0, to);
          hasWidth = true;
        }
        break;
      case 'bh':
        if (Math.abs(curBounds.h - to) > 1e-4) {
          started.push(t);
          targetHeight = Math.max(0, to);
          hasHeight = true;
        }
        break;
      default:
        break;
    }
  }

  if (started.length === 0) {
    return false;
  }

  clearBoundsTimer(el, st);
  st.activeBoundsTracks?.clear();
  st.boundsBase = undefined;
  if (st.exitTimer !== undefined) {
    const clearTimer = win?.clearTimeout
      ? win.clearTimeout.bind(win)
      : clearTimeout;
    clearTimer(st.exitTimer);
    st.exitTimer = undefined;
  }
  const baseBounds = st.savedBounds;
  st.savedBounds = undefined;
  st.running.clear();
  st.mountPending = false;
  st.exiting = true;
  st.savedExit = {
    pointerEvents: el.style.pointerEvents,
    opacity: el.style.opacity,
    transform: baseBounds ? baseBounds.transform : el.style.transform,
    width: baseBounds ? baseBounds.width : el.style.width,
    height: baseBounds ? baseBounds.height : el.style.height,
    overflow: baseBounds ? baseBounds.overflow : el.style.overflow,
    transition: baseBounds ? baseBounds.transition : el.style.transition,
    ariaHidden: el.getAttribute('aria-hidden'),
    hadInert: el.hasAttribute('inert'),
  };

  // Build inline transition declaration for the started exit tracks.
  const byProp = new Map<string, TxTrackJson>();
  let batchEndMs = 0;
  for (const t of started) {
    const cssProp =
      t.p === 'opacity'
        ? 'opacity'
        : t.p === 'bw'
          ? 'width'
          : t.p === 'bh'
            ? 'height'
            : 'transform';
    const endMs = Math.max(0, t.dl || 0) + Math.max(0, t.d || 0);
    if (endMs > batchEndMs) batchEndMs = endMs;
    const prev = byProp.get(cssProp);
    if (!prev || endMs > Math.max(0, prev.dl || 0) + Math.max(0, prev.d || 0)) {
      byProp.set(cssProp, t);
    }
  }
  // Reduced motion (§17.6): durations are 0, completion still dispatches.
  const reduced = prefersReducedMotion(el);
  const decls: string[] = [];
  byProp.forEach((t, cssProp) => {
    const d = reduced ? 0 : Math.max(0, t.d || 0);
    const dl = reduced ? 0 : Math.max(0, t.dl || 0);
    const c = t.c || 'ease-in-out';
    decls.push(`${cssProp} ${d}ms ${c} ${dl}ms`);
  });

  el.style.pointerEvents = 'none';
  el.setAttribute('aria-hidden', 'true');
  el.setAttribute('inert', '');
  if (hasWidth || hasHeight) {
    el.style.transition = 'none';
    el.style.overflow = 'hidden';
    if (hasWidth) el.style.width = boxLength(cs, curBounds.w, 'w');
    if (hasHeight) el.style.height = boxLength(cs, curBounds.h, 'h');
    el.getBoundingClientRect();
  }
  el.style.transition = decls.join(', ');
  // Ensure the browser registers the inline transition before target styles apply.
  el.getBoundingClientRect();
  if (hasOpacity) {
    el.style.opacity = String(targetOpacity);
  }
  if (hasTransform) {
    el.style.transform = formatTransform(targetTransform);
  }
  if (hasWidth) {
    el.style.width = boxLength(cs, targetWidth, 'w');
  }
  if (hasHeight) {
    el.style.height = boxLength(cs, targetHeight, 'h');
  }

  const waitMs = reduced ? 0 : batchEndMs;
  const setTimer = win?.setTimeout ? win.setTimeout.bind(win) : setTimeout;
  st.exitTimer = setTimer(() => {
    if (!st.exiting) return;
    st.exiting = false;
    st.exitTimer = undefined;
    const saved = st.savedExit;
    st.savedExit = undefined;
    el.style.display = 'none';
    if (saved) restoreExitStyle(el, saved);
    dispatch(el, 'unmount');
  }, waitMs);

  return true;
}

/**
 * Notes that `el` was shown (`display: none` lifted or re-shown during an exit
 * transition, §17.4). Called by `applyVisibility`.
 */
export function noteTransitionShown(el: HTMLElement, wasHidden = true): void {
  const st = states.get(el);
  if (st?.exiting) {
    if (st.exitTimer !== undefined) {
      const win = winOf(el);
      const clearTimer = win?.clearTimeout
        ? win.clearTimeout.bind(win)
        : clearTimeout;
      clearTimer(st.exitTimer);
      st.exitTimer = undefined;
    }
    st.exiting = false;
    const saved = st.savedExit;
    st.savedExit = undefined;
    if (saved) {
      restoreExitStyle(el, saved);
    }
    st.running.clear();
    st.mountPending = false;
    return;
  }
  if (!wasHidden) return;
  const tracks = parseTracks(el);
  if (tracks.length === 0 && !el.hasAttribute(AE.ATTR_TX_COMPLETE)) return;
  const nextSt = stateOf(el);
  nextSt.running.clear();
  nextSt.activeBoundsTracks?.clear();
  nextSt.mountPending = hasMountTrack(el);
  if (tracks.some((t) => Boolean(t && t.mnt) && isBoundsProp(t.p))) {
    releaseBoundsHold(el);
    const toBounds = readTargetBounds(el, computedStyleOf(el));
    runBoundsTracks(el, tracks, toBounds, toBounds, 'mount');
  }
}

/**
 * Starts completion tracking for the elements under `root` with an
 * `onTransitionComplete` action or layout-bounds transition tracks. A mount
 * transition the browser ran before the runtime loaded (SSR first paint) is
 * picked up from `getAnimations()`, or, when it already ended, completed now.
 */
export function initTransitions(
  root: HTMLElement | Document,
  execute: ExecuteFn | undefined,
): void {
  if (execute) executeFn = execute;
  const doc =
    (root as Node)?.ownerDocument ||
    ((root as Document)?.nodeType === 9 ? (root as Document) : undefined) ||
    (typeof document !== 'undefined' ? document : undefined);
  if (!doc) return;
  if (!boundDocs.has(doc)) {
    boundDocs.add(doc);
    doc.addEventListener('transitionrun', onRun, true);
    doc.addEventListener('transitionend', onEnd, true);
    doc.addEventListener('transitioncancel', onEnd, true);
  }
  const sel = `[${AE.ATTR_TX_COMPLETE}], [${AE.ATTR_TX}*='"b']`;
  const els: Element[] = Array.from(root.querySelectorAll?.(sel) || []);
  if ((root as HTMLElement).matches?.(sel)) els.push(root as HTMLElement);
  for (const node of els) {
    const el = node as HTMLElement;
    const existing = states.get(el);
    if (existing?.initialized) continue;
    const st = stateOf(el);
    st.initialized = true;
    const win = winOf(el);
    const cs =
      win && typeof win.getComputedStyle === 'function'
        ? win.getComputedStyle(el)
        : null;
    const isHidden =
      el.style.display === 'none' || (cs !== null && cs.display === 'none');
    const tracks = parseTracks(el);
    const hasBoundsMount = tracks.some(
      (t) => Boolean(t && t.mnt) && isBoundsProp(t.p),
    );
    // Read before a bounds mount batch (which clears it) starts.
    const mountPending = st.mountPending;
    if (hasBoundsMount && el.isConnected && !isHidden) {
      releaseBoundsHold(el);
      const toBounds = readTargetBounds(el, cs);
      runBoundsTracks(el, tracks, toBounds, toBounds, 'mount');
    }
    if (!mountPending || !el.hasAttribute(AE.ATTR_TX_COMPLETE)) continue;
    const running =
      typeof el.getAnimations === 'function'
        ? (el.getAnimations() as CssTransitionLike[]).filter(
            (a) =>
              a.transitionProperty !== undefined && a.playState === 'running',
          )
        : [];
    if (running.length > 0) {
      st.phase = 'mount';
      st.mountPending = false;
      for (const a of running) {
        if (a.transitionProperty) st.running.add(a.transitionProperty);
      }
    } else if (st.running.has(':bounds')) {
      // The bounds mount batch dispatches the mount completion when it settles.
      st.mountPending = false;
    } else if (el.isConnected && !isHidden) {
      // The first-paint mount transition ended before the runtime arrived.
      st.mountPending = false;
      const raf = win?.requestAnimationFrame
        ? win.requestAnimationFrame.bind(win)
        : requestAnimationFrame;
      raf(() => dispatch(el, 'mount'));
    }
  }
}

let pluginExecute: ExecuteFn | undefined;

const transitionsPlugin = {
  name: 'transitions',
  init(ctx?: {executeAction?: ExecuteFn}) {
    if (typeof ctx?.executeAction === 'function') {
      pluginExecute = ctx.executeAction;
    }
  },
  afterState(root: HTMLElement | Document) {
    initTransitions(root, pluginExecute);
  },
  beforeUpdate: () => snapshotBoundsBeforeUpdate(),
  afterUpdate: () => commitBoundsAfterUpdate(),
  shown: noteTransitionShown,
  unmount: startTransitionUnmount,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.transitions = transitionsPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('transitions', transitionsPlugin);
  }
}
