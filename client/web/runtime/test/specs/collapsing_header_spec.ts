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

// The collapsing header (STATE_SEMANTICS.md §13) against
// conformance/testdata/collapsing_header_vectors.json, and the runtime's
// header tracker: the collapsed fraction written once per frame, the
// enter-always offset, and the snap when scrolling settles.

import {AE} from '../../src/constants';
import {
  collapsedFraction,
  fractionRequest,
  headerHeight,
  headerMetrics,
  initScrollViews,
  snapHeight,
  snapOffset,
} from '../../src/scroll_views';
import {readConformanceJson} from '../harness';

interface Step {
  offset: number | string;
  height: number;
  fraction: number;
  snap_height?: number;
  snap_offset?: number;
}

interface Vectors {
  tolerance: number;
  metrics: Array<{variant: number; family: string; expanded: number; collapsed: number}>;
  sequences: Array<{
    behavior: number;
    expanded: number;
    collapsed: number;
    steps: Step[];
  }>;
  requests: Array<{
    behavior: number;
    variant: number;
    family: string;
    offset: number | string;
    extent: number | string;
    height: number | string;
    requested: number | string;
    result: {scroll_to?: number; height?: number} | null;
  }>;
}

describe('collapsing header vectors (conformance/testdata/collapsing_header_vectors.json)', () => {
  const v = readConformanceJson('collapsing_header_vectors.json') as Vectors;

  it('metrics', () => {
    for (const c of v.metrics) {
      expect(headerMetrics(c.variant, c.family === 'apple')).toEqual([c.expanded, c.collapsed]);
    }
  });

  it('height, fraction and snap sequences', () => {
    for (const c of v.sequences) {
      let height = c.expanded;
      let offset = 0;
      for (const s of c.steps) {
        const next = typeof s.offset === 'number' ? s.offset : NaN;
        const delta = Number.isFinite(next) ? next - offset : 0;
        height = headerHeight(c.behavior, c.expanded, c.collapsed, next, height, delta);
        offset = Number.isFinite(next) ? Math.max(next, 0) : 0;
        expect(Math.abs(height - s.height)).toBeLessThanOrEqual(v.tolerance);
        const f = collapsedFraction(c.behavior, c.expanded, c.collapsed, height);
        expect(Math.abs(f - s.fraction)).toBeLessThanOrEqual(1e-4);
        expect(snapHeight(c.behavior, c.expanded, c.collapsed, height)).toEqual(
          s.snap_height ?? null,
        );
        if (c.behavior !== 2) {
          expect(snapOffset(c.behavior, c.expanded, c.collapsed, offset)).toEqual(
            s.snap_offset ?? null,
          );
        }
      }
    }
  });

  it('two-way fraction requests', () => {
    const num = (x: number | string) => (typeof x === 'number' ? x : NaN);
    for (const c of v.requests) {
      const [e, col] = headerMetrics(c.variant, c.family === 'apple');
      const got = fractionRequest(
        c.behavior,
        e,
        col,
        num(c.offset),
        num(c.extent),
        num(c.height),
        num(c.requested),
      );
      const expected = c.result
        ? c.result.scroll_to !== undefined
          ? {scrollTo: c.result.scroll_to}
          : {height: c.result.height!}
        : null;
      expect(got).toEqual(expected);
    }
  });
});

describe('collapsing header tracker', () => {
  const GLOBALS = [
    'window',
    'document',
    'requestAnimationFrame',
    'cancelAnimationFrame',
    'MutationObserver',
  ];
  let dom: any;
  let saved: Record<string, unknown>;
  let frames: Array<(t: number) => void>;
  let scroller: HTMLElement;
  let header: HTMLElement;
  let scrolledTo: Array<{top: number; behavior: string}>;

  const flush = () => {
    const run = frames;
    frames = [];
    for (const f of run) f(0);
  };

  const mount = (cfg: object, headerHeightPx: number, barHeightPx: number) => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!DOCTYPE html><html><body><div class="ae-scroll ae-col" ${AE.ATTR_COLLAPSING_HEADER}='${JSON.stringify(cfg)}'>` +
        '<header class="ae-ch"><div class="ae-ch-bar"><span class="ae-ch-inline" aria-hidden="true"></span>' +
        '<div class="ae-ch-actions"></div></div><div class="ae-ch-title" role="heading"><span id="t">Inbox</span></div>' +
        '</header><div>row</div></div></body></html>',
    );
    const g = globalThis as any;
    saved = {};
    for (const k of GLOBALS) saved[k] = g[k];
    frames = [];
    g.window = dom.window;
    g.document = dom.window.document;
    g.MutationObserver = dom.window.MutationObserver;
    g.requestAnimationFrame = (cb: (t: number) => void) => {
      frames.push(cb);
      return frames.length;
    };
    g.cancelAnimationFrame = () => {};
    dom.window.Aether = {state: {}};
    scroller = dom.window.document.querySelector('.ae-scroll');
    header = dom.window.document.querySelector('.ae-ch');
    const bar = dom.window.document.querySelector('.ae-ch-bar');
    Object.defineProperty(header, 'offsetHeight', {get: () => headerHeightPx});
    Object.defineProperty(bar, 'offsetHeight', {get: () => barHeightPx});
    scrolledTo = [];
    (scroller as any).scrollTo = (o: {top: number; behavior: string}) => scrolledTo.push(o);
    initScrollViews(dom.window.document, () => {});
    flush();
  };

  const scrollTo = (top: number) => {
    scroller.scrollTop = top;
    scroller.dispatchEvent(new dom.window.Event('scroll'));
    flush();
  };

  afterEach(() => {
    // Settles any scroll, which clears the tracker's fallback settle timer.
    scroller.dispatchEvent(new dom.window.Event('scrollend'));
    const g = globalThis as any;
    for (const k of GLOBALS) g[k] = saved[k];
    dom.window.close();
  });

  it('writes the collapsed fraction on mount and per frame, then snaps on scroll end', () => {
    mount({b: 1, k: 'collapsed', s: true}, 152, 64);
    const state = dom.window.Aether.state;
    expect(state.collapsed).toBe(0);
    expect(header.style.getPropertyValue('--ae-ch-f')).toBe('0');
    expect(dom.window.document.querySelector('.ae-ch-inline').textContent).toBe('Inbox');
    scrollTo(44);
    expect(state.collapsed).toBe(0.5);
    scrollTo(88);
    expect(state.collapsed).toBe(1);
    scrollTo(30);
    expect(state.collapsed).toBe(0.3409);
    scroller.dispatchEvent(new dom.window.Event('scrollend'));
    expect(scrolledTo).toEqual([{top: 0, behavior: 'smooth'}]);
  });

  it('does not snap when snap is off, and keeps the copy current', async () => {
    mount({b: 1, s: false}, 152, 64);
    scrollTo(30);
    scroller.dispatchEvent(new dom.window.Event('scrollend'));
    expect(scrolledTo).toEqual([]);
    dom.window.document.getElementById('t').textContent = 'Inbox (3)';
    for (let i = 0; i < 3; i++) await new Promise((r) => setTimeout(r, 0));
    expect(dom.window.document.querySelector('.ae-ch-inline').textContent).toBe('Inbox (3)');
  });

  it('moves an enter-always header with the scroll delta', () => {
    mount({b: 2, k: 'hidden'}, 64, 64);
    const state = dom.window.Aether.state;
    scrollTo(400);
    expect(header.style.getPropertyValue('--ae-ch-top')).toBe('-64px');
    expect(state.hidden).toBe(1);
    scrollTo(380);
    expect(header.style.getPropertyValue('--ae-ch-top')).toBe('-44px');
    expect(state.hidden).toBe(0.6875);
  });
});
