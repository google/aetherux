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

// Scroll-linked state (STATE_SEMANTICS.md §13): `scrollLink` replays
// `core/src/scroll_primitives.rs::SCROLL_LINK_VECTORS`, `logicalScrollPosition`
// replays `SCROLL_LINK_RTL_VECTORS`, and an RTL horizontal scroll view writes
// its logical offset.

import {AE} from '../../src/constants';
import {
  initScrollViews,
  logicalScrollPosition,
  scrollLink,
} from '../../src/scroll_views';
import {describeDom} from '../harness';

// [offset, viewport, content, expected offset, expected progress]
const SCROLL_LINK_VECTORS: Array<[number, number, number, number, number]> = [
  [0, 600, 1800, 0, 0],
  [300, 600, 1800, 300, 0.25],
  [1200, 600, 1800, 1200, 1],
  [-40, 600, 1800, 0, 0],
  [1260, 600, 1800, 1200, 1],
  [12, 600, 400, 0, 0],
  [123.456, 600, 1600, 123.5, 0.1235],
  [1, 100, 103, 1, 0.3333],
];

describe('scroll-linked state (SCROLL_LINK_VECTORS)', () => {
  for (const [off, vp, content, wantOff, wantP] of SCROLL_LINK_VECTORS) {
    it(`offset ${off} of ${content - vp}`, () => {
      expect(scrollLink(off, vp, content)).toEqual([wantOff, wantP]);
    });
  }

  it('treats a non-finite offset as 0', () => {
    expect(scrollLink(NaN, 100, 300)).toEqual([0, 0]);
  });
});

// [position, viewport, content, origin, expected offset, expected progress]
const SCROLL_LINK_RTL_VECTORS: Array<
  [number, number, number, number, number, number]
> = [
  [0, 300, 1000, 0, 0, 0],
  [350, 300, 1000, 0, 350, 0.5],
  [700, 300, 1000, 0, 700, 1],
  [-40, 300, 1000, 0, 0, 0],
  [760, 300, 1000, 0, 700, 1],
  [0, 300, 1000, 1, 0, 0],
  [-350, 300, 1000, 1, 350, 0.5],
  [-700, 300, 1000, 1, 700, 1],
  [25, 300, 1000, 1, 0, 0],
  [-780, 300, 1000, 1, 700, 1],
  [700, 300, 1000, 2, 0, 0],
  [350, 300, 1000, 2, 350, 0.5],
  [175, 300, 1000, 2, 525, 0.75],
  [0, 300, 1000, 2, 700, 1],
  [740, 300, 1000, 2, 0, 0],
  [-30, 300, 1000, 2, 700, 1],
  [0, 300, 200, 2, 0, 0],
  [-10, 300, 200, 1, 0, 0],
];

describe('scroll-linked state in RTL (SCROLL_LINK_RTL_VECTORS)', () => {
  for (const [pos, vp, content, origin, wantOff, wantP] of SCROLL_LINK_RTL_VECTORS) {
    it(`position ${pos} with origin ${origin}`, () => {
      const logical = logicalScrollPosition(pos, vp, content, true, origin);
      // `+ 0` folds -0 into 0.
      const [o, p] = scrollLink(logical, vp, content);
      expect([o + 0, p + 0]).toEqual([wantOff, wantP]);
      expect(logicalScrollPosition(pos, vp, content, false, origin)).toBe(pos);
    });
  }
});

describeDom('scroll-linked state of an RTL horizontal scroll view', () => {
  const GLOBALS = ['window', 'document', 'getComputedStyle', 'requestAnimationFrame'];
  let saved: Record<string, unknown>;
  let dom: {window: Window & Record<string, unknown>};

  async function settle(): Promise<void> {
    for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
  }

  beforeEach(() => {
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const {JSDOM} = require('jsdom');
    dom = new JSDOM('<!DOCTYPE html><html><body></body></html>');
    const g = globalThis as unknown as Record<string, unknown>;
    saved = {};
    for (const k of GLOBALS) saved[k] = g[k];
    g['window'] = dom.window;
    g['document'] = dom.window.document;
    g['getComputedStyle'] = dom.window.getComputedStyle.bind(dom.window);
    g['requestAnimationFrame'] = (cb: () => void) => setTimeout(cb, 0);
    (dom.window as Record<string, unknown>)['Aether'] = {state: {}};
  });

  afterEach(() => {
    const g = globalThis as unknown as Record<string, unknown>;
    for (const k of GLOBALS) g[k] = saved[k];
    (dom.window as unknown as {close(): void}).close();
  });

  it('writes the logical offset from scrollLeft, clamped at both ends', async () => {
    const doc = dom.window.document;
    const host = doc.createElement('div');
    host.setAttribute('dir', 'rtl');
    const el = doc.createElement('div');
    el.className = AE.CLASS_ROW;
    el.style.direction = 'rtl';
    el.setAttribute(AE.ATTR_SCROLL_OFFSET_KEY, 'x');
    el.setAttribute(AE.ATTR_SCROLL_PROGRESS_KEY, 'p');
    let left = 0;
    Object.defineProperty(el, 'clientWidth', {value: 300});
    Object.defineProperty(el, 'scrollWidth', {value: 1000});
    Object.defineProperty(el, 'scrollLeft', {
      get: () => left,
      set: (v: number) => {
        left = v;
      },
    });
    host.appendChild(el);
    doc.body.appendChild(host);
    initScrollViews(host, () => {});
    const state = (dom.window as unknown as {Aether: {state: Record<string, number>}})
      .Aether.state;
    const Ev = (dom.window as unknown as {Event: typeof Event}).Event;
    const scrollTo = async (v: number) => {
      left = v;
      el.dispatchEvent(new Ev('scroll'));
      await settle();
    };
    await settle();
    expect([state['x'], state['p']]).toEqual([0, 0]);
    // Toward the logical end (leftwards), `scrollLeft` goes negative.
    await scrollTo(-350);
    expect([state['x'], state['p']]).toEqual([350, 0.5]);
    await scrollTo(-780);
    expect([state['x'], state['p']]).toEqual([700, 1]);
    // An overscroll past the leading edge reports 0.
    await scrollTo(25);
    expect([state['x'] + 0, state['p'] + 0]).toEqual([0, 0]);
    // Settle now, so no fallback timer outlives the test's globals.
    el.dispatchEvent(new Ev('scrollend'));
  });
});
