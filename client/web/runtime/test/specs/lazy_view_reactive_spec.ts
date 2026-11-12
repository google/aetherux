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

// DOM tier: a lazy view with a bound `src` (src/plugins/lazy_views.ts, C6 of
// the MCP Apps plan). The kernel's `ae-attr` binding rewrites `ae-lazy`; the
// view aborts the load in flight, keeps its old content until the new route
// swaps in (whose `Aether.init` runs the old subtree's teardowns), coalesces
// changes to one load per animation frame, and never fetches another origin.

import {AE} from '../../src/constants';
import {initLazyViews, resolveLazyTarget} from '../../src/plugins/lazy_views';
import {describeDom} from '../harness';

interface FetchCall {
  url: string;
  signal?: AbortSignal;
  resolve: (html: string, status?: number) => void;
}

/** A route page whose root shows `text`. */
function routePage(route: string, text: string): string {
  return (
    '<!DOCTYPE html><html><body>' +
    `<div id="${AE.ID_ROOT}" ${AE.ATTR_ROUTE}="${route}"><p class="lv-text">${text}</p></div>` +
    '</body></html>'
  );
}

describeDom('reactive lazy views (bound src)', () => {
  const GLOBALS = [
    'window',
    'document',
    'DOMParser',
    'MutationObserver',
    'requestAnimationFrame',
    'fetch',
    'IntersectionObserver',
  ];
  let saved: Record<string, any>;
  let dom: any;
  let calls: FetchCall[];
  let frames: Array<() => void>;
  let inits: Array<{el: Element; text: string}>;

  /** Delivers the attribute mutations, runs the queued animation frames, then lets the loads run. */
  async function frame(): Promise<void> {
    await settle();
    const queued = frames.splice(0);
    for (const cb of queued) cb();
    await settle();
  }

  async function settle(): Promise<void> {
    for (let i = 0; i < 10; i++) await new Promise((r) => setTimeout(r, 0));
  }

  function lazyView(attrs = ''): HTMLElement {
    const doc = dom.window.document;
    const root = doc.getElementById(AE.ID_ROOT);
    root.innerHTML =
      `<div ${AE.ATTR_ERROR_BOUNDARY}="">` +
      `<div id="lv" ${AE.ATTR_LAZY}="/flights/a" ${attrs}><p>Loading</p></div></div>`;
    return doc.getElementById('lv');
  }

  function text(el: Element): string {
    return Array.from(el.querySelectorAll('p'))
      .map((p) => p.textContent)
      .join('|');
  }

  beforeEach(() => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!DOCTYPE html><html><body><div id="${AE.ID_ROOT}" ${AE.ATTR_ROUTE}="/flights/index"></div></body></html>`,
      {url: 'https://aether.example/flights/index'},
    );
    const g = globalThis as any;
    saved = {};
    for (const k of GLOBALS) saved[k] = g[k];
    calls = [];
    frames = [];
    inits = [];
    g.window = dom.window;
    g.document = dom.window.document;
    g.DOMParser = dom.window.DOMParser;
    g.MutationObserver = dom.window.MutationObserver;
    g.IntersectionObserver = undefined;
    g.requestAnimationFrame = (cb: () => void) => {
      frames.push(cb);
      return frames.length;
    };
    g.fetch = (url: string, init?: RequestInit) =>
      new Promise((resolve, reject) => {
        const signal = init?.signal ?? undefined;
        signal?.addEventListener('abort', () => {
          const err = new Error('aborted');
          err.name = 'AbortError';
          reject(err);
        });
        calls.push({
          url,
          signal,
          resolve: (html: string, status = 200) =>
            resolve({
              ok: status >= 200 && status < 300,
              status,
              statusText: status === 200 ? 'OK' : 'Server Error',
              url: '',
              headers: {
                get: (k: string) =>
                  k.toLowerCase() === 'content-type' ? 'text/html' : null,
              },
              text: async () => html,
            }),
        });
      });
    dom.window.Aether = {
      init: (el: Element) => inits.push({el, text: text(el)}),
    };
  });

  afterEach(() => {
    const g = globalThis as any;
    for (const k of GLOBALS) g[k] = saved[k];
    dom.window.close();
  });

  it('loads the initial target, then reloads when the bound src changes, without a flash', async () => {
    const el = lazyView();
    initLazyViews({root: dom.window.document});
    await settle();
    expect(calls.length).toBe(1);
    expect(calls[0].url).toBe('/flights/a?format=spa');
    calls[0].resolve(routePage('/flights/a', 'A'));
    await settle();
    expect(text(el)).toBe('A');
    expect(el.getAttribute(AE.ATTR_LAZY_LOADED)).toBe('true');
    expect(inits.map((i) => i.text)).toEqual(['A']);

    // What the kernel's `ae-attr` binding does on a state change.
    el.setAttribute(AE.ATTR_LAZY, '/flights/b');
    await frame();
    expect(calls.length).toBe(2);
    expect(calls[1].url).toBe('/flights/b?format=spa');
    // The old content stays while the new route loads.
    expect(text(el)).toBe('A');
    expect(el.getAttribute(AE.ATTR_LAZY_LOADED)).toBe('pending');

    calls[1].resolve(routePage('/flights/b', 'B'));
    await settle();
    expect(text(el)).toBe('B');
    expect(el.getAttribute(AE.ATTR_LAZY_LOADED)).toBe('true');
    // The swap re-initialises the view: the kernel tears down the scopes of
    // the subtree that left and mounts the new one's.
    expect(inits.map((i) => i.text)).toEqual(['A', 'B']);
    expect(inits[1].el).toBe(el);
  });

  it('aborts the load in flight when the target changes again', async () => {
    const el = lazyView();
    initLazyViews({root: dom.window.document});
    await settle();
    calls[0].resolve(routePage('/flights/a', 'A'));
    await settle();

    el.setAttribute(AE.ATTR_LAZY, '/flights/b');
    await frame();
    el.setAttribute(AE.ATTR_LAZY, '/flights/c');
    await frame();
    expect(calls.map((c) => c.url)).toEqual([
      '/flights/a?format=spa',
      '/flights/b?format=spa',
      '/flights/c?format=spa',
    ]);
    expect(calls[1].signal?.aborted).toBeTrue();
    expect(calls[2].signal?.aborted).toBeFalse();

    // A late answer for the abandoned target changes nothing.
    calls[1].resolve(routePage('/flights/b', 'B'));
    await settle();
    expect(text(el)).toBe('A');

    calls[2].resolve(routePage('/flights/c', 'C'));
    await settle();
    expect(text(el)).toBe('C');
    expect(inits.map((i) => i.text)).toEqual(['A', 'C']);
    expect(el.classList.contains(AE.CLASS_LAZY_ERROR)).toBeFalse();
  });

  it('coalesces changes within a frame into one load of the last target', async () => {
    const el = lazyView();
    initLazyViews({root: dom.window.document});
    await settle();
    calls[0].resolve(routePage('/flights/a', 'A'));
    await settle();

    el.setAttribute(AE.ATTR_LAZY, '/flights/b');
    el.setAttribute(AE.ATTR_LAZY, '/flights/c');
    el.setAttribute(AE.ATTR_LAZY, '/flights/d');
    await settle();
    expect(calls.length).toBe(1);
    await frame();
    expect(calls.map((c) => c.url)).toEqual([
      '/flights/a?format=spa',
      '/flights/d?format=spa',
    ]);

    // Away and back within a frame: what is on screen stays, nothing loads.
    el.setAttribute(AE.ATTR_LAZY, '/flights/e');
    el.setAttribute(AE.ATTR_LAZY, '/flights/a');
    await frame();
    expect(calls.length).toBe(2);
    expect(calls[1].signal?.aborted).toBeTrue();
    expect(el.getAttribute(AE.ATTR_LAZY_LOADED)).toBe('true');
    expect(text(el)).toBe('A');
  });

  it('a failed reload drops the stale content and trips the nearest boundary', async () => {
    const el = lazyView();
    const boundary = el.parentElement as any;
    const tripped: unknown[] = [];
    boundary[AE.EXPANDO_TRIGGER_ERROR] = (err: unknown) => tripped.push(err);
    initLazyViews({root: dom.window.document});
    await settle();
    calls[0].resolve(routePage('/flights/a', 'A'));
    await settle();

    el.setAttribute(AE.ATTR_LAZY, '/flights/missing');
    await frame();
    // A 500: a 404 would also try the static `.html` fallbacks first.
    calls[1].resolve('', 500);
    await settle();
    // Back to the view's own children (its placeholder).
    expect(text(el)).toBe('Loading');
    expect(el.getAttribute(AE.ATTR_LAZY_LOADED)).toBe('error');
    expect(el.classList.contains(AE.CLASS_LAZY_ERROR)).toBeTrue();
    expect(tripped.length).toBe(1);
    // The cleared subtree was torn down through `Aether.init` as well.
    expect(inits.map((i) => i.text)).toEqual(['A', 'Loading']);

    // The next target loads again and clears the error mark.
    el.setAttribute(AE.ATTR_LAZY, '/flights/b');
    await frame();
    calls[2].resolve(routePage('/flights/b', 'B'));
    await settle();
    expect(text(el)).toBe('B');
    expect(el.classList.contains(AE.CLASS_LAZY_ERROR)).toBeFalse();
  });

  it('never fetches another origin or a refused URL; aborts are not failures', async () => {
    const el = lazyView();
    const boundary = el.parentElement as any;
    const tripped: unknown[] = [];
    boundary[AE.EXPANDO_TRIGGER_ERROR] = (err: unknown) => tripped.push(err);
    initLazyViews({root: dom.window.document});
    await settle();
    calls[0].resolve(routePage('/flights/a', 'A'));
    await settle();

    const refused: string[] = [
      'https://evil.example/x',
      '//evil.example/x',
      AE.SECURITY_URL_INVALID as string,
    ];
    for (const bad of refused) {
      el.setAttribute(AE.ATTR_LAZY, bad);
      await frame();
    }
    expect(calls.length).toBe(1);
    expect(tripped.length).toBe(3);
    expect(el.getAttribute(AE.ATTR_LAZY_LOADED)).toBe('error');

    // Same-origin absolute URLs are routes like any other.
    el.setAttribute(AE.ATTR_LAZY, 'https://aether.example/flights/b');
    await frame();
    expect(calls.length).toBe(2);
    expect(calls[1].url).toBe('https://aether.example/flights/b');
    el.setAttribute(AE.ATTR_LAZY, '/flights/c');
    await frame();
    expect(calls[1].signal?.aborted).toBeTrue();
    expect(tripped.length).toBe(3);
  });

  it('a placeholder value unloads the view to its own children; a real target loads it again', async () => {
    const el = lazyView();
    initLazyViews({root: dom.window.document});
    await settle();
    calls[0].resolve(routePage('/flights/a', 'A'));
    await settle();

    el.setAttribute(AE.ATTR_LAZY, '');
    await frame();
    expect(text(el)).toBe('Loading');
    expect(el.hasAttribute(AE.ATTR_LAZY_LOADED)).toBeFalse();
    expect(calls.length).toBe(1);

    el.setAttribute(AE.ATTR_LAZY, 'b');
    await frame();
    // Relative to the current route's directory, as a static target is.
    expect(calls[1].url).toBe('/flights/b?format=spa');
    calls[1].resolve(routePage('/flights/b', 'B'));
    await settle();
    expect(text(el)).toBe('B');
  });

  it('a target that changes before the first load starts is the one loaded', async () => {
    const el = lazyView();
    el.setAttribute(AE.ATTR_LAZY, '');
    initLazyViews({root: dom.window.document});
    await settle();
    expect(calls.length).toBe(0);
    el.setAttribute(AE.ATTR_LAZY, '/flights/z');
    await frame();
    expect(calls.map((c) => c.url)).toEqual(['/flights/z?format=spa']);
  });

  it('stops the loads of lazy views inside the content it replaces', async () => {
    const el = lazyView();
    initLazyViews({root: dom.window.document});
    await settle();
    calls[0].resolve(
      routePage(
        '/flights/a',
        `A</p><div id="inner" ${AE.ATTR_LAZY}="/flights/inner"></div><p>`,
      ),
    );
    await settle();
    initLazyViews({root: el});
    await settle();
    expect(calls[1].url).toBe('/flights/inner?format=spa');

    el.setAttribute(AE.ATTR_LAZY, '/flights/b');
    await frame();
    calls[2].resolve(routePage('/flights/b', 'B'));
    await settle();
    expect(calls[1].signal?.aborted).toBeTrue();
    expect(text(el)).toBe('B');
  });

  it('resolves targets as the static path always did', () => {
    const root = dom.window.document;
    expect(resolveLazyTarget('', root)).toBeNull();
    expect(resolveLazyTarget('true', root)).toBeNull();
    expect(resolveLazyTarget('suspense', root)).toBeNull();
    expect(resolveLazyTarget('card', root)).toBe('/flights/card');
    expect(resolveLazyTarget('/x/y', root)).toBe('/x/y');
    expect(resolveLazyTarget(AE.SECURITY_URL_INVALID, root)).toBe(
      AE.SECURITY_URL_INVALID,
    );
  });
});
