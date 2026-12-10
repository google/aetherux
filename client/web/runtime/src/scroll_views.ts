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
 * @fileoverview Scroll view primitives (STATE_SEMANTICS.md §13): index scroll
 * and auto-advance (`Aether.scrollToItem`, the lowering of an index
 * `SCROLL_NODE`), the active item (`ae-active-key`), and the `onScroll` /
 * `onScrollStart` / `onScrollEnd` triggers. Snap and edge fade are CSS
 * (`aether.web.css`, `ae-snap` / `ae-fade`).
 *
 * The pure functions mirror `core/src/scroll_primitives.rs`, whose vectors
 * pin them. Positions are along the scroll axis from the logical leading edge
 * (RTL horizontal scrolls are flipped).
 */

import {AE} from './constants';

const SNAP_CENTER = 2;
const SNAP_END = 3;

/** `core/src/scroll_primitives.rs::resolve_align`. */
export function resolveAlign(align: string, snapMode: number): string {
  if (
    align === 'start' ||
    align === 'center' ||
    align === 'end' ||
    align === 'nearest'
  ) {
    return align;
  }
  return snapMode === SNAP_CENTER
    ? 'center'
    : snapMode === SNAP_END
      ? 'end'
      : 'start';
}

/** `core/src/scroll_primitives.rs::clamp_index`; -1 when there are no items. */
export function clampIndex(index: number, count: number): number {
  if (count <= 0) return -1;
  const i = Number.isFinite(index) ? Math.trunc(index) : 0;
  return Math.min(Math.max(i, 0), count - 1);
}

/** `core/src/scroll_primitives.rs::align_offset`. */
export function alignOffset(
  itemStart: number,
  itemEnd: number,
  offset: number,
  viewportLen: number,
  contentLen: number,
  align: string,
): number {
  let target: number;
  if (align === 'center') {
    target = (itemStart + itemEnd) / 2 - viewportLen / 2;
  } else if (align === 'end') {
    target = itemEnd - viewportLen;
  } else if (align === 'nearest') {
    if (itemStart >= offset && itemEnd <= offset + viewportLen) {
      target = offset;
    } else if (itemStart < offset || itemEnd - itemStart > viewportLen) {
      target = itemStart;
    } else {
      target = itemEnd - viewportLen;
    }
  } else {
    target = itemStart;
  }
  const max = Math.max(contentLen - viewportLen, 0);
  return Math.min(Math.max(target, 0), max);
}

/** `core/src/scroll_primitives.rs::active_item`. */
export function activeItem(
  items: Array<[number, number]>,
  viewportStart: number,
  viewportEnd: number,
  snapMode: number,
): number {
  if (snapMode === SNAP_CENTER) {
    const centre = (viewportStart + viewportEnd) / 2;
    let best = -1;
    let bestD = Infinity;
    for (let i = 0; i < items.length; i++) {
      const [s, e] = items[i];
      if (s <= centre && centre < e) return i;
      if (e <= viewportStart || s >= viewportEnd) continue;
      const d = centre < s ? s - centre : centre - e;
      if (d < bestD) {
        best = i;
        bestD = d;
      }
    }
    return best;
  }
  for (let i = 0; i < items.length; i++) {
    const [s, e] = items[i];
    if (e > viewportStart && s < viewportEnd) return i;
  }
  return -1;
}

/** `core/src/scroll_primitives.rs::next_auto_advance`; -1 stops. */
export function nextAutoAdvance(
  current: number,
  count: number,
  loop: boolean,
): number {
  if (count <= 0) return -1;
  if (current + 1 < count) return current + 1;
  return loop && count > 1 ? 0 : -1;
}

// ---------------------------------------------------------------------------
// DOM geometry
// ---------------------------------------------------------------------------

function itemChildren(el: Element): HTMLElement[] {
  const out: HTMLElement[] = [];
  for (const c of Array.from(el.children)) {
    const tag = c.tagName;
    if (tag === 'TEMPLATE' || tag === 'SCRIPT' || tag === 'STYLE') continue;
    if ((c as HTMLElement).hidden) continue;
    // Repeaters and fragments that render as `display: contents` wrappers
    // contribute their children (repeater instances are spliced in).
    if (getComputedStyle(c).display === 'contents') {
      out.push(...itemChildren(c));
      continue;
    }
    out.push(c as HTMLElement);
  }
  return out;
}

/**
 * The logical items of a scroll container: its children, with a single
 * wrapper stack unwrapped and `display: contents` repeaters spliced in.
 */
export function logicalItems(el: Element): HTMLElement[] {
  const kids = itemChildren(el);
  if (
    kids.length === 1 &&
    kids[0].classList.contains(AE.CLASS_STACK) &&
    !kids[0].classList.contains(AE.CLASS_SCROLL)
  ) {
    return itemChildren(kids[0]);
  }
  return kids;
}

interface Axis {
  horizontal: boolean;
  rtl: boolean;
  /** Logical scroll offset from the leading edge. */
  offset: number;
  viewport: number;
  content: number;
}

/**
 * `[offset, progress]` a scroll view writes to its scroll-linked keys (§13):
 * the offset clamped to `[0, extent]` (rounded to 0.1 dp) and its fraction of
 * the extent (4 decimals; 0 when the content does not scroll). Mirrors
 * `core/src/scroll_primitives.rs::scroll_link`.
 */
export function scrollLink(
  offset: number,
  viewport: number,
  content: number,
): [number, number] {
  const extent = Math.max(0, content - viewport);
  const clamped = Number.isFinite(offset)
    ? Math.min(Math.max(offset, 0), extent)
    : 0;
  const progress = extent > 0 ? clamped / extent : 0;
  return [Math.round(clamped * 10) / 10, Math.round(progress * 10000) / 10000];
}

/**
 * The logical position of a horizontal scroll (§13): 0 at the leading edge,
 * growing toward the logical end. `origin` is how the platform reports it in
 * RTL: 0 already logical, 1 negative (`scrollLeft`), 2 from the physical left
 * edge. Mirrors `core/src/scroll_primitives.rs::logical_scroll_position`.
 */
export function logicalScrollPosition(
  position: number,
  viewport: number,
  content: number,
  rtl: boolean,
  origin: number,
): number {
  if (!rtl || origin === 0) return position;
  return origin === 1 ? -position : Math.max(0, content - viewport) - position;
}

function axisOf(el: HTMLElement): Axis {
  const horizontal = el.classList.contains(AE.CLASS_ROW);
  const rtl = horizontal && getComputedStyle(el).direction === 'rtl';
  return {
    horizontal,
    rtl,
    // RTL `scrollLeft` runs from 0 down to -(max).
    offset: horizontal
      ? logicalScrollPosition(el.scrollLeft, 0, 0, rtl, 1)
      : el.scrollTop,
    viewport: horizontal ? el.clientWidth : el.clientHeight,
    content: horizontal ? el.scrollWidth : el.scrollHeight,
  };
}

/** Item spans in the content's logical coordinates. */
function itemSpans(
  el: HTMLElement,
  items: HTMLElement[],
  axis: Axis,
): Array<[number, number]> {
  const c = el.getBoundingClientRect();
  return items.map((it) => {
    const r = it.getBoundingClientRect();
    if (!axis.horizontal) {
      const s = r.top - c.top - el.clientTop + axis.offset;
      return [s, s + r.height];
    }
    const s = axis.rtl
      ? c.right - el.clientLeft - r.right + axis.offset
      : r.left - c.left - el.clientLeft + axis.offset;
    return [s, s + r.width];
  });
}

function scrollToOffset(
  el: HTMLElement,
  axis: Axis,
  offset: number,
  animated: boolean,
): void {
  const behavior = (animated ? 'smooth' : 'auto') as ScrollBehavior;
  if (!axis.horizontal) {
    el.scrollTo({top: offset, behavior});
  } else {
    el.scrollTo({left: axis.rtl ? -offset : offset, behavior});
  }
}

function snapModeOf(el: Element): number {
  const s = el.getAttribute(AE.ATTR_SNAP);
  return s === 'start' ? 1 : s === 'center' ? 2 : s === 'end' ? 3 : 0;
}

// ---------------------------------------------------------------------------
// Index scroll and auto-advance
// ---------------------------------------------------------------------------

/** Options of `Aether.scrollToItem` (the SSR lowering of `ScrollNodeParams`). */
export interface ScrollToItemOptions {
  align?: string;
  animated?: boolean;
  /** `auto_advance_interval_ms`; > 0 starts an auto-advance. */
  interval?: number;
  loop?: boolean;
  /** Whether a user drag cancels the auto-advance (default true). */
  cancel?: boolean;
}

interface AutoAdvance {
  timer: ReturnType<typeof setInterval>;
  stop: () => void;
}

const EXPANDO_AUTO = '__aeAutoAdvance';

/** A windowed repeater range (`ae-window`) as the range registry holds it. */
interface WindowedRangeLike {
  start?: Comment | null;
  windowSize?: number;
  totalCount?: number;
}

interface RangeWindowApiLike {
  growRangeWindow(boundary: WindowedRangeLike, rows: number): number;
  mountedRowCount(boundary: WindowedRangeLike): number;
}

function rangeWindowApi(): RangeWindowApiLike | null {
  const rp = (window as any).AetherPlugins?.range_patching;
  return rp?.growRangeWindow && rp?.mountedRowCount ? rp : null;
}

/** The windowed repeater ranges inside scroll container `el`, in document order. */
function windowedRangesIn(el: HTMLElement): WindowedRangeLike[] {
  const registry: Map<string, unknown> | undefined = (window as any).Aether
    ?._rangeRegistry;
  if (!registry) return [];
  const out: WindowedRangeLike[] = [];
  for (const entry of registry.values()) {
    for (const b of (Array.isArray(entry)
      ? entry
      : [entry]) as WindowedRangeLike[]) {
      if (b?.start && b.windowSize !== undefined && el.contains(b.start))
        out.push(b);
    }
  }
  out.sort((a, b) =>
    a.start!.compareDocumentPosition(b.start!) &
    Node.DOCUMENT_POSITION_FOLLOWING
      ? -1
      : 1,
  );
  return out;
}

/** Rows of `el`'s windowed repeaters not mounted yet (each row is one logical item). */
function unmountedRows(el: HTMLElement): number {
  const api = rangeWindowApi();
  if (!api) return 0;
  let n = 0;
  for (const b of windowedRangesIn(el)) {
    n += Math.max(0, (b.totalCount ?? 0) - api.mountedRowCount(b));
  }
  return n;
}

/** The logical item count, counting rows a windowed repeater has not mounted. */
function logicalCount(el: HTMLElement): number {
  return logicalItems(el).length + unmountedRows(el);
}

/** Mounts windowed-repeater rows until logical item `index` exists. */
function revealItem(el: HTMLElement, index: number): void {
  const api = rangeWindowApi();
  if (!api) return;
  let missing = index + 1 - logicalItems(el).length;
  for (const b of windowedRangesIn(el)) {
    if (missing <= 0) return;
    const more = Math.min(
      missing,
      Math.max(0, (b.totalCount ?? 0) - api.mountedRowCount(b)),
    );
    if (more > 0) api.growRangeWindow(b, more);
    missing -= more;
  }
}

function scrollElToIndex(
  el: HTMLElement,
  index: number,
  align: string,
  animated: boolean,
): number {
  let items = logicalItems(el);
  const i = clampIndex(index, logicalCount(el));
  if (i < 0) return -1;
  if (i >= items.length) {
    // A row past a windowed repeater's window: mounted first (§13).
    revealItem(el, i);
    items = logicalItems(el);
    if (i >= items.length) return -1;
  }
  const axis = axisOf(el);
  const [s, e] = itemSpans(el, [items[i]], axis)[0];
  const target = alignOffset(
    s,
    e,
    axis.offset,
    axis.viewport,
    axis.content,
    resolveAlign(align, snapModeOf(el)),
  );
  scrollToOffset(el, axis, target, animated);
  return i;
}

/**
 * Scrolls the scroll view `targetId` to logical item `index` (clamped), and
 * with `interval > 0` advances one item every interval. A later call on the
 * same target replaces the auto-advance; a user drag cancels it unless
 * `cancel` is false; it stops when the element leaves the document.
 */
export function scrollToItem(
  targetId: string,
  index: unknown,
  opts: ScrollToItemOptions = {},
): void {
  if (typeof document === 'undefined') return;
  const el = document.getElementById(targetId) as HTMLElement | null;
  if (!el) return;
  (el as any)[EXPANDO_AUTO]?.stop();
  const align = opts.align || '';
  const animated = Boolean(opts.animated);
  let current = scrollElToIndex(el, Number(index), align, animated);
  const interval = Number(opts.interval) || 0;
  if (current < 0 || interval <= 0) return;
  const cancelEvents = ['pointerdown', 'wheel', 'touchstart', 'keydown'];
  const stop = () => {
    clearInterval(auto.timer);
    for (const t of cancelEvents) el.removeEventListener(t, stop);
    if ((el as any)[EXPANDO_AUTO] === auto) delete (el as any)[EXPANDO_AUTO];
  };
  const auto: AutoAdvance = {
    timer: setInterval(() => {
      if (!el.isConnected) return stop();
      const next = nextAutoAdvance(
        current,
        logicalCount(el),
        Boolean(opts.loop),
      );
      if (next < 0) return stop();
      current = scrollElToIndex(el, next, align, animated);
    }, interval),
    stop,
  };
  if (opts.cancel !== false) {
    for (const t of cancelEvents) {
      el.addEventListener(t, stop, {passive: true});
    }
  }
  (el as any)[EXPANDO_AUTO] = auto;
}

// ---------------------------------------------------------------------------
// Active item and scroll triggers
// ---------------------------------------------------------------------------

const EXPANDO_TRACKER = '__aeScrollTracker';
const SETTLE_FALLBACK_MS = 120;
const USER_INPUT_WINDOW_MS = 1000;

type ExecuteFn = (expr: string, el?: Element, event?: unknown) => void;

function trackScrollView(el: HTMLElement, executeFn: ExecuteFn): void {
  if ((el as any)[EXPANDO_TRACKER]) return;
  (el as any)[EXPANDO_TRACKER] = true;
  const activeKey = el.getAttribute(AE.ATTR_ACTIVE_KEY) || '';
  // Scroll-linked state (§13): written on mount, then once per frame.
  const offsetKey = el.getAttribute(AE.ATTR_SCROLL_OFFSET_KEY) || '';
  const progressKey = el.getAttribute(AE.ATTR_SCROLL_PROGRESS_KEY) || '';
  let lastLink: [number, number] | undefined;
  const writeLink = () => {
    if (!offsetKey && !progressKey) return;
    const axis = axisOf(el);
    const link = scrollLink(axis.offset, axis.viewport, axis.content);
    if (lastLink && lastLink[0] === link[0] && lastLink[1] === link[1]) return;
    lastLink = link;
    const state = (window as any).Aether?.state;
    if (!state) return;
    if (offsetKey) state[offsetKey] = link[0];
    if (progressKey) state[progressKey] = link[1];
  };
  const onScroll = el.getAttribute(AE.ATTR_ON_SCROLL) || '';
  const onStart = el.getAttribute(AE.ATTR_SCROLL_START) || '';
  const onEnd = el.getAttribute(AE.ATTR_SCROLL_END) || '';
  let lastActive: number | undefined;
  let frame = 0;
  let settleTimer: ReturnType<typeof setTimeout> | undefined;
  let scrolling = false;
  let userInputAt = -Infinity;

  const payload = (type: string) => {
    const items = logicalItems(el);
    const axis = axisOf(el);
    const active = activeItem(
      itemSpans(el, items, axis),
      axis.offset,
      axis.offset + axis.viewport,
      snapModeOf(el),
    );
    return {
      event: {
        type,
        scrollX: Math.abs(el.scrollLeft),
        scrollY: el.scrollTop,
        itemIndex: active,
        itemCount: items.length,
        contentWidth: el.scrollWidth,
        contentHeight: el.scrollHeight,
      },
      active,
    };
  };
  const writeActive = (active: number) => {
    if (!activeKey || active === lastActive) return;
    lastActive = active;
    const state = (window as any).Aether?.state;
    if (state) state[activeKey] = active;
  };
  const onFrame = () => {
    frame = 0;
    writeLink();
    if (!activeKey && !onScroll) return;
    const {event, active} = payload('onScroll');
    writeActive(active);
    if (onScroll) executeFn(onScroll, el, event);
  };
  const settle = () => {
    settleTimer = undefined;
    if (!scrolling) return;
    scrolling = false;
    const {event, active} = payload('onScrollEnd');
    writeActive(active);
    if (onEnd) executeFn(onEnd, el, event);
  };
  const markInput = () => {
    userInputAt = Date.now();
  };
  for (const t of ['pointerdown', 'wheel', 'touchstart', 'keydown']) {
    el.addEventListener(t, markInput, {passive: true});
  }
  el.addEventListener(
    'scroll',
    () => {
      if (!scrolling) {
        scrolling = true;
        // `onScrollStart` is a user drag (§13), not a programmatic scroll.
        if (onStart && Date.now() - userInputAt < USER_INPUT_WINDOW_MS) {
          executeFn(onStart, el, payload('onScrollStart').event);
        }
      }
      if (!frame) frame = requestAnimationFrame(onFrame);
      // `scrollend` settles where supported; the timer is the fallback.
      if (settleTimer !== undefined) clearTimeout(settleTimer);
      settleTimer = setTimeout(settle, SETTLE_FALLBACK_MS);
    },
    {passive: true},
  );
  el.addEventListener('scrollend', () => {
    if (settleTimer !== undefined) clearTimeout(settleTimer);
    settle();
  });
  // The initial active item and scroll-linked values, once laid out.
  if (activeKey) requestAnimationFrame(() => writeActive(payload('').active));
  if (offsetKey || progressKey) requestAnimationFrame(writeLink);
}

/** Attaches the tracker to every scroll view under `root` that needs one. */
export function initScrollViews(
  root: HTMLElement | Document,
  executeFn: ExecuteFn | undefined,
): void {
  if (!executeFn || typeof requestAnimationFrame === 'undefined') return;
  const sel = [
    AE.ATTR_ACTIVE_KEY,
    AE.ATTR_SCROLL_OFFSET_KEY,
    AE.ATTR_SCROLL_PROGRESS_KEY,
    AE.ATTR_ON_SCROLL,
    AE.ATTR_SCROLL_START,
    AE.ATTR_SCROLL_END,
  ]
    .map((a) => `[${a}]`)
    .join(',');
  const els: Element[] = Array.from(root.querySelectorAll?.(sel) || []);
  if ((root as HTMLElement).matches?.(sel)) els.push(root as HTMLElement);
  for (const el of els) trackScrollView(el as HTMLElement, executeFn);
}
