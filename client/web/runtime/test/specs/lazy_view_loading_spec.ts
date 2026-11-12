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

// DOM tier: when a lazy view loads (STATE_SEMANTICS.md "Lazy view loading").
// Lazy (the default) waits until the view comes within one viewport of the
// screen; `loading="eager"` loads at once.

import {AE} from '../../src/constants';
import {LAZY_LOAD_VIEWPORT_MARGIN} from '../../src/plugins/common';
import {initLazyViews} from '../../src/plugins/lazy_views';
import {describeDom} from '../harness';

describeDom('lazy view loading strategy', () => {
  const GLOBALS = [
    'window',
    'document',
    'DOMParser',
    'MutationObserver',
    'requestAnimationFrame',
    'fetch',
    'IntersectionObserver',
  ];
  let saved: Record<string, unknown>;
  let dom: {window: Window & Record<string, unknown>};
  let fetched: string[];
  let observers: Array<{
    margin: string;
    scrollMargin?: string;
    targets: Element[];
    fire: (target: Element) => void;
  }>;

  async function settle(): Promise<void> {
    for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0));
  }

  beforeEach(() => {
    // The runner provides jsdom as a CommonJS module, as for the other specs.
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!DOCTYPE html><html><body><div id="${AE.ID_ROOT}" ${AE.ATTR_ROUTE}="/feed/index"></div></body></html>`,
      {url: 'https://aether.example/feed/index'},
    );
    const g = globalThis as unknown as Record<string, unknown>;
    saved = {};
    for (const k of GLOBALS) saved[k] = g[k];
    fetched = [];
    observers = [];
    g['window'] = dom.window;
    g['document'] = dom.window.document;
    g['DOMParser'] = dom.window['DOMParser'];
    g['MutationObserver'] = dom.window['MutationObserver'];
    g['requestAnimationFrame'] = (cb: () => void) => setTimeout(cb, 0);
    g['fetch'] = (url: string) => {
      fetched.push(url);
      return new Promise(() => {});
    };
    g['IntersectionObserver'] = class {
      private readonly targets: Element[] = [];
      constructor(
        cb: (
          entries: Array<{target: Element; isIntersecting: boolean}>,
        ) => void,
        opts: {rootMargin: string; scrollMargin?: string},
      ) {
        observers.push({
          margin: opts.rootMargin,
          scrollMargin: opts.scrollMargin,
          targets: this.targets,
          fire: (target) => cb([{target, isIntersecting: true}]),
        });
      }
      observe(el: Element): void {
        this.targets.push(el);
      }
      unobserve(el: Element): void {
        const i = this.targets.indexOf(el);
        if (i >= 0) this.targets.splice(i, 1);
      }
    };
    (dom.window as Record<string, unknown>)['Aether'] = {init: () => {}};
  });

  afterEach(() => {
    const g = globalThis as unknown as Record<string, unknown>;
    for (const k of GLOBALS) g[k] = saved[k];
    (dom.window as unknown as {close(): void}).close();
  });

  it('waits for a lazy view to come within a viewport, and loads an eager one at once', async () => {
    const doc = dom.window.document;
    doc.getElementById(AE.ID_ROOT)!.innerHTML =
      `<div id="lazy" ${AE.ATTR_LAZY}="/feed/a"></div>` +
      `<div id="eager" ${AE.ATTR_LAZY}="/feed/b" loading="eager"></div>`;
    initLazyViews({root: doc});
    await settle();

    expect(fetched.length).toBe(1);
    expect(fetched[0]).toContain('/feed/b');

    const lazyObserver = observers.find(
      (o) => o.margin === LAZY_LOAD_VIEWPORT_MARGIN,
    );
    expect(lazyObserver).toBeDefined();
    // A view a scroll container's page away counts as near, too.
    expect(lazyObserver!.scrollMargin).toBe(LAZY_LOAD_VIEWPORT_MARGIN);
    const lazyEl = doc.getElementById('lazy')!;
    expect(lazyObserver!.targets).toContain(lazyEl);
    expect(lazyObserver!.targets).not.toContain(doc.getElementById('eager')!);

    lazyObserver!.fire(lazyEl);
    await settle();
    expect(fetched.length).toBe(2);
    expect(fetched[1]).toContain('/feed/a');
    expect(lazyObserver!.targets).not.toContain(lazyEl);
  });
});
