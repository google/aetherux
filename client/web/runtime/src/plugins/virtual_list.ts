import {AE} from '../constants';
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
 * How far ahead of the viewport a windowed list mounts rows, in viewports:
 * Android's `weightedPrefetch`. Light rows (8 nodes or fewer) prefetch one
 * viewport ahead, heavy rows (40 nodes or more) one and a half, linearly in
 * between.
 */
export function weightedPrefetchAheadFraction(meanItemNodes: number): number {
  const t = Math.max(0, Math.min(1, (meanItemNodes - 8) / (40 - 8)));
  return 1.0 + t * (1.5 - 1.0);
}

/** The parts of range_patching's `RangeBoundary` a windowed binding reads. */
interface WindowedRange {
  start?: Comment;
  end?: Comment;
  templateEl?: HTMLTemplateElement;
  windowSize?: number;
  totalCount?: number;
  itemWeight?: number;
  onWindowChange?: (boundary: WindowedRange) => void;
}

/** range_patching's window API. The chunk calls it through the registered
 * plugin rather than importing it, so the main bundle's copy (and its range
 * registry) is the only one. */
interface RangeWindowApi {
  growRangeWindow(boundary: WindowedRange, rows: number): number;
  mountedRowCount(boundary: WindowedRange): number;
  windowChunk(): number;
}

/** Rows mounted per slice of a growing window (`perfFlags.repeaterGrowthSlice`),
 * at least 1 and at most the chunk. */
function growthSlice(chunk: number): number {
  const configured = Number(
    (window as any).Aether?.perfFlags?.repeaterGrowthSlice,
  );
  const slice =
    Number.isFinite(configured) && configured > 0 ? Math.floor(configured) : 16;
  return Math.min(Math.max(slice, 1), chunk);
}

/** Another slice is mounted in the same idle period while more than this much
 * of it is left. */
const IDLE_SLICE_BUDGET_MS = 4;

/** The longest a pending slice waits for idle time. */
const IDLE_SLICE_TIMEOUT_MS = 100;

function rangeWindowApi(): RangeWindowApi | null {
  const rp = (window as any).AetherPlugins?.range_patching;
  return rp?.growRangeWindow && rp?.mountedRowCount && rp?.windowChunk
    ? rp
    : null;
}

/**
 * The observer root for rows under `node`: the nearest `.ae-scroll` ancestor
 * when it actually scrolls, else the viewport (`null`). A scroll view without
 * a bounded height grows with its content and the page scrolls instead;
 * rooting the observer at it would see every row as visible.
 */
function observerRootOf(node: Node): HTMLElement | null {
  for (let el = node.parentElement; el; el = el.parentElement) {
    if (el.classList.contains(AE.CLASS_SCROLL)) {
      return el.scrollHeight > el.clientHeight + 1 ? el : null;
    }
  }
  return null;
}

/** The first root element of row `row` of `boundary`. */
function rowElement(boundary: WindowedRange, row: number): Element | null {
  const roots = Math.max(1, boundary.templateEl?.content.children.length ?? 1);
  let seen = 0;
  for (
    let n = boundary.start?.nextSibling ?? null;
    n && n !== boundary.end;
    n = n.nextSibling
  ) {
    if (n.nodeType !== Node.ELEMENT_NODE) continue;
    if (seen === row * roots) return n as Element;
    seen++;
  }
  return null;
}

/**
 * Grows windowed range `boundary` (`ae-window`) as the user scrolls toward its
 * end: when a mounted row about half a chunk from the end, or the last mounted
 * row, comes within the prefetch distance of the scroll container's viewport,
 * the next chunk of rows is mounted.
 *
 * The chunk is mounted in slices of `perfFlags.repeaterGrowthSlice` rows (16,
 * Android's `MIN_REPEATER_CHUNK`): the first slice right away, the rest in idle
 * time, as many per idle period as fit (`requestIdleCallback`, with a timeout
 * so a fling that leaves no idle time still gets its rows; `setTimeout` where
 * it is missing). Mounting a whole chunk inside the observer callback put up to
 * ~18 ms of DOM work into one frame mid-fling. A slice of the whole chunk or
 * more mounts it in one batch, as before.
 *
 * Only existing rows are observed -- no sentinel, spacer or placeholder is
 * added to the list -- so `gap`, `:last-child` and `:nth-child` see exactly the
 * rows an unwindowed list would have.
 */
export function bindWindowedRange(boundary: WindowedRange): {
  unbind: () => void;
} {
  const api = rangeWindowApi();
  if (!api || !boundary.start || typeof IntersectionObserver === 'undefined') {
    return {unbind: () => {}};
  }
  const chunk = api.windowChunk();
  const slice = growthSlice(chunk);
  const ahead = weightedPrefetchAheadFraction(boundary.itemWeight ?? 12);
  const observed = new Set<Element>();
  let unbound = false;
  /** Rows of the current chunk not mounted yet. */
  let pending = 0;
  let scheduled = false;

  function hasMore(): boolean {
    return (boundary.windowSize ?? 0) < (boundary.totalCount ?? 0);
  }

  /** Mounts one slice, or (in an idle period) as many as fit, then schedules
   * the rest. Each growth re-targets the observer through `onWindowChange`. */
  function pump(deadline?: {
    didTimeout?: boolean;
    timeRemaining(): number;
  }): void {
    scheduled = false;
    do {
      if (unbound || pending <= 0 || !hasMore()) {
        pending = 0;
        return;
      }
      const step = Math.min(slice, pending);
      pending -= step;
      api!.growRangeWindow(boundary, step);
    } while (
      deadline &&
      !deadline.didTimeout &&
      deadline.timeRemaining() > IDLE_SLICE_BUDGET_MS
    );
    if (pending > 0) schedulePump();
  }

  function schedulePump(): void {
    if (scheduled || unbound) return;
    scheduled = true;
    const ric = (window as any).requestIdleCallback;
    if (typeof ric === 'function') {
      ric.call(window, pump, {timeout: IDLE_SLICE_TIMEOUT_MS});
    } else {
      setTimeout(() => pump(), 0);
    }
  }

  const io = new IntersectionObserver(
    (entries) => {
      if (unbound || !entries.some((e) => e.isIntersecting)) return;
      if (!hasMore()) return;
      pending = Math.max(pending, chunk);
      if (!scheduled) pump();
    },
    {
      root: observerRootOf(boundary.start),
      rootMargin: `0px 0px ${Math.round(ahead * 100)}% 0px`,
    },
  );

  function retarget(): void {
    if (unbound) return;
    if (!boundary.start?.isConnected) {
      unbind();
      return;
    }
    // Re-observing delivers a fresh entry, so a list whose total grew while
    // its end was already in view keeps growing.
    for (const el of observed) io.unobserve(el);
    observed.clear();
    if (boundary.windowSize === undefined) return;
    const rows = api!.mountedRowCount(boundary);
    if (rows === 0 || (boundary.totalCount ?? 0) <= rows) return;
    for (const row of [
      Math.max(0, rows - Math.floor(chunk / 2) - 1),
      rows - 1,
    ]) {
      const el = rowElement(boundary, row);
      if (el && !observed.has(el)) {
        observed.add(el);
        io.observe(el);
      }
    }
  }

  function unbind(): void {
    unbound = true;
    io.disconnect();
    observed.clear();
    if (boundary.onWindowChange === retarget)
      boundary.onWindowChange = undefined;
  }

  boundary.onWindowChange = retarget;
  retarget();
  return {unbind};
}

/** Live windowed bindings, by range start marker. */
const windowedBindings = new Map<Comment, {unbind: () => void}>();

/** Binds every windowed range in the range registry that is not bound yet,
 * and drops the bindings of ranges that left the document. */
export function bindWindowedRanges(): void {
  for (const [start, binding] of windowedBindings) {
    if (!start.isConnected) {
      binding.unbind();
      windowedBindings.delete(start);
    }
  }
  const registry: Map<string, WindowedRange[]> | undefined = (window as any)
    .Aether?._rangeRegistry;
  if (!registry) return;
  for (const entry of registry.values()) {
    for (const boundary of Array.isArray(entry) ? entry : [entry]) {
      const start = boundary?.start;
      if (!start?.isConnected) continue;
      seedWindowAttrs(boundary);
      if (boundary.windowSize === undefined) continue;
      if (windowedBindings.has(start)) continue;
      windowedBindings.set(start, bindWindowedRange(boundary));
    }
  }
}

// ---------------------------------------------------------------------------
// `<ScrollView virtualized>` (`ae-virtual="true"`): DOM recycling.
// ---------------------------------------------------------------------------

/** Row extents along a virtualized list's scroll axis. Each row occupies its
 * size plus the list's gap; the last row has no trailing gap. */
export interface RowExtentIndex {
  readonly count: number;
  /** Sets row `index`'s size and returns how much it changed. */
  setHeight(index: number, px: number): number;
  /** Row `index`'s size. */
  heightOf(index: number): number;
  /** Where row `index` starts (`offsetOf(count)` is the end of the last gap). */
  offsetOf(index: number): number;
  /** The extent of every row and the gaps between them. */
  totalHeight(): number;
  /** The row at `offsetPx` (clamped to the list). */
  indexAtOffset(offsetPx: number): number;
  /** Resizes to `count` rows; new rows get `defaultHeight`. */
  resize(count: number, defaultHeight: number): void;
}

/** Rows of one fixed size (`itemHeight` / `ae-row-height`): O(1) arithmetic. */
export class FixedHeightIndex implements RowExtentIndex {
  constructor(
    public count: number,
    private readonly rowHeight: number,
    private readonly gapPx: number,
  ) {}

  setHeight(): number {
    return 0;
  }

  heightOf(): number {
    return this.rowHeight;
  }

  offsetOf(index: number): number {
    return (
      Math.max(0, Math.min(index, this.count)) * (this.rowHeight + this.gapPx)
    );
  }

  totalHeight(): number {
    return this.count > 0 ? this.offsetOf(this.count) - this.gapPx : 0;
  }

  indexAtOffset(offsetPx: number): number {
    if (this.count === 0) return 0;
    const i = Math.floor(Math.max(0, offsetPx) / (this.rowHeight + this.gapPx));
    return Math.min(this.count - 1, i);
  }

  resize(count: number): void {
    this.count = count;
  }
}

/**
 * Variable row sizes (feed cards without `itemHeight`) in a Fenwick tree:
 * updating a size, a row's offset and the row at an offset are all O(log N).
 */
export class FenwickHeightIndex implements RowExtentIndex {
  private tree = new Float64Array(1);
  private heights = new Float64Array(0);
  private measured = new Uint8Array(0);
  count = 0;

  constructor(
    count: number,
    defaultHeight: number,
    private readonly gapPx: number,
  ) {
    this.resize(count, defaultHeight);
  }

  setHeight(index: number, heightPx: number): number {
    if (index < 0 || index >= this.count || !(heightPx >= 0)) return 0;
    const delta = heightPx - this.heights[index];
    this.measured[index] = 1;
    if (delta === 0) return 0;
    this.heights[index] = heightPx;
    for (let i = index + 1; i <= this.count; i += i & -i) this.tree[i] += delta;
    return delta;
  }

  heightOf(index: number): number {
    return this.heights[index] ?? 0;
  }

  /** The extent of the first `k` rows, gaps included. */
  private prefix(k: number): number {
    let sum = 0;
    for (let i = Math.max(0, Math.min(k, this.count)); i > 0; i -= i & -i)
      sum += this.tree[i];
    return sum;
  }

  offsetOf(index: number): number {
    return this.prefix(index);
  }

  totalHeight(): number {
    return this.count > 0 ? this.prefix(this.count) - this.gapPx : 0;
  }

  indexAtOffset(offsetPx: number): number {
    if (this.count === 0 || offsetPx <= 0) return 0;
    // Binary lifting: the most rows whose extent fits within `offsetPx`.
    let pos = 0;
    let rest = offsetPx;
    let step = 1;
    while (step * 2 <= this.count) step *= 2;
    for (; step > 0; step >>= 1) {
      const next = pos + step;
      if (next <= this.count && this.tree[next] <= rest) {
        pos = next;
        rest -= this.tree[next];
      }
    }
    return Math.min(this.count - 1, pos);
  }

  /** The mean size of the measured rows, or `fallback` if none are. */
  meanMeasured(fallback: number): number {
    let sum = 0;
    let n = 0;
    for (let i = 0; i < this.count; i++) {
      if (this.measured[i]) {
        sum += this.heights[i];
        n++;
      }
    }
    return n > 0 ? sum / n : fallback;
  }

  resize(count: number, defaultHeight: number): void {
    const heights = new Float64Array(count);
    const measured = new Uint8Array(count);
    const kept = Math.min(count, this.count);
    heights.set(this.heights.subarray(0, kept));
    measured.set(this.measured.subarray(0, kept));
    heights.fill(defaultHeight, kept);
    // O(N) build: every node adds itself to its parent.
    const tree = new Float64Array(count + 1);
    for (let i = 1; i <= count; i++) {
      tree[i] += heights[i - 1] + this.gapPx;
      const parent = i + (i & -i);
      if (parent <= count) tree[parent] += tree[i];
    }
    this.heights = heights;
    this.measured = measured;
    this.tree = tree;
    this.count = count;
  }
}

/** A span along the scroll axis, in client coordinates. */
export interface AxisSpan {
  start: number;
  size: number;
}

/** The layout reads a virtualized list makes (replaceable: JSDOM has no layout). */
export interface VirtualMetrics {
  /** The visible part of the scroll axis. */
  viewport(container: HTMLElement, horizontal: boolean): AxisSpan;
  /** A row's border box along the scroll axis. */
  rowSpan(row: HTMLElement, horizontal: boolean): AxisSpan;
  /** The gap between the list's rows. */
  gap(parent: Element, horizontal: boolean): number;
  /** A row's own (authored) leading and trailing margins. */
  baseMargins(row: HTMLElement, horizontal: boolean): [number, number];
  /** Scrolls the list by `delta` along its axis. */
  scrollBy(container: HTMLElement, horizontal: boolean, delta: number): void;
}

function scrolls(container: HTMLElement, horizontal: boolean): boolean {
  return horizontal
    ? container.scrollWidth > container.clientWidth + 1
    : container.scrollHeight > container.clientHeight + 1;
}

export const domVirtualMetrics: VirtualMetrics = {
  viewport(container, horizontal) {
    if (scrolls(container, horizontal)) {
      const r = container.getBoundingClientRect();
      return horizontal
        ? {start: r.left + container.clientLeft, size: container.clientWidth}
        : {start: r.top + container.clientTop, size: container.clientHeight};
    }
    // An unbounded scroll view grows with its rows; the page scrolls.
    return {
      start: 0,
      size: horizontal ? window.innerWidth : window.innerHeight,
    };
  },
  rowSpan(row, horizontal) {
    const r = row.getBoundingClientRect();
    return horizontal
      ? {start: r.left, size: r.width}
      : {start: r.top, size: r.height};
  },
  gap(parent, horizontal) {
    const cs = getComputedStyle(parent);
    return parseFloat(horizontal ? cs.columnGap : cs.rowGap) || 0;
  },
  baseMargins(row, horizontal) {
    const cs = getComputedStyle(row);
    return horizontal
      ? [
          parseFloat(cs.marginInlineStart) || 0,
          parseFloat(cs.marginInlineEnd) || 0,
        ]
      : [
          parseFloat(cs.marginBlockStart) || 0,
          parseFloat(cs.marginBlockEnd) || 0,
        ];
  },
  scrollBy(container, horizontal, delta) {
    const target = scrolls(container, horizontal) ? container : null;
    if (horizontal) {
      if (target) target.scrollLeft += delta;
      else window.scrollBy(delta, 0);
    } else if (target) {
      target.scrollTop += delta;
    } else {
      window.scrollBy(0, delta);
    }
  },
};

/** The parts of range_patching's `RangeBoundary` a virtualized binding uses. */
interface VirtualRange extends WindowedRange {
  stateKey?: string;
  sliceStart?: number;
  ensureIndex?: (index: number) => void;
}

/** range_patching's slice API (called through the registered plugin). */
interface RangeSliceApi {
  setRangeSlice(
    boundary: VirtualRange,
    start: number,
    end: number,
    options?: {items?: any[]; rebind?: boolean},
  ): {start: number; end: number};
  mountedRowCount(boundary: VirtualRange): number;
}

function rangeSliceApi(): RangeSliceApi | null {
  const rp = (window as any).AetherPlugins?.range_patching;
  return rp?.setRangeSlice && rp?.mountedRowCount ? rp : null;
}

/** The repeater range a virtualized container shows (its first one). */
function virtualRangeIn(container: HTMLElement): VirtualRange | null {
  const registry: Map<string, VirtualRange[]> | undefined = (window as any)
    .Aether?._rangeRegistry;
  if (!registry) return null;
  for (const entry of registry.values()) {
    for (const b of Array.isArray(entry) ? entry : [entry]) {
      const parent = b?.start?.parentElement;
      if (
        b?.end &&
        parent &&
        (parent === container || container.contains(parent))
      ) {
        // Not a range of a virtualized list nested inside this one.
        const owner = parent.closest(`[${AE.ATTR_VIRTUAL}="true"]`);
        if (owner === container) {
          seedWindowAttrs(b);
          return b;
        }
      }
    }
  }
  return null;
}

export interface VirtualScrollOptions {
  container: HTMLElement;
  /** A fixed row size; defaults to the container's `ae-row-height`. */
  itemHeight?: number;
  /** Rows mounted beyond the prefetch distance on each side (`ae-overscan`). */
  overscan?: number;
  metrics?: VirtualMetrics;
}

export interface VirtualScrollBinding {
  unbind: () => void;
  /** Recomputes the mounted slice for the current scroll position. */
  refresh: () => void;
  /** The mounted slice, `[start, end)`. */
  slice: () => {start: number; end: number};
  /** The row extent index (for tests and diagnostics). */
  index: () => RowExtentIndex;
}

const noBinding: VirtualScrollBinding = {
  unbind: () => {},
  refresh: () => {},
  slice: () => ({start: 0, end: 0}),
  index: () => new FixedHeightIndex(0, 0, 0),
};

/** Fallback row size of a variable-height list with nothing measured yet. */
const DEFAULT_ROW_SIZE = 120;
const DEFAULT_OVERSCAN = 2;

/**
 * Virtualizes `<ScrollView virtualized>`: only the rows near the viewport are
 * in the DOM, and rows leaving it are recycled into rows entering it. The
 * extent of the unmounted rows goes on the first and last mounted rows'
 * margins -- no spacer, placeholder or hidden element is added -- so selectors
 * see only real rows. Rows are a fixed size with `itemHeight`, and measured
 * (variable-height feed cards) without it.
 */
export function bindVirtualScroll(
  options: VirtualScrollOptions,
): VirtualScrollBinding {
  const container = options.container;
  const api = rangeSliceApi();
  const boundary = container ? virtualRangeIn(container) : null;
  if (!container || !api || !boundary?.start || !boundary.end) return noBinding;
  const metrics = options.metrics ?? domVirtualMetrics;
  const horizontal = container.classList.contains(AE.CLASS_ROW);
  const parent = boundary.start.parentElement!;
  const rowSize =
    options.itemHeight ??
    (parseFloat(container.getAttribute(AE.ATTR_ROW_HEIGHT) ?? '') || 0);
  const overscan =
    options.overscan ??
    (parseInt(container.getAttribute(AE.ATTR_OVERSCAN) ?? '', 10) ||
      DEFAULT_OVERSCAN);
  const ahead = weightedPrefetchAheadFraction(boundary.itemWeight ?? 12);
  const gap = metrics.gap(parent, horizontal);

  const mountedRows = (): HTMLElement[] => {
    const out: HTMLElement[] = [];
    for (
      let n = boundary.start!.nextSibling;
      n && n !== boundary.end;
      n = n.nextSibling
    ) {
      if (n.nodeType === Node.ELEMENT_NODE) out.push(n as HTMLElement);
    }
    return out;
  };

  // Whatever the server rendered is the starting slice.
  boundary.sliceStart ??= 0;
  const initialRows = mountedRows();
  boundary.totalCount ??= boundary.sliceStart + initialRows.length;
  const index: RowExtentIndex =
    rowSize > 0
      ? new FixedHeightIndex(boundary.totalCount, rowSize, gap)
      : new FenwickHeightIndex(boundary.totalCount, DEFAULT_ROW_SIZE, gap);
  if (index instanceof FenwickHeightIndex) {
    initialRows.forEach((row, i) =>
      index.setHeight(
        boundary.sliceStart! + i,
        metrics.rowSpan(row, horizontal).size,
      ),
    );
    index.resize(index.count, index.meanMeasured(DEFAULT_ROW_SIZE));
  }

  const savedOverflowAnchor = container.style.overflowAnchor;
  // This binding keeps the viewport anchored itself; the browser's anchoring
  // (Chrome) would compensate a second time.
  container.style.overflowAnchor = 'none';

  const startProp = horizontal ? 'marginInlineStart' : 'marginBlockStart';
  const endProp = horizontal ? 'marginInlineEnd' : 'marginBlockEnd';
  let leadRow: HTMLElement | null = null;
  let trailRow: HTMLElement | null = null;
  /** The extent of the unmounted rows before the slice, on `leadRow`. */
  let leadExtent = 0;
  // A row's own inline margin, saved while the row carries an edge margin.
  const restoreEdge = (
    row: HTMLElement | null,
    prop: typeof startProp | typeof endProp,
  ) => {
    const key = `__ae_${prop}`;
    if (!row || !(key in row)) return;
    row.style[prop] = (row as any)[key];
    delete (row as any)[key];
  };
  const setEdge = (
    row: HTMLElement,
    prop: typeof startProp | typeof endProp,
    extra: number,
  ) => {
    const key = `__ae_${prop}`;
    if (!(key in row)) (row as any)[key] = row.style[prop] ?? '';
    row.style[prop] = (row as any)[key];
    const base = metrics.baseMargins(row, horizontal)[
      prop === startProp ? 0 : 1
    ];
    row.style[prop] = `${base + extra}px`;
  };
  const applyEdges = (rows: HTMLElement[], start: number, end: number) => {
    const lead = rows[0] ?? null;
    const trail = rows[rows.length - 1] ?? null;
    if (leadRow !== lead) restoreEdge(leadRow, startProp);
    if (trailRow !== trail) restoreEdge(trailRow, endProp);
    if (lead && trail) {
      // A row that is both lead and trail gets both margins.
      if (leadRow === lead) restoreEdge(lead, startProp);
      if (trailRow === trail) restoreEdge(trail, endProp);
      leadExtent = index.offsetOf(start);
      setEdge(lead, startProp, leadExtent);
      setEdge(
        trail,
        endProp,
        index.offsetOf(index.count) - index.offsetOf(end),
      );
    }
    if (!lead) leadExtent = 0;
    leadRow = lead;
    trailRow = trail;
  };

  /** The first row in view, from the last update. */
  let firstVisible = 0;

  const measure = (rows: HTMLElement[], start: number) => {
    if (rowSize > 0) return;
    rows.forEach((row, i) =>
      index.setHeight(start + i, metrics.rowSpan(row, horizontal).size),
    );
  };

  const observed = new Set<HTMLElement>();
  const ro =
    rowSize > 0 || typeof ResizeObserver === 'undefined'
      ? null
      : new ResizeObserver((entries) => {
          let scrollFix = 0;
          for (const entry of entries) {
            const row = entry.target as HTMLElement;
            const i = (row as any).__aeItemIndex;
            if (typeof i !== 'number' || !row.isConnected) continue;
            const box = (entry as any).borderBoxSize?.[0];
            const size = box
              ? horizontal
                ? box.inlineSize
                : box.blockSize
              : metrics.rowSpan(row, horizontal).size;
            const delta = index.setHeight(i, size);
            // A row above the viewport changed size: keep the viewport still.
            if (i < firstVisible) scrollFix += delta;
          }
          if (scrollFix) metrics.scrollBy(container, horizontal, scrollFix);
          schedule();
        });
  const observeRows = (rows: HTMLElement[]) => {
    if (!ro) return;
    const live = new Set(rows);
    for (const row of observed) {
      if (!live.has(row)) {
        ro.unobserve(row);
        observed.delete(row);
      }
    }
    for (const row of rows) {
      if (!observed.has(row)) {
        ro.observe(row);
        observed.add(row);
      }
    }
  };

  let unbound = false;
  let rebindPending = false;

  function update(rebind = false): void {
    if (unbound) return;
    if (!boundary!.start?.isConnected) {
      unbind();
      return;
    }
    const total = boundary!.totalCount ?? 0;
    if (index.count !== total) {
      index.resize(
        total,
        index instanceof FenwickHeightIndex
          ? index.meanMeasured(DEFAULT_ROW_SIZE)
          : rowSize,
      );
    }
    let rows = mountedRows();
    let start = boundary!.sliceStart ?? 0;
    measure(rows, start);

    // Where row 0 would start: the first mounted row, less the extent its
    // margin stands in for.
    const vp = metrics.viewport(container, horizontal);
    const origin = rows.length
      ? metrics.rowSpan(rows[0], horizontal).start -
        (rows[0] === leadRow ? leadExtent : 0)
      : vp.start;
    const top = vp.start - origin;
    const bottom = top + vp.size;
    firstVisible = index.indexAtOffset(top);

    // Anchor: the first mounted row in view, to hold still across the move.
    let anchor: HTMLElement | null = null;
    let anchorStart = 0;
    for (const row of rows) {
      const span = metrics.rowSpan(row, horizontal);
      if (span.start + span.size > vp.start) {
        anchor = row;
        anchorStart = span.start;
        break;
      }
    }

    const first = Math.max(
      0,
      index.indexAtOffset(top - vp.size * 0.5) - overscan,
    );
    const last = Math.min(
      total - 1,
      index.indexAtOffset(bottom + vp.size * ahead) + overscan,
    );
    const end = total === 0 ? 0 : last + 1;
    if (first !== start || end !== start + rows.length || rebind) {
      ({start} = api!.setRangeSlice(boundary!, first, end, {rebind}));
      rows = mountedRows();
      measure(rows, start);
    }
    applyEdges(rows, start, start + rows.length);
    observeRows(rows);

    if (anchor?.isConnected && anchor.parentNode === parent) {
      const shift = metrics.rowSpan(anchor, horizontal).start - anchorStart;
      if (Math.abs(shift) > 0.5) metrics.scrollBy(container, horizontal, shift);
    }
  }

  let frame = 0;
  function schedule(): void {
    if (frame || unbound) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const rebind = rebindPending;
      rebindPending = false;
      update(rebind);
    });
  }

  const onScroll = () => schedule();
  container.addEventListener('scroll', onScroll, {passive: true});
  window.addEventListener('scroll', onScroll, {passive: true});
  window.addEventListener('resize', onScroll, {passive: true});

  // range_patching re-rendered the slice for new data; move it to the
  // viewport now so the list never shows a stale slice.
  const onWindowChange = () => update(false);
  boundary.onWindowChange = onWindowChange;
  boundary.ensureIndex = (target: number) => {
    const total = boundary.totalCount ?? 0;
    if (target < 0 || target >= total) return;
    const span = Math.max(1, mountedRowCount());
    const start = Math.max(0, Math.min(target, total - span));
    api.setRangeSlice(boundary, start, start + span);
    const rows = mountedRows();
    measure(rows, start);
    applyEdges(rows, start, start + rows.length);
    const row = rows[target - start];
    if (row) {
      const delta =
        metrics.rowSpan(row, horizontal).start -
        metrics.viewport(container, horizontal).start;
      metrics.scrollBy(container, horizontal, delta);
    }
    update(false);
  };

  function mountedRowCount(): number {
    return api!.mountedRowCount(boundary!);
  }

  function unbind(): void {
    if (unbound) return;
    unbound = true;
    if (frame) cancelAnimationFrame(frame);
    container.removeEventListener('scroll', onScroll);
    window.removeEventListener('scroll', onScroll);
    window.removeEventListener('resize', onScroll);
    ro?.disconnect();
    observed.clear();
    restoreEdge(leadRow, startProp);
    restoreEdge(trailRow, endProp);
    leadRow = trailRow = null;
    container.style.overflowAnchor = savedOverflowAnchor;
    if (boundary!.onWindowChange === onWindowChange)
      boundary!.onWindowChange = undefined;
  }

  update(false);
  return {
    unbind,
    refresh: () => update(false),
    slice: () => {
      const start = boundary.sliceStart ?? 0;
      return {start, end: start + mountedRowCount()};
    },
    index: () => index,
  };
}

/** Live virtualized bindings, by container. */
const virtualBindings = new Map<HTMLElement, VirtualScrollBinding>();

/** Binds every `ae-virtual` container under `root` that is not bound yet,
 * and drops the bindings of containers that left the document. */
export function bindVirtualContainers(root: ParentNode = document): void {
  for (const [el, binding] of virtualBindings) {
    if (!el.isConnected) {
      binding.unbind();
      virtualBindings.delete(el);
    }
  }
  root.querySelectorAll?.(`[${AE.ATTR_VIRTUAL}="true"]`).forEach((el) => {
    const container = el as HTMLElement;
    if (virtualBindings.has(container)) return;
    const binding = bindVirtualScroll({container});
    if (binding !== noBinding) virtualBindings.set(container, binding);
  });
}

interface PerfFlags {
  lazyScrollByDefault?: boolean;
  repeaterWindow?: number;
  lazyScrollMinItems?: number;
}

function perfFlags(): PerfFlags {
  return ((window as any).Aether?.perfFlags ?? {}) as PerfFlags;
}

/** The growth step of a windowed range: `repeaterWindow`, at least 16 rows. */
export function windowChunk(): number {
  const configured = Number(perfFlags().repeaterWindow);
  return Math.max(
    Number.isFinite(configured) && configured > 0 ? configured : 48,
    16,
  );
}

/** How many rows of `boundary` are in the DOM. */
export function mountedRowCount(boundary: any): number {
  const rp = (window as any).AetherPlugins?.range_patching;
  const items = rp?.getItemElementsInRange?.(boundary) ?? [];
  const roots = Math.max(1, boundary.templateEl?.content.children.length ?? 1);
  return Math.floor(items.length / roots);
}

export interface RangeSliceOptions {
  items?: any[];
  rebind?: boolean;
}

/**
 * Mounts rows `start .. end - 1` of virtualized range `boundary`, recycling
 * its row elements: rows that stay in the slice are left alone, rows that
 * leave it are rebound to the rows entering it (or parked in the range's pool),
 * and new elements are cloned from the template only when no row is free.
 */
export function setRangeSlice(
  boundary: any,
  start: number,
  end: number,
  options: RangeSliceOptions = {},
): {start: number; end: number} {
  const rp = (window as any).AetherPlugins?.range_patching;
  const tpl = boundary.templateEl as HTMLTemplateElement | undefined;
  if (!rp || !tpl || !boundary.start || !boundary.end)
    return {start: 0, end: 0};
  const items: any[] = options.items ?? rp.currentVisibleItems(boundary);
  const n = items.length;
  const s = Math.max(0, Math.min(start, n));
  const e = Math.max(s, Math.min(end, n));
  boundary.totalCount = n;
  const parent = boundary.end.parentNode!;
  const ctx = rp.getBindingContext();

  if (tpl.content.children.length !== 1) {
    const range = document.createRange();
    range.setStartAfter(boundary.start);
    range.setEndBefore(boundary.end);
    range.deleteContents();
    parent.insertBefore(
      rp.instantiateItemRange(tpl, items, s, e),
      boundary.end,
    );
    boundary.sliceStart = s;
    return {start: s, end: e};
  }

  const plan = rp.getTemplatePlan(tpl);
  const sharedRowProps = ctx
    ? rp.makeRowProps(ctx, plan.itemVar, plan.indexVar, undefined, 0)
    : null;
  const rows: HTMLElement[] = rp.getItemElementsInRange(boundary);
  const oldStart = boundary.sliceStart ?? 0;
  const oldEnd = oldStart + rows.length;
  const keepStart = Math.max(s, oldStart);
  const keepEnd = Math.min(e, oldEnd);
  const pool: HTMLElement[] = (boundary.rowPool ??= []);
  const free: HTMLElement[] = [];
  const kept: HTMLElement[] = [];
  rows.forEach((row, i) => {
    const index = oldStart + i;
    if (keepStart < keepEnd && index >= keepStart && index < keepEnd) {
      kept.push(row);
      if (options.rebind) {
        rp.updateItemElementInPlace(
          row,
          tpl,
          items[index],
          index,
          boundary.start,
          ctx,
          plan,
          sharedRowProps,
        );
      }
    } else {
      parent.removeChild(row);
      free.push(row);
    }
  });

  let proto: DocumentFragment | null = null;
  const makeRow = (index: number): Node => {
    const reused = free.pop() ?? pool.pop();
    if (reused) {
      rp.updateItemElementInPlace(
        reused,
        tpl,
        items[index],
        index,
        boundary.start,
        ctx,
        plan,
        sharedRowProps,
      );
      return reused;
    }
    proto ??= document.importNode(tpl.content, true);
    return rp.instantiateFromPlan(
      plan,
      proto.cloneNode(true) as DocumentFragment,
      ctx,
      items[index],
      index,
      sharedRowProps,
    );
  };

  const hasKept = kept.length > 0;
  const headEnd = hasKept ? keepStart : e;
  const head = document.createDocumentFragment();
  for (let i = s; i < headEnd; i++) head.appendChild(makeRow(i));
  parent.insertBefore(head, hasKept ? kept[0] : boundary.end);
  if (hasKept) {
    const tail = document.createDocumentFragment();
    for (let i = keepEnd; i < e; i++) tail.appendChild(makeRow(i));
    parent.insertBefore(tail, boundary.end);
  }

  const cap = Math.max(16, 2 * (e - s));
  for (const row of free) {
    if (pool.length >= cap) break;
    pool.push(row);
  }
  boundary.sliceStart = s;
  return {start: s, end: e};
}

export function refreshRangeSlice(boundary: any, extra: number): void {
  const start = boundary.sliceStart ?? 0;
  setRangeSlice(boundary, start, start + mountedRowCount(boundary) + extra, {
    rebind: true,
  });
  boundary.onWindowChange?.(boundary);
}

/**
 * Grows windowed range `boundary` by `additionalRows` (never past the list)
 * and mounts the rows that brings into the window.
 */
export function growRangeWindow(boundary: any, additionalRows: number): number {
  const rp = (window as any).AetherPlugins?.range_patching;
  const tpl = boundary.templateEl as HTMLTemplateElement | undefined;
  if (
    !rp ||
    boundary.windowSize === undefined ||
    !tpl ||
    !boundary.start ||
    !boundary.end
  ) {
    return 0;
  }
  const visible: any[] = rp.currentVisibleItems(boundary);
  boundary.totalCount = visible.length;
  tpl.setAttribute(AE.ATTR_TOTAL, String(visible.length));
  const grown = Math.min(
    boundary.windowSize + Math.max(0, additionalRows),
    visible.length,
  );
  if (grown > boundary.windowSize) {
    boundary.windowSize = grown;
    tpl.setAttribute(AE.ATTR_WINDOW, String(grown));
  }
  const mounted = mountedRowCount(boundary);
  const target = Math.min(visible.length, boundary.windowSize);
  let added = 0;
  if (target > mounted) {
    boundary.end.parentNode?.insertBefore(
      rp.instantiateItemRange(
        tpl,
        visible,
        mounted,
        target,
        (boundary.keyMap ??= new Map<string, HTMLElement>()),
      ),
      boundary.end,
    );
    added = target - mounted;
  }
  boundary.onWindowChange?.(boundary);
  return added;
}

function readIntAttr(el: Element, name: string): number | undefined {
  const raw = el.getAttribute(name);
  if (raw === null) return undefined;
  const v = parseInt(raw, 10);
  return Number.isFinite(v) && v >= 0 ? v : undefined;
}

function seedWindowAttrs(boundary: any): void {
  const tpl = boundary?.templateEl as Element | undefined;
  if (!tpl) return;
  if (boundary.windowSize === undefined && tpl.hasAttribute(AE.ATTR_WINDOW)) {
    boundary.windowSize = readIntAttr(tpl, AE.ATTR_WINDOW);
  }
  if (boundary.totalCount === undefined && tpl.hasAttribute(AE.ATTR_TOTAL)) {
    boundary.totalCount = readIntAttr(tpl, AE.ATTR_TOTAL);
    boundary.itemWeight = readIntAttr(tpl, AE.ATTR_ITEM_WEIGHT);
  }
}

function prepareRangeUpdate(
  boundary: any,
  templateEl: HTMLTemplateElement,
  visibleItems: unknown,
  rangeKey: string,
): number {
  seedWindowAttrs(boundary);
  const visibleLen = Array.isArray(visibleItems) ? visibleItems.length : 0;
  if (boundary.sliceStart !== undefined) {
    const items = Array.isArray(visibleItems) ? visibleItems : [];
    const span = Math.max(1, mountedRowCount(boundary));
    const start = Math.min(boundary.sliceStart, Math.max(0, visibleLen - span));
    setRangeSlice(boundary, start, start + span, {items, rebind: true});
    (window as any).AetherPlugins?.range_patching?.updateEmptyState?.(
      rangeKey,
      visibleLen === 0,
      boundary,
    );
    boundary.onWindowChange?.(boundary);
    return -1;
  }
  if (boundary.windowSize !== undefined) {
    boundary.totalCount = visibleLen;
    templateEl.setAttribute(AE.ATTR_TOTAL, String(visibleLen));
    return Math.min(visibleLen, boundary.windowSize);
  }
  return visibleLen;
}

function expandRangeWindow(boundary: any): void {
  seedWindowAttrs(boundary);
  if (boundary.windowSize === undefined) return;
  growRangeWindow(boundary, Number.MAX_SAFE_INTEGER);
  boundary.windowSize = undefined;
  boundary.templateEl?.removeAttribute(AE.ATTR_WINDOW);
}

export function expandWindowsIfDisabled(): void {
  if (perfFlags().lazyScrollByDefault !== false) return;
  const rp = (window as any).AetherPlugins?.range_patching;
  const boundaries: any[] = rp?.allBoundaries?.() ?? [];
  for (const b of boundaries) expandRangeWindow(b);
}

export function ensureItemMounted(target: string, index?: number): boolean {
  const rp = (window as any).AetherPlugins?.range_patching;
  const boundaries: any[] = rp?.allBoundaries?.() ?? [];
  for (const b of boundaries) seedWindowAttrs(b);
  if (index !== undefined) {
    const stateKey = target.split(':')[0].replace(/^state\./, '');
    const matches = boundaries.filter(
      (b) => b.id === target || b.stateKey === stateKey,
    );
    let mounted = false;
    for (const b of matches) {
      if (b.sliceStart !== undefined) {
        b.ensureIndex?.(index);
        const s = b.sliceStart ?? 0;
        mounted = mounted || (index >= s && index < s + mountedRowCount(b));
        continue;
      }
      if (b.windowSize !== undefined && index >= b.windowSize) {
        growRangeWindow(b, index + 1 - b.windowSize + windowChunk());
      }
      mounted = mounted || mountedRowCount(b) > index;
    }
    return mounted;
  }
  if (document.getElementById(target)) return true;
  for (const b of boundaries) {
    while (
      b.windowSize !== undefined &&
      (b.totalCount ?? 0) > mountedRowCount(b) &&
      !document.getElementById(target)
    ) {
      if (growRangeWindow(b, windowChunk()) === 0) break;
    }
    if (document.getElementById(target)) return true;
  }
  return false;
}

function attachRangeWindowHelpers(): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.perfFlags = {
    lazyScrollByDefault: true,
    repeaterWindow: 48,
    repeaterGrowthSlice: 16,
    lazyScrollMinItems: 8,
    ...(win.Aether.perfFlags ?? {}),
  };
  win.Aether.ensureItemMounted = ensureItemMounted;
  win.AetherPlugins = win.AetherPlugins ?? {};
  const rp = (win.AetherPlugins.range_patching ??= {});
  rp.setRangeSlice = setRangeSlice;
  rp.growRangeWindow = growRangeWindow;
  rp.ensureItemMounted = ensureItemMounted;
  rp.mountedRowCount = mountedRowCount;
  rp.windowChunk = windowChunk;
  rp.expandWindowsIfDisabled = expandWindowsIfDisabled;
  rp.refreshRangeSlice = refreshRangeSlice;
  rp.prepareRangeUpdate = prepareRangeUpdate;
  for (const b of rp.allBoundaries?.() ?? []) {
    seedWindowAttrs(b);
  }
}

export function initVirtualList(_ctx?: any): void {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.bindVirtualScroll = bindVirtualScroll;
  attachRangeWindowHelpers();
  if (win.__ae_initializing) return;
  expandWindowsIfDisabled();
  bindWindowedRanges();
  if (typeof document !== 'undefined') {
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', () =>
        bindVirtualContainers(),
      );
    } else {
      bindVirtualContainers();
    }
  }
}

const virtualListPlugin = {
  name: 'virtual_list',
  init: initVirtualList,
  hydrate: () => {
    attachRangeWindowHelpers();
    expandWindowsIfDisabled();
    bindWindowedRanges();
    bindVirtualContainers();
  },
  bindVirtualScroll,
  bindVirtualContainers,
  /** The live binding of a virtualized container, if any. */
  virtualBindingFor: (el: HTMLElement) => virtualBindings.get(el),
  FenwickHeightIndex,
  FixedHeightIndex,
  bindWindowedRange,
  bindWindowedRanges,
  weightedPrefetchAheadFraction,
  setRangeSlice,
  growRangeWindow,
  ensureItemMounted,
  mountedRowCount,
  windowChunk,
  expandWindowsIfDisabled,
  refreshRangeSlice,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  attachRangeWindowHelpers();
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.virtual_list = virtualListPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('virtual_list', virtualListPlugin);
  }
}
