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

// `<ScrollView virtualized>` (Phase 3 of the web lazy scroll design): only
// the rows near the viewport are mounted, rows are recycled as the slice
// moves (range_patching.ts `setRangeSlice`), and the unmounted rows' extent
// goes on the first and last mounted rows' margins (virtual_list.ts).
//
// jsdom has no layout, so the bindings under test read a fake layout
// (`FakeLayout`): rows stacked from their sizes, gaps and the margins the
// binding sets, under a scroll offset that `scrollBy` moves.

import {FenwickHeightIndex, FixedHeightIndex} from '../../src/plugins/virtual_list';
import {bootGoldenPage, BootedPage, describeDom} from '../harness';

describe('FenwickHeightIndex', () => {
  const sizes = [80, 160, 240];
  const make = (n: number, gap = 8) => {
    const index = new FenwickHeightIndex(n, 100, gap);
    for (let i = 0; i < n; i++) index.setHeight(i, sizes[i % 3]);
    return index;
  };
  const naiveOffset = (i: number, gap = 8) => {
    let sum = 0;
    for (let j = 0; j < i; j++) sum += sizes[j % 3] + gap;
    return sum;
  };

  it('computes offsets and the total from heterogeneous sizes', () => {
    const index = make(1000);
    for (const i of [0, 1, 2, 3, 10, 499, 999, 1000]) {
      expect(index.offsetOf(i)).toBe(naiveOffset(i));
    }
    expect(index.totalHeight()).toBe(naiveOffset(1000) - 8);
  });

  it('finds the row at an offset', () => {
    const index = make(1000);
    expect(index.indexAtOffset(-50)).toBe(0);
    expect(index.indexAtOffset(0)).toBe(0);
    expect(index.indexAtOffset(87)).toBe(0); // row 0 and its gap
    expect(index.indexAtOffset(88)).toBe(1);
    for (const i of [5, 123, 777, 998]) {
      expect(index.indexAtOffset(index.offsetOf(i))).toBe(i);
      expect(index.indexAtOffset(index.offsetOf(i) + 1)).toBe(i);
      expect(index.indexAtOffset(index.offsetOf(i + 1) - 1)).toBe(i);
    }
    expect(index.indexAtOffset(1e9)).toBe(999);
  });

  it('updates a size in place and reports the change', () => {
    const index = make(100);
    expect(index.setHeight(10, 300)).toBe(300 - sizes[10 % 3]);
    expect(index.setHeight(10, 300)).toBe(0);
    expect(index.offsetOf(11) - index.offsetOf(10)).toBe(308);
    expect(index.offsetOf(50)).toBe(naiveOffset(50) + 300 - sizes[10 % 3]);
  });

  it('keeps measured sizes across a resize and seeds new rows', () => {
    const index = make(10);
    index.resize(20, index.meanMeasured(120));
    expect(index.count).toBe(20);
    expect(index.offsetOf(10)).toBe(naiveOffset(10));
    const mean = (80 * 4 + 160 * 3 + 240 * 3) / 10;
    expect(index.heightOf(15)).toBeCloseTo(mean, 6);
    index.resize(5, 0);
    expect(index.totalHeight()).toBe(naiveOffset(5) - 8);
  });
});

describe('FixedHeightIndex', () => {
  it('is plain arithmetic', () => {
    const index = new FixedHeightIndex(1000, 80, 0);
    expect(index.offsetOf(500)).toBe(40000);
    expect(index.totalHeight()).toBe(80000);
    expect(index.indexAtOffset(40079)).toBe(500);
    expect(index.indexAtOffset(1e9)).toBe(999);
    expect(index.setHeight()).toBe(0);
  });
});

const RANGE_ID = 'feed:list';
const VIEWPORT = 800;

function feedItems(n: number): Array<{id: number; title: string}> {
  return Array.from({length: n}, (_, i) => ({id: i, title: `Item ${i}`}));
}

/** Rows stacked from `sizeOf(index)`, the list's gap and the margins the
 * binding sets, scrolled by `scrollTop`. */
class FakeLayout {
  scrollTop = 0;
  constructor(
    readonly container: any,
    readonly sizeOf: (index: number) => number,
    readonly gapPx: number,
  ) {}

  rows(): any[] {
    return Array.from(this.container.children).filter((el: any) => el.tagName !== 'TEMPLATE');
  }

  static margin(row: any, prop: string): number {
    return parseFloat(row.style[prop]) || 0;
  }

  readonly metrics = {
    viewport: () => ({start: 0, size: VIEWPORT}),
    rowSpan: (row: any) => {
      let pos = -this.scrollTop;
      for (const r of this.rows()) {
        pos += FakeLayout.margin(r, 'marginBlockStart');
        const size = this.sizeOf(parseInt(r.getAttribute('ae-item'), 10));
        if (r === row) return {start: pos, size};
        pos += size + FakeLayout.margin(r, 'marginBlockEnd') + this.gapPx;
      }
      return {start: 0, size: 0};
    },
    gap: () => this.gapPx,
    baseMargins: () => [0, 0] as [number, number],
    scrollBy: (_c: unknown, _h: boolean, delta: number) => {
      this.scrollTop += delta;
    },
  };

  /** The full list's extent: every mounted row plus both edge margins. */
  extent(): number {
    const rows = this.rows();
    let sum = 0;
    rows.forEach((r, i) => {
      sum += this.sizeOf(parseInt(r.getAttribute('ae-item'), 10));
      sum += FakeLayout.margin(r, 'marginBlockStart') + FakeLayout.margin(r, 'marginBlockEnd');
      if (i > 0) sum += this.gapPx;
    });
    return sum;
  }
}

/** A recording ResizeObserver: specs report size changes by hand. */
class FakeResizeObserver {
  static instances: FakeResizeObserver[] = [];
  readonly targets = new Set<unknown>();
  constructor(readonly callback: (entries: unknown[]) => void) {
    FakeResizeObserver.instances.push(this);
  }
  observe(el: unknown): void {
    this.targets.add(el);
  }
  unobserve(el: unknown): void {
    this.targets.delete(el);
  }
  disconnect(): void {
    this.targets.clear();
  }
  resize(target: unknown, blockSize: number): void {
    this.callback([{target, borderBoxSize: [{blockSize, inlineSize: 0}]}]);
  }
}

interface VirtualPage extends BootedPage {
  container: any;
  layout: FakeLayout;
  binding: any;
  rowIndices(): number[];
  update(items: unknown[]): void;
  refresh(): void;
}

/** The SSR markup of `<ScrollView virtualized>` over a repeater: every row. */
function virtualListHtml(total: number, rowHeight: number, rendered = total): string {
  const rows = Array.from(
    {length: rendered},
    (_, i) => `<div class="row" ae-item="${i}"><span>Item ${i}</span></div>`,
  ).join('');
  const fixed = rowHeight > 0 ? ` ae-row-height="${rowHeight}" style="--ae-row-height: ${rowHeight}px"` : '';
  return (
    `<div id="vlist" class="ae-scroll ae-col" ae-virtual="true"${fixed}>` +
    `<template id="ae-tpl:${RANGE_ID}" ae-as="item"` +
    (rendered < total ? ` ae-total="${total}" ae-item-weight="3"` : '') +
    `><div class="row"><span>row</span></div></template>` +
    `<!--ae-r:${RANGE_ID}-->${rows}<!--/ae-r:${RANGE_ID}-->` +
    `</div>`
  );
}

function bootVirtualList(opts: {
  total: number;
  rowHeight?: number;
  sizeOf?: (i: number) => number;
  gap?: number;
  /** Rows the server rendered (its first slice); every row by default. */
  rendered?: number;
}): VirtualPage {
  FakeResizeObserver.instances = [];
  const rowHeight = opts.rowHeight ?? 0;
  const page = bootGoldenPage('blank/index', {
    beforeBoot(window: any) {
      window.ResizeObserver = FakeResizeObserver;
      const doc = window.document;
      const stateEl = doc.getElementById('__AE_STATE__');
      const state = JSON.parse(stateEl.textContent || '{}');
      state.feed = feedItems(opts.total);
      stateEl.textContent = JSON.stringify(state);
      doc.getElementById('ae-root').insertAdjacentHTML(
        'beforeend',
        virtualListHtml(opts.total, rowHeight, opts.rendered ?? opts.total),
      );
      const link = doc.createElement('link');
      link.setAttribute('rel', 'modulepreload');
      link.setAttribute('href', '/_aether/scripts/plugins/virtual_list.js');
      doc.head.appendChild(link);
    },
  });
  const vl = page.window.AetherPlugins.virtual_list;
  const rp = page.window.AetherPlugins.range_patching;
  const container = page.document.getElementById('vlist');
  // jsdom has no layout: replace the hydrate-time binding with one that
  // reads the fake layout.
  vl.virtualBindingFor(container)?.unbind();
  const layout = new FakeLayout(container, opts.sizeOf ?? (() => rowHeight), opts.gap ?? 0);
  const binding = vl.bindVirtualScroll({container, metrics: layout.metrics});
  return Object.assign(page, {
    container,
    layout,
    binding,
    rowIndices: () => layout.rows().map((r: any) => parseInt(r.getAttribute('ae-item'), 10)),
    update: (items: unknown[]) => rp.updateArrayRange('feed', items),
    refresh: () => binding.refresh(),
  });
}

function expectContiguous(indices: number[]): void {
  indices.forEach((v, i) => expect(v).toBe(indices[0] + i));
}

describeDom('virtualized scroll views', () => {
  let page: VirtualPage;
  afterEach(() => page?.close());

  it('binds on hydrate', () => {
    page = bootVirtualList({total: 50, rowHeight: 80});
    expect(page.errors).toEqual([]);
    expect(page.window.AetherPlugins.virtual_list.virtualBindingFor).toBeDefined();
  });

  it('mounts only the rows near the viewport of a 1,000-row fixed-height list', () => {
    page = bootVirtualList({total: 1000, rowHeight: 80});
    expect(page.errors).toEqual([]);
    const maxRows = Math.ceil((VIEWPORT * (0.5 + 1 + 1.0625)) / 80) + 2 * 2 + 2;
    for (const scrollTop of [0, 40000, 12345, 79200, 0]) {
      page.layout.scrollTop = scrollTop;
      page.refresh();
      const rows = page.rowIndices();
      expectContiguous(rows);
      expect(rows.length).toBeLessThanOrEqual(maxRows);
      // The viewport is covered.
      expect(rows[0] * 80).toBeLessThanOrEqual(scrollTop);
      expect((rows[rows.length - 1] + 1) * 80).toBeGreaterThanOrEqual(
        Math.min(80000, scrollTop + VIEWPORT),
      );
      // Margins stand in for exactly the unmounted rows.
      expect(page.layout.extent()).toBe(80000);
      const first = page.layout.rows()[0];
      expect(FakeLayout.margin(first, 'marginBlockStart')).toBe(rows[0] * 80);
    }
    // Only rows are in the list: no spacer, no hidden row.
    const kids = Array.from(page.container.children) as any[];
    expect(kids.every((k) => k.tagName === 'TEMPLATE' || k.classList.contains('row'))).toBe(true);
    expect(kids.some((k) => k.style.display === 'none')).toBe(false);
  });

  it('picks up from a server-rendered first slice', () => {
    page = bootVirtualList({total: 1000, rowHeight: 80, rendered: 48});
    expect(page.errors).toEqual([]);
    expect(page.binding.index().count).toBe(1000);
    expect(page.rowIndices()[0]).toBe(0);
    expect(page.layout.extent()).toBe(80000);
    page.layout.scrollTop = 60000;
    page.refresh();
    expect(page.rowIndices()).toContain(750);
    expect(page.layout.extent()).toBe(80000);
  });

  it('recycles row elements instead of creating new ones', () => {
    page = bootVirtualList({total: 1000, rowHeight: 80});
    // The mounted rows and the pool are every element the list will use.
    const boundary = page.Aether._rangeRegistry.get('feed')[0];
    const seen = new Set([...page.layout.rows(), ...(boundary.rowPool ?? [])]);
    expect(seen.size).toBeGreaterThan(page.layout.rows().length);
    for (const scrollTop of [800, 1600, 30000, 30400, 0]) {
      page.layout.scrollTop = scrollTop;
      page.refresh();
      for (const row of page.layout.rows()) expect(seen.has(row)).toBe(true);
    }
  });

  it('measures variable-height cards and keeps the viewport anchored', () => {
    const sizes = [80, 160, 240];
    const actual = (i: number) => sizes[i % 3];
    let sizeOf = actual;
    page = bootVirtualList({total: 300, sizeOf: (i) => sizeOf(i), gap: 8});
    expect(page.errors).toEqual([]);
    const index = page.binding.index();
    // Every server-rendered card was measured at bind.
    let total = 0;
    for (let i = 0; i < 300; i++) total += actual(i) + 8;
    expect(index.totalHeight()).toBe(total - 8);

    page.layout.scrollTop = index.offsetOf(150);
    page.refresh();
    const rows = page.rowIndices();
    expectContiguous(rows);
    expect(rows[0]).toBeLessThan(150);
    expect(rows[rows.length - 1]).toBeGreaterThan(150);
    expect(page.layout.extent()).toBe(total - 8);
    // Row 150 sits at the top of the viewport.
    const row150 = page.layout.rows()[150 - rows[0]];
    expect(page.layout.metrics.rowSpan(row150).start).toBe(0);

    // A mounted card above the viewport grows (an image loaded): the
    // viewport does not move.
    const ro = FakeResizeObserver.instances[FakeResizeObserver.instances.length - 1];
    const above = page.layout.rows()[0];
    const aboveIndex = parseInt(above.getAttribute('ae-item'), 10);
    expect(aboveIndex).toBeLessThan(150);
    const grown = actual(aboveIndex) + 50;
    sizeOf = (i) => (i === aboveIndex ? grown : actual(i));
    ro.resize(above, grown);
    expect(page.layout.metrics.rowSpan(row150).start).toBe(0);

    // Cards above the slice changed while unmounted; scrolling up mounts
    // them and the first visible card holds still.
    const changed = rows[0] - 2;
    sizeOf = (i) => (i === aboveIndex ? grown : i === changed ? actual(i) + 100 : actual(i));
    page.layout.scrollTop -= 800;
    const anchor = page.layout.rows().find(
      (r: any) => {
        const span = page.layout.metrics.rowSpan(r);
        return span.start + span.size > 0;
      },
    );
    const before = page.layout.metrics.rowSpan(anchor).start;
    page.refresh();
    expect(page.rowIndices()[0]).toBeLessThanOrEqual(changed);
    expect(page.layout.metrics.rowSpan(anchor).start).toBe(before);
  });

  it('follows appends, edits and narrowing of the list', () => {
    page = bootVirtualList({total: 1000, rowHeight: 80});
    page.layout.scrollTop = 40000;
    page.refresh();
    const mounted = page.rowIndices();

    page.update(feedItems(1020));
    expect(page.rowIndices()).toEqual(mounted);
    expect(page.layout.extent()).toBe(1020 * 80);

    const edited = feedItems(1020);
    edited[mounted[3]] = {id: mounted[3], title: 'Edited'};
    const row = page.layout.rows()[3];
    page.update(edited);
    // Edited in place.
    expect(page.layout.rows()[3]).toBe(row);

    // The browser clamps the scroll offset to the shorter list.
    page.layout.scrollTop = 0;
    page.update(feedItems(10));
    expect(page.rowIndices()).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(page.layout.extent()).toBe(800);

    page.update(feedItems(1000));
    page.layout.scrollTop = 0;
    page.refresh();
    expect(page.rowIndices()[0]).toBe(0);
    expect(page.layout.extent()).toBe(80000);

    page.update([]);
    expect(page.rowIndices()).toEqual([]);
    page.update(feedItems(5));
    expect(page.rowIndices()).toEqual([0, 1, 2, 3, 4]);
  });

  it('mounts and scrolls to a row on demand', () => {
    page = bootVirtualList({total: 1000, rowHeight: 80});
    expect(page.Aether.ensureItemMounted(RANGE_ID, 900)).toBe(true);
    expect(page.rowIndices()).toContain(900);
    expect(page.layout.scrollTop).toBe(900 * 80);
    expect(page.layout.extent()).toBe(80000);
  });

  it('restores the rows it touched when unbound', () => {
    page = bootVirtualList({total: 100, rowHeight: 80});
    page.layout.scrollTop = 4000;
    page.refresh();
    page.binding.unbind();
    for (const r of page.layout.rows()) {
      expect(FakeLayout.margin(r, 'marginBlockStart')).toBe(0);
      expect(FakeLayout.margin(r, 'marginBlockEnd')).toBe(0);
    }
    expect(page.container.style.overflowAnchor || '').toBe('');
  });
});
