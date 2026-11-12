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

// Windowed repeaters (lazy scrolling on the web, Phase 2 of the web lazy
// scroll design): a spliced repeater of a lazy ScrollView is server-rendered
// with only its first `ae-window` rows, and the runtime mounts the rest as the
// user scrolls (virtual_list.ts) while state updates never mount rows past the
// window (range_patching.ts).
//
// The DOM tier boots the `blank/index` golden with a windowed list appended to
// its root -- the markup the SSR emits for a windowed repeater -- and the
// `virtual_list` chunk preloaded. jsdom has no IntersectionObserver, so a
// recording fake stands in and the specs fire its entries by hand.

import {weightedPrefetchAheadFraction} from '../../src/plugins/virtual_list';
import {BootedPage, bootGoldenPage, describeDom} from '../harness';

describe('weightedPrefetchAheadFraction', () => {
  it('prefetches one viewport for light rows and 1.5 for heavy rows', () => {
    expect(weightedPrefetchAheadFraction(1)).toBe(1.0);
    expect(weightedPrefetchAheadFraction(8)).toBe(1.0);
    expect(weightedPrefetchAheadFraction(24)).toBeCloseTo(1.25, 6);
    expect(weightedPrefetchAheadFraction(40)).toBe(1.5);
    expect(weightedPrefetchAheadFraction(400)).toBe(1.5);
  });
});

const RANGE_ID = 'feed:list';
const TOTAL = 100;
const WINDOW = 48;

function feedItems(n: number, from = 0): Array<{id: number; title: string}> {
  return Array.from({length: n}, (_, i) => ({
    id: from + i,
    title: `Item ${from + i}`,
  }));
}

/** A recording IntersectionObserver: specs fire `intersect()` by hand. */
class FakeIntersectionObserver {
  static instances: FakeIntersectionObserver[] = [];
  readonly targets = new Set<unknown>();
  constructor(
    readonly callback: (entries: unknown[]) => void,
    readonly options: {root?: unknown; rootMargin?: string} = {},
  ) {
    FakeIntersectionObserver.instances.push(this);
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
  takeRecords(): unknown[] {
    return [];
  }
  /** Reports every observed row as within the prefetch distance. */
  intersect(): void {
    const entries = Array.from(this.targets).map((target) => ({
      target,
      isIntersecting: true,
    }));
    if (entries.length) this.callback(entries);
  }
}

/** Idle callbacks the runtime queued, run by hand with `idle()`. */
let idleQueue: Array<
  (deadline: {didTimeout: boolean; timeRemaining(): number}) => void
> = [];

/** Runs the queued idle callbacks once, each with `remainingMs` of idle time
 * (0: one slice per callback). */
function idle(remainingMs = 0): void {
  const queued = idleQueue;
  idleQueue = [];
  for (const cb of queued)
    cb({didTimeout: false, timeRemaining: () => remainingMs});
}

interface BootOptions {
  perfFlags?: Record<string, unknown>;
  /** Leave `requestIdleCallback` undefined, as in Safari. */
  noIdleCallback?: boolean;
  /** Custom SSR HTML to mount instead of `windowedListHtml`. */
  customHtml?: string;
}

interface WindowedPage extends BootedPage {
  rows(): number;
  boundary(): any;
  template(): any;
  observer(): FakeIntersectionObserver;
  update(items: unknown[]): void;
}

/** The SSR markup of a windowed repeater inside a vertical scroll view. */
function windowedListHtml(total: number, window: number): string {
  const rows = Array.from(
    {length: Math.min(total, window)},
    (_, i) => `<div class="row" ae-item="${i}"><span>Item ${i}</span></div>`,
  ).join('');
  return (
    `<div id="feed_scroll" class="ae-scroll ae-col">` +
    `<template id="ae-tpl:${RANGE_ID}" ae-as="item" ae-window="${window}" ` +
    `ae-total="${total}" ae-item-weight="3"><div class="row"><span>row</span></div></template>` +
    `<!--ae-r:${RANGE_ID}-->${rows}<!--/ae-r:${RANGE_ID}-->` +
    `</div>`
  );
}

function bootWindowedList(opts: BootOptions = {}): WindowedPage {
  const {perfFlags} = opts;
  FakeIntersectionObserver.instances = [];
  idleQueue = [];
  const page = bootGoldenPage('blank/index', {
    beforeBoot(window: any) {
      window.IntersectionObserver = FakeIntersectionObserver;
      if (opts.noIdleCallback) {
        delete window.requestIdleCallback;
      } else {
        window.requestIdleCallback = (cb: (typeof idleQueue)[number]) => {
          idleQueue.push(cb);
          return idleQueue.length;
        };
      }
      if (perfFlags) window.Aether = {perfFlags};
      const doc = window.document;
      const stateEl = doc.getElementById('__AE_STATE__');
      const state = JSON.parse(stateEl.textContent || '{}');
      state.feed = feedItems(TOTAL);
      stateEl.textContent = JSON.stringify(state);
      doc
        .getElementById('ae-root')
        .insertAdjacentHTML(
          'beforeend',
          opts.customHtml ?? windowedListHtml(TOTAL, WINDOW),
        );
      const link = doc.createElement('link');
      link.setAttribute('rel', 'modulepreload');
      link.setAttribute('href', '/_aether/scripts/plugins/virtual_list.js');
      doc.head.appendChild(link);
    },
  });
  const rp = () => page.window.AetherPlugins.range_patching;
  const boundary = () => page.Aether._rangeRegistry.get('feed')[0];
  return Object.assign(page, {
    rows: () => rp().mountedRowCount(boundary()),
    boundary,
    template: () => page.document.getElementById(`ae-tpl:${RANGE_ID}`),
    observer: () => {
      const all = FakeIntersectionObserver.instances;
      return all[all.length - 1];
    },
    update: (items: unknown[]) => rp().updateArrayRange('feed', items),
  });
}

describeDom('windowed repeater ranges', () => {
  let page: WindowedPage;
  afterEach(() => page?.close());

  it('mounts the server window and records the total', () => {
    page = bootWindowedList();
    expect(page.errors).toEqual([]);
    expect(page.rows()).toBe(WINDOW);
    expect(page.boundary().windowSize).toBe(WINDOW);
    expect(page.boundary().totalCount).toBe(TOTAL);
    expect(page.boundary().itemWeight).toBe(3);
  });

  it('grows by a chunk each time the tail nears the viewport, up to the list', () => {
    page = bootWindowedList();
    expect(FakeIntersectionObserver.instances.length).toBe(1);
    const io = page.observer();
    // Light rows (3 nodes) prefetch one viewport ahead.
    expect(io.options.rootMargin).toBe('0px 0px 100% 0px');
    expect(io.targets.size).toBe(2);

    // The first slice (16 rows) mounts right away, the rest in idle time.
    io.intersect();
    expect(page.rows()).toBe(64);
    idle();
    expect(page.rows()).toBe(80);
    idle();
    expect(page.rows()).toBe(96);
    expect(page.template().getAttribute('ae-window')).toBe('96');
    idle();
    expect(page.rows()).toBe(96);

    // An idle period with time to spare mounts several slices at once.
    io.intersect();
    idle(50);
    expect(page.rows()).toBe(TOTAL);
    expect(idleQueue.length).toBe(0);
    // The whole list is mounted: nothing left to observe.
    expect(io.targets.size).toBe(0);
    // Rows were mounted inside the markers, with no spacer or sentinel.
    const container = page.document.getElementById('feed_scroll');
    expect(container.querySelectorAll('.row[ae-item]').length).toBe(TOTAL);
    expect(container.children.length).toBe(TOTAL + 1); // + the <template>
  });

  it('mounts the whole chunk at once when the slice covers it', () => {
    page = bootWindowedList({perfFlags: {repeaterGrowthSlice: 48}});
    page.observer().intersect();
    expect(page.rows()).toBe(96);
    expect(idleQueue.length).toBe(0);
  });

  it('falls back to a timeout without requestIdleCallback', async () => {
    page = bootWindowedList({noIdleCallback: true});
    page.observer().intersect();
    expect(page.rows()).toBe(64);
    await new Promise((resolve) => page.window.setTimeout(resolve, 20));
    expect(page.rows()).toBe(96);
  });

  it('stops growing once the list is replaced', () => {
    page = bootWindowedList();
    page.observer().intersect();
    expect(page.rows()).toBe(64);
    // Shrinking the list below the window leaves nothing to grow into.
    page.update(feedItems(10));
    idle(50);
    expect(page.rows()).toBe(10);
  });

  it('mounts nothing and skips rebinding mounted rows for items appended past the window', () => {
    page = bootWindowedList();
    expect(page.Aether.state).toBe(page.Aether.state);
    const before = page.document.getElementsByTagName('*').length;
    const evalSpy = spyOn(page.Aether, 'evalExpr').and.callThrough();
    page.Aether.applyStateDelta({
      operations: [{op: 'add', path: 'feed', value: feedItems(20)}],
    });
    expect(evalSpy).not.toHaveBeenCalled();
    expect(page.rows()).toBe(WINDOW);
    expect(page.document.getElementsByTagName('*').length).toBe(before);
    expect(page.template().getAttribute('ae-total')).toBe(String(TOTAL + 20));
    expect(page.boundary().totalCount).toBe(TOTAL + 20);
  });

  it('updates a mounted row in place', () => {
    page = bootWindowedList();
    const container = page.document.getElementById('feed_scroll');
    const first = container.querySelector('[ae-item="0"]');
    const items = feedItems(TOTAL);
    items[0] = {id: 0, title: 'Edited'};
    page.update(items);
    expect(container.querySelector('[ae-item="0"]')).toBe(first);
    expect(page.rows()).toBe(WINDOW);
  });

  it('narrows below the window and widens back only to the window', () => {
    page = bootWindowedList();
    page.update(feedItems(3));
    expect(page.rows()).toBe(3);
    expect(page.boundary().totalCount).toBe(3);
    page.update(feedItems(TOTAL));
    expect(page.rows()).toBe(WINDOW);
    expect(page.boundary().totalCount).toBe(TOTAL);
  });

  it('mounts a row on demand for anchors and scrollIntoView', () => {
    page = bootWindowedList();
    expect(page.Aether.ensureItemMounted(RANGE_ID, 85)).toBe(true);
    expect(page.rows()).toBeGreaterThan(85);
    expect(page.Aether.ensureItemMounted(RANGE_ID, 500)).toBe(false);
    expect(page.rows()).toBe(TOTAL);
  });

  it('mounts every row when lazy scrolling is off (kill switch)', () => {
    page = bootWindowedList({perfFlags: {lazyScrollByDefault: false}});
    expect(page.errors).toEqual([]);
    expect(page.rows()).toBe(TOTAL);
    expect(page.boundary().windowSize).toBeUndefined();
    expect(page.template().hasAttribute('ae-window')).toBe(false);
    // An append now mounts like an unwindowed list.
    page.update(feedItems(TOTAL + 5));
    expect(page.rows()).toBe(TOTAL + 5);
  });

  it('grows and reconciles a document-scrolled table tbody without a ScrollView wrapper', () => {
    const trRows = Array.from(
      {length: WINDOW},
      (_, i) => `<tr ae-item="${i}"><td>${i}</td><td>Item ${i}</td></tr>`,
    ).join('');
    const tableHtml =
      `<table id="test_table"><tbody id="tbody">` +
      `<template id="ae-tpl:${RANGE_ID}" ae-as="item" ae-window="${WINDOW}" ` +
      `ae-total="${TOTAL}" ae-item-weight="8"><tr><td>0</td><td>row</td></tr></template>` +
      `<!--ae-r:${RANGE_ID}-->${trRows}<!--/ae-r:${RANGE_ID}-->` +
      `</tbody></table>`;

    page = bootWindowedList({customHtml: tableHtml});
    expect(page.errors).toEqual([]);
    expect(page.rows()).toBe(WINDOW);
    const io = page.observer();
    expect(io.options.root).toBeNull();

    // Keyed swap between mounted row 1 and unmounted row 98 keeps the window at 48 rows.
    const swapped = feedItems(TOTAL);
    const tmp = swapped[1];
    swapped[1] = swapped[98];
    swapped[98] = tmp;
    page.update(swapped);
    expect(page.rows()).toBe(WINDOW);

    // Scrolling the document viewport grows the table window to the full 100 rows.
    io.intersect();
    expect(page.rows()).toBe(64);
    idle();
    expect(page.rows()).toBe(80);
    idle();
    expect(page.rows()).toBe(96);
    io.intersect();
    idle(50);
    expect(page.rows()).toBe(TOTAL);
    const tbody = page.document.getElementById('tbody');
    expect(tbody.querySelectorAll('tr[ae-item]').length).toBe(TOTAL);
  });

  it('moves DOM nodes for matching keys and recycles evicted DOM nodes in place for disjoint keys', () => {
    page = bootWindowedList();
    const container = page.document.getElementById('feed_scroll');
    const getRows = () =>
      Array.from(container.querySelectorAll('.row[ae-item]')) as HTMLElement[];

    const initialRows = getRows();
    const row1 = initialRows[1];
    const row2 = initialRows[2];

    // Swap keys 1 and 2: DOM nodes must move with their keys.
    const swapped = feedItems(TOTAL);
    const tmp = swapped[1];
    swapped[1] = swapped[2];
    swapped[2] = tmp;
    page.update(swapped);

    const afterSwapRows = getRows();
    expect(afterSwapRows[1]).toBe(row2);
    expect(afterSwapRows[2]).toBe(row1);
    expect((afterSwapRows[1] as any).__aeItemKey).toBe(2);
    expect((afterSwapRows[2] as any).__aeItemKey).toBe(1);

    // Replace all items with disjoint keys (1000..1099): DOM nodes are recycled in place.
    const row0BeforeReplace = afterSwapRows[0];
    const row1BeforeReplace = afterSwapRows[1];
    page.update(feedItems(TOTAL, 1000));

    const afterReplaceRows = getRows();
    expect(afterReplaceRows.length).toBe(WINDOW);
    expect(afterReplaceRows[0]).toBe(row0BeforeReplace);
    expect(afterReplaceRows[1]).toBe(row1BeforeReplace);
    expect((afterReplaceRows[0] as any).__aeItemKey).toBe(1000);
    expect((afterReplaceRows[1] as any).__aeItemKey).toBe(1001);
    expect((afterReplaceRows[0] as any).__ae_item_data.title).toBe('Item 1000');
    expect((afterReplaceRows[1] as any).__ae_item_data.title).toBe('Item 1001');
  });
});
