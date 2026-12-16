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

// DOM tier: the route page transport (plugins/route_document.ts) read against
// real SSR golden pages. Every fetched route -- SPA navigation, prefetch,
// lazy view -- goes through `routeDocumentToPayload`, so what it extracts
// from a page is the whole contract between the server's HTML and the SPA.

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import {
  resolveBasePathTarget,
  resolveRelativeRoute,
  type AetherLayoutPayload,
} from '../../src/plugins/common';
import {
  ensureTemplateManifest,
  getOfflineLayout,
  offlineResponse,
  offlineWorkerSyncLists,
  saveRouteToOfflineCache,
  type OfflineRouteRecord,
} from '../../src/plugins/offline';
import {
  ATTR_ROUTE_SCRIPT,
  PLUGIN_SCRIPTS_URL_PREFIX,
  ROUTE_SCRIPTS_URL_PREFIX,
  adoptLandingDerive,
  ensureScriptLoaded,
  fetchRouteDocument,
  isPluginScriptUrl,
  isRouteScriptExecuted,
  isRouteScriptUrl,
  parseInertFragment,
  pluginScriptsUrlPrefix,
  preloadRouteScript,
  readRouteDocument,
  routeDocumentToPayload,
  routeDocumentUrl,
  routeScriptFromLink,
  runRouteScripts,
} from '../../src/plugins/route_document';
import {getStorageAdapter} from '../../src/plugins/storage';
import {applyTreePatches} from '../../src/plugins/subtree';
import {serviceWorkerScriptUrl} from '../../src/sw_url';
import {describeDom, goldenPageHtml} from '../harness';

declare const require: (id: string) => any;

function fakeResponse(headers: Record<string, string>): Response {
  const lower: Record<string, string> = {};
  for (const [k, v] of Object.entries(headers)) lower[k.toLowerCase()] = v;
  return {
    headers: {get: (k: string) => lower[k.toLowerCase()] ?? null},
  } as unknown as Response;
}

describe('route page URLs', () => {
  it('maps a route to its page path, dropping legacy extensions', () => {
    expect(routeDocumentUrl('/docs/intro')).toBe('/docs/intro');
    expect(routeDocumentUrl('docs/intro.json')).toBe('/docs/intro');
    expect(routeDocumentUrl('/docs/intro.html?x=1#y')).toBe('/docs/intro');
    expect(routeDocumentUrl('')).toBe('/');
  });

  it('resolves canonical route paths under /_aether when mounted at /_aether', () => {
    const g = globalThis as {window?: unknown};
    const savedWin = g.window;
    try {
      g.window = {location: {pathname: '/_aether/index'}};
      expect(resolveBasePathTarget('/jsx/00_overview_hub')).toBe(
        '/_aether/jsx/00_overview_hub',
      );
      expect(resolveBasePathTarget('/_aether/jsx/00_overview_hub')).toBe(
        '/_aether/jsx/00_overview_hub',
      );
      expect(resolveBasePathTarget('/')).toBe('/_aether/index');
      expect(routeDocumentUrl('/jsx/00_overview_hub')).toBe(
        '/_aether/jsx/00_overview_hub',
      );
      expect(routeDocumentUrl('/compose/01_layout_fundamentals')).toBe(
        '/_aether/compose/01_layout_fundamentals',
      );
    } finally {
      g.window = savedWin;
    }
  });

  it('resolves runtime-computed relative routes against the current folder', () => {
    expect(resolveRelativeRoute('01_lesson', '/_aether/swiftui/00_hub')).toBe(
      '/_aether/swiftui/01_lesson',
    );
    expect(resolveRelativeRoute('./a?x=1#b', '/flutter/00_hub')).toBe(
      '/flutter/a?x=1#b',
    );
    expect(resolveRelativeRoute('../jsx/02', '/_aether/swiftui/00_hub')).toBe(
      '/_aether/jsx/02',
    );
    for (const unchanged of [
      '/abs',
      '#top',
      'https://x.dev',
      '{"a":1}',
      'a b',
    ]) {
      expect(resolveRelativeRoute(unchanged, '/_aether/swiftui/00_hub')).toBe(
        unchanged,
      );
    }
    const g = globalThis as {window?: unknown};
    const savedWin = g.window;
    try {
      g.window = {location: {pathname: '/_aether/swiftui/00_overview_hub'}};
      expect(resolveBasePathTarget('01_layout_fundamentals')).toBe(
        '/_aether/swiftui/01_layout_fundamentals',
      );
      g.window = {location: {pathname: '/swiftui/00_overview_hub'}};
      expect(resolveBasePathTarget('01_layout_fundamentals')).toBe(
        '/swiftui/01_layout_fundamentals',
      );
    } finally {
      g.window = savedWin;
    }
  });

  it('accepts only route script URLs', () => {
    expect(
      isRouteScriptUrl(`${ROUTE_SCRIPTS_URL_PREFIX}index.0123abcd.js`),
    ).toBeTrue();
    expect(
      isRouteScriptUrl(`${ROUTE_SCRIPTS_URL_PREFIX}debug.0123abcd.sandbox.js`),
    ).toBeTrue();
    for (const bad of [
      'https://evil.example/_aether/scripts/routes/x.js',
      '/_aether/scripts/routes/../x.js',
      '/_aether/scripts/routes/x.js?y',
      '/_aether/runtime/aether.js',
      '/_aether/scripts/routes/x.css',
      undefined,
    ]) {
      expect(isRouteScriptUrl(bad)).withContext(String(bad)).toBeFalse();
    }
  });

  it('reads the route script from a modulepreload Link only', () => {
    const url = `${ROUTE_SCRIPTS_URL_PREFIX}a.0123abcd.js`;
    expect(
      routeScriptFromLink(
        fakeResponse({
          Link: `</x.css>; rel=preload, <${url}>; rel=modulepreload`,
        }),
      ),
    ).toBe(url);
    expect(
      routeScriptFromLink(fakeResponse({Link: `<${url}>; rel=preload`})),
    ).toBeUndefined();
    expect(
      routeScriptFromLink(
        fakeResponse({Link: '<https://evil.example/x.js>; rel=modulepreload'}),
      ),
    ).toBeUndefined();
    expect(routeScriptFromLink(fakeResponse({}))).toBeUndefined();
  });

  it('fetches a route document in one request at its explicit URL', async () => {
    const calls: string[] = [];
    const makeRes = (status: number) =>
      ({
        ok: status >= 200 && status < 300,
        status,
        headers: {get: () => null},
      }) as unknown as Response;
    const r1 = await fetchRouteDocument(async (url: string) => {
      calls.push(url);
      return makeRes(404);
    }, '/site/missing.html?format=spa');
    expect(r1.status).toBe(404);
    // No `.html` / `/index.html` retries: the URL already names the file.
    expect(calls).toEqual(['/site/missing.html?format=spa']);
  });
});

describeDom('route page payloads (golden pages)', () => {
  let saved: {document: any; DOMParser: any};
  let dom: any;

  beforeEach(() => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM('<!DOCTYPE html><html><body></body></html>', {
      url: 'https://aether.example/',
    });
    const g = globalThis as any;
    saved = {document: g.document, DOMParser: g.DOMParser};
    g.document = dom.window.document;
    g.DOMParser = dom.window.DOMParser;
  });

  afterEach(() => {
    const g = globalThis as any;
    g.document = saved.document;
    g.DOMParser = saved.DOMParser;
    dom.window.close();
  });

  it('names the route script from the inline copy, and trust from the header (or document on static CDN)', () => {
    const html = goldenPageHtml('aetherux/jsx/02_interactive_states');
    const attr = new RegExp(`${ATTR_ROUTE_SCRIPT}="([^"]+)"`).exec(html)?.[1];
    expect(attr)
      .withContext('golden page names its route script')
      .toBeDefined();

    // Explicit `X-Aether-Trust: 0` from a live server overrides the document's `ae-trusted="true"`.
    const untrusted = routeDocumentToPayload(
      html,
      fakeResponse({'X-Aether-Trust': '0'}),
      '/fallback',
    );
    expect(untrusted.route_script_url).toBe(attr);
    expect(untrusted.is_trusted).toBeFalse();
    expect(untrusted.html_content).toContain('id="ae-root"');
    expect(untrusted.dynamic_state).toEqual(jasmine.any(Object));
    expect(untrusted.js_hash).toBe('0badf00d');

    // Static CDN response (no `X-Aether-Trust` header) derives trust from the pre-rendered document.
    const staticTrusted = routeDocumentToPayload(
      html,
      fakeResponse({}),
      '/fallback',
    );
    expect(staticTrusted.is_trusted).toBeTrue();

    const staticUntrusted = routeDocumentToPayload(
      goldenPageHtml('aetherux/debug'),
      fakeResponse({}),
      '/debug',
    );
    expect(staticUntrusted.is_trusted).toBeFalse();

    const trusted = routeDocumentToPayload(
      html,
      fakeResponse({
        'X-Aether-Trust': '1',
        'X-Aether-Route': '/jsx/02_interactive_states',
      }),
      '/fallback',
    );
    expect(trusted.is_trusted).toBeTrue();
    expect(trusted.route).toBe('/jsx/02_interactive_states');
  });

  it('prefers the Link header over the inline attribute', () => {
    const html = goldenPageHtml('aetherux/jsx/02_interactive_states');
    const url = `${ROUTE_SCRIPTS_URL_PREFIX}jsx/02_interactive_states.feedf00d.js`;
    const payload = routeDocumentToPayload(
      html,
      fakeResponse({Link: `<${url}>; rel=modulepreload`}),
      '/x',
    );
    expect(payload.route_script_url).toBe(url);
  });

  it('carries the sandbox script of an untrusted-code route', () => {
    const payload = routeDocumentToPayload(
      goldenPageHtml('aetherux/debug'),
      fakeResponse({}),
      '/debug',
    );
    expect(payload.sandbox_script).toMatch(
      /^\/_aether\/scripts\/routes\/debug\.[0-9a-f]{8}\.sandbox\.js$/,
    );
  });

  it('lifts deferred slot templates into fragments', () => {
    const payload = routeDocumentToPayload(
      goldenPageHtml('aetherux/jsx/12_streaming_ssr'),
      fakeResponse({}),
      '/jsx/12_streaming_ssr',
    );
    // The slot id is `ae_suspense_slot_` + the SUSPENSE node's (hashed) id.
    const ids = (payload.fragments || []).map((f) => f.slot_id);
    expect(ids.length).toBe(1);
    expect(ids[0]).toMatch(/^ae_suspense_slot_n_[0-9A-Za-z]{6}$/);
    expect(payload.html_content).toContain(ids[0]);
  });

  it('parses fragments inertly', () => {
    const frag = parseInertFragment(
      '<div id="a"></div><script>globalThis.__ae_ran = 1</script>',
    );
    document.body.replaceChildren(frag);
    expect((globalThis as any).__ae_ran).toBeUndefined();
    expect((dom.window as any).__ae_ran).toBeUndefined();
    expect(document.getElementById('a')).not.toBeNull();
  });

  it('computes route egressBytes (HTML + route CSS + route JS) excluding global bundles and dev-only overhead', () => {
    const globalCssTag =
      '<style id="__AE_INLINE_STYLES__" ae-styles="34d8c309">.a{color:red}</style>';
    const routeCssTag =
      '<style id="__AE_INLINE_STYLES__">.custom{color:blue}</style>';
    const runtimeTag = '<script id="__AE_RUNTIME__">console.log("rt")</script>';
    const routeScriptTag =
      '<script type="module" ae-route-script="/_aether/scripts/routes/x.0123abcd.js">export default 1;</script>';
    const bridgeTag =
      '<script id="__AE_BRIDGE__">console.log("bridge")</script>';
    const stateTag =
      '<script id="__AE_STATE__" type="application/json">{"x":1,"diagnostics":[{"code":"W1"}]}</script>';
    const rootTag = '<div id="ae-root">Hello</div>';
    const html = `<!DOCTYPE html><html><head>${globalCssTag}${routeCssTag}</head><body>${rootTag}${stateTag}${runtimeTag}${routeScriptTag}${bridgeTag}</body></html>`;

    const payload = routeDocumentToPayload(html, fakeResponse({}), '/x');
    expect(payload.inlinedCssBytes).toBe(globalCssTag.length);
    expect(payload.inlinedJsBytes).toBe(runtimeTag.length);
    expect(payload.routeCssBytes).toBe(routeCssTag.length);
    expect(payload.routeJsBytes).toBe(routeScriptTag.length);
    expect(payload.rawTotalBytes).toBe(html.length);
    const expectedDevBytes =
      bridgeTag.length + ',"diagnostics":[{"code":"W1"}]'.length;
    const expectedHtmlBytes =
      html.length -
      globalCssTag.length -
      runtimeTag.length -
      routeCssTag.length -
      routeScriptTag.length -
      expectedDevBytes;
    expect(payload.routeHtmlBytes).toBe(expectedHtmlBytes);
    expect(payload.egressBytes).toBe(
      expectedHtmlBytes + routeCssTag.length + routeScriptTag.length,
    );
  });

  it('computes routeJsBytes from system.route_js_bytes or ae-route-bytes and sets inlinedJsBytes=0 when runtime is external (format=spa)', () => {
    const headBootScript =
      '<script>window.__AE_DEFAULT_THEME__="light";</script>';
    const extRuntimeTag =
      '<script type="module" id="__AE_RUNTIME__" src="/_aether/scripts/aether.12345678.js" ae-hash="12345678"></script>';
    const extRouteScriptTag =
      '<script type="module" src="/_aether/scripts/routes/x.0123abcd.js" ae-route-script="/_aether/scripts/routes/x.0123abcd.js" ae-route-bytes="1420"></script>';
    const bootTag =
      '<script type="module" id="__AE_BOOT__">window.Aether.boot();</script>';
    const sysTag =
      '<script id="__AE_SYSTEM__" type="application/json">{"trusted":true,"route_js_bytes":1420}</script>';
    const rootTag = '<div id="ae-root">Hello</div>';
    const html = `<!DOCTYPE html><html><head>${headBootScript}</head><body>${rootTag}${sysTag}${extRuntimeTag}${extRouteScriptTag}${bootTag}</body></html>`;

    const payload = routeDocumentToPayload(html, fakeResponse({}), '/x');
    expect(payload.route_script_url).toBe(
      '/_aether/scripts/routes/x.0123abcd.js',
    );
    expect(payload.inlinedJsBytes).toBe(0);
    expect(payload.routeJsBytes).toBe(1420);
    const expectedHtmlBytes =
      html.length - headBootScript.length - bootTag.length;
    expect(payload.routeHtmlBytes).toBe(expectedHtmlBytes);
    expect(payload.egressBytes).toBe(expectedHtmlBytes + 1420);
  });

  it('extracts html_lang, html_dir, and negotiated locale (preserving app locale on pinned screens)', () => {
    const golden = routeDocumentToPayload(
      goldenPageHtml('aetherux/jsx/02_interactive_states'),
      fakeResponse({}),
      '/jsx/02_interactive_states',
    );
    expect(golden.html_lang).toBe('en');
    expect(golden.html_dir).toBe('ltr');
    expect(golden.locale).toBe('en');

    const pinnedHtml =
      '<!DOCTYPE html><html lang="en" dir="ltr"><body>' +
      '<div id="ae-root">Pinned</div>' +
      '<script id="__AE_SYSTEM__" type="application/json">{"locale":"ar","dir":"ltr"}</script>' +
      '</body></html>';
    const pinned = routeDocumentToPayload(
      pinnedHtml,
      fakeResponse({}),
      '/pinned',
    );
    expect(pinned.html_lang).toBe('en');
    expect(pinned.html_dir).toBe('ltr');
    expect(pinned.locale).toBe('ar');
  });

  it('applies insert, update (replace_children=false), and remove while preserving input value', async () => {
    const g = globalThis as Record<string, unknown>;
    const savedWin = g.window;
    const savedNode = g.Node;
    const savedCss = g.CSS;
    try {
      const doc = dom.window.document as Document;
      doc.body.replaceChildren(
        parseInertFragment(
          '<main id="aether-root">' +
            '<div id="cards"><span id="card_a">A</span><span id="card_b">B</span></div>' +
            '<div id="box_shell" class="old"><input id="notes_input" value="initial" /></div>' +
            '</main>',
        ),
      );
      g.window = dom.window;
      g.Node = dom.window.Node;
      g.CSS = {escape: (s: string) => s};
      const initSpy = jasmine.createSpy('init');
      const pruneSpy = jasmine.createSpy('pruneSlotRegistry');
      dom.window.Aether = {
        _liveState: {greeting: 'Live Hello'},
        init: initSpy,
        pruneSlotRegistry: pruneSpy,
        _beforeUpdate: jasmine.createSpy('beforeUpdate'),
        _afterUpdate: jasmine.createSpy('afterUpdate'),
      };

      const input = doc.getElementById('notes_input') as HTMLInputElement;
      input.value = 'user typed';

      await applyTreePatches({
        css: '.ae-patched { color: green; }',
        patches: [
          {
            op: 'insert',
            target_id: 'cards',
            index: 1,
            html: '<span id="card_mid">MID</span>',
          },
          {
            op: 'update',
            target_id: 'box_shell',
            replace_children: false,
            html: '<div id="box_shell" class="new ae-patched"></div>',
          },
          {
            op: 'remove',
            target_id: 'card_a',
          },
        ],
      });

      const cards = doc.getElementById('cards')!;
      expect(Array.from(cards.children).map((c) => c.id)).toEqual([
        'card_mid',
        'card_b',
      ]);
      const shell = doc.getElementById('box_shell')!;
      expect(shell.className).toBe('new ae-patched');
      const keptInput = doc.getElementById('notes_input') as HTMLInputElement;
      expect(keptInput).not.toBeNull();
      expect(keptInput.value).toBe('user typed');
      expect(
        doc.head.querySelector('style[data-ae-patch-css]')?.textContent,
      ).toContain('.ae-patched');
      expect(initSpy).toHaveBeenCalled();
      expect(pruneSpy).toHaveBeenCalled();
    } finally {
      g.window = savedWin;
      g.Node = savedNode;
      g.CSS = savedCss;
    }
  });

  it('extracts offline_mode from __AE_OFFLINE_MODE__ and round-trips through offlineResponse', async () => {
    const html = goldenPageHtml('aetherux/jsx/14_offline');
    const payload = routeDocumentToPayload(
      html,
      fakeResponse({
        'X-Aether-Trust': '1',
        'X-Aether-Route': '/jsx/14_offline',
        ETag: '"etag-14"',
      }),
      '/jsx/14_offline',
    );
    expect(payload.offline_mode).toBe('eager');
    expect(payload.is_trusted).toBeTrue();
    expect(payload.route_script_url).toMatch(
      /^\/_aether\/scripts\/routes\/jsx\/14_offline\.[0-9a-f]{8}\.js$/,
    );

    const synthRes = offlineResponse(payload as OfflineRouteRecord);
    const roundTripped = await readRouteDocument(synthRes, '/fallback');
    expect(roundTripped.route).toBe('/jsx/14_offline');
    expect(roundTripped.lfh).toBe(payload.lfh);
    expect(roundTripped.is_trusted).toBeTrue();
    expect(roundTripped.etag).toBe('"etag-14"');
    expect(roundTripped.offline_mode).toBe('eager');
    expect(roundTripped.route_script_url).toBe(payload.route_script_url);
    expect(roundTripped.html_content).toContain('id="ae-root"');
    // Must not double-wrap `<main id="ae-root">` inside another `#ae-root`.
    expect(roundTripped.html_content?.match(/id="ae-root"/g)?.length).toBe(1);
  });

  it('hydrates U6 reference entries from bundle.web.<hash>.json without clobbering already-hydrated routes', async () => {
    const g = globalThis as Record<string, unknown>;
    const savedWin = g.window;
    const savedNav = g.navigator;
    try {
      g.window = dom.window;
      g.navigator = {onLine: true};
      const win = dom.window as Record<string, unknown>;
      // Seed an already-hydrated route (as SSR boot does) with matching lfh.
      saveRouteToOfflineCache(
        '/seeded',
        {
          route: '/seeded',
          lfh: 'lfh_seeded_1',
          html_content: '<main id="ae-root"><p>Seeded Content</p></main>',
          is_trusted: true,
          offline_mode: 'eager',
        },
        'eager',
      );
      // Strict opt-out (`offline="none"`) must not persist.
      saveRouteToOfflineCache(
        '/ephemeral',
        {
          route: '/ephemeral',
          lfh: 'lfh_ephemeral',
          html_content: '<main id="ae-root"><p>Secret</p></main>',
          offline_mode: 'none',
        },
        'none',
      );
      const manifest = win['_aether_template_manifest'] as Record<
        string,
        unknown
      >;
      expect(manifest['/ephemeral']).toBeUndefined();

      const eagerHtml =
        '<!DOCTYPE html><html lang="en"><head><title>Eager Page</title></head><body>' +
        '<main id="ae-root" ae-route="/jsx/14_offline"><p>Hydrated Offline Feed</p></main>' +
        '<script id="__AE_SYSTEM__" type="application/json">{"is_trusted":true,"locale":"en"}</script>' +
        '<script id="__AE_MANIFEST__" type="application/json">{"route":"/jsx/14_offline","lfh":"lfh_14"}</script>' +
        '<script id="__AE_STATE__" type="application/json">{"news_feed":[{"id":"1"}]}</script>' +
        '<script id="__AE_OFFLINE_MODE__" type="application/json">"eager"</script>' +
        '</body></html>';

      const fetchedUrls: string[] = [];
      win['Aether'] = {
        fetch: async (url: string) => {
          fetchedUrls.push(url);
          if (url === '/_aether/bundles/bundle.web.abcd1234.json') {
            const headers: Record<string, string> = {
              'content-type': 'application/json',
            };
            return {
              ok: true,
              status: 200,
              type: 'basic',
              url: 'https://aether.example' + url,
              headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
              json: async () => ({
                bundle_id: 'abcd1234',
                bundle_hash: 'abcd1234',
                routes: {
                  '/seeded': {
                    route: '/seeded',
                    lfh: 'lfh_seeded_1',
                    html: '/seeded',
                    style_hash: 's1',
                    offline_mode: 'eager',
                  },
                  '/jsx/14_offline': {
                    route: '/jsx/14_offline',
                    lfh: 'lfh_14',
                    html: '/jsx/14_offline',
                    style_hash: 's2',
                    offline_mode: 'eager',
                    route_script:
                      '/_aether/scripts/routes/jsx/14_offline.11223344.js',
                  },
                },
              }),
            };
          }
          if (url === '/jsx/14_offline?format=spa') {
            const headers: Record<string, string> = {
              'content-type': 'text/html; charset=utf-8',
              'x-aether-trust': '1',
              'x-aether-route': '/jsx/14_offline',
            };
            return {
              ok: true,
              status: 200,
              type: 'basic',
              url: 'https://aether.example' + url,
              headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
              text: async () => eagerHtml,
            };
          }
          throw new Error(`unexpected fetch: ${url}`);
        },
      };

      await ensureTemplateManifest('/_aether/bundles/bundle.web.abcd1234.json');
      expect(win['_aether_bundle_hash']).toBe('abcd1234');
      // `/seeded` already had matching LFH and `html_content`, so it was kept without re-fetching.
      expect(fetchedUrls).toEqual([
        '/_aether/bundles/bundle.web.abcd1234.json',
        '/jsx/14_offline?format=spa',
      ]);

      const seededLayout = await getOfflineLayout('/seeded');
      expect(seededLayout?.html_content).toContain('Seeded Content');

      const hydratedLayout = await getOfflineLayout('/jsx/14_offline');
      expect(hydratedLayout?.html_content).toContain('Hydrated Offline Feed');
      expect(hydratedLayout?.dynamic_state).toEqual({news_feed: [{id: '1'}]});
      expect(hydratedLayout?.route_script_url).toBe(
        '/_aether/scripts/routes/jsx/14_offline.11223344.js',
      );
      expect(hydratedLayout?.is_trusted).toBeTrue();
    } finally {
      g.window = savedWin;
      g.navigator = savedNav;
    }
  });

  it('pre-warms eager route modules, sandbox scripts and trusted seed resources', async () => {
    const g = globalThis as Record<string, unknown>;
    const savedWin = g.window;
    const savedNav = g.navigator;
    const savedFetch = g.fetch;
    try {
      g.window = dom.window;
      g.navigator = {onLine: true};
      const win = dom.window as Record<string, unknown>;
      const trustedScript = '/_aether/scripts/routes/jsx/warm_a.aaaa1111.js';
      const untrustedScript = '/_aether/scripts/routes/jsx/warm_b.bbbb2222.js';
      const sandboxScript =
        '/_aether/scripts/routes/jsx/warm_b.bbbb2222.sandbox.js';
      const runner = '/_aether/scripts/sandbox_runner.cccc3333.js';

      const stored = new Map<string, unknown>([
        ['prefs::/api/prefs.json', {theme: 'kept'}],
      ]);
      const adapterModes: unknown[] = [];
      win['AetherPlugins'] = {
        storage: {
          getStorageAdapter: (mode: unknown) => {
            adapterModes.push(mode);
            return {
              getItem: async (k: string) => stored.get(k),
              setItem: async (k: string, v: unknown) => void stored.set(k, v),
            };
          },
        },
      };

      const rawFetches: string[] = [];
      g.fetch = async (url: string) => {
        rawFetches.push(url);
        return {ok: true};
      };

      const page = (route: string, trusted: boolean) => ({
        ok: true,
        status: 200,
        type: 'basic',
        url: 'https://aether.example' + route + '?format=spa',
        headers: {
          get: (k: string) =>
            ({
              'content-type': 'text/html; charset=utf-8',
              'x-aether-trust': trusted ? '1' : '0',
              'x-aether-route': route,
            })[k.toLowerCase()] ?? null,
        },
        text: async () =>
          '<!DOCTYPE html><html><body>' +
          `<main id="ae-root" ae-route="${route}"><p>${route}</p></main>` +
          '<script id="__AE_OFFLINE_MODE__" type="application/json">"eager"</script>' +
          '</body></html>',
      });
      const json = (body: unknown) => ({
        ok: true,
        status: 200,
        type: 'basic',
        url: 'https://aether.example/x',
        headers: {
          get: (k: string) =>
            k.toLowerCase() === 'content-type' ? 'application/json' : null,
        },
        json: async () => body,
      });
      const fetched: string[] = [];
      win['Aether'] = {
        fetch: async (url: string) => {
          fetched.push(url);
          if (url === '/_aether/bundles/bundle.web.feed0001.json') {
            return json({
              bundle_id: 'feed0001',
              shell_assets: {
                runtime_js: '/_aether/scripts/aether.0badf00d.js',
                sandbox_runner_js: runner,
                plugins: [],
              },
              routes: {
                '/jsx/warm_a': {
                  route: '/jsx/warm_a',
                  html: '/jsx/warm_a',
                  lfh: 'lfh_a',
                  offline_mode: 'eager',
                  route_script: trustedScript,
                  seed_resources: [
                    {id: 'feed', url: '/api/feed.json', persist_mode: 3},
                    {id: 'prefs', url: '/api/prefs.json', persist_mode: 2},
                    {
                      id: 'evil',
                      url: 'https://evil.example/x.json',
                      persist_mode: 3,
                    },
                  ],
                },
                '/jsx/warm_b': {
                  route: '/jsx/warm_b',
                  html: '/jsx/warm_b',
                  lfh: 'lfh_b',
                  offline_mode: 'eager',
                  route_script: untrustedScript,
                  sandbox_script: sandboxScript,
                  seed_resources: [
                    {id: 'secret', url: '/api/secret.json', persist_mode: 3},
                  ],
                },
              },
            });
          }
          if (url === '/jsx/warm_a?format=spa') {
            return page('/jsx/warm_a', true);
          }
          if (url === '/jsx/warm_b?format=spa') {
            return page('/jsx/warm_b', false);
          }
          if (url === '/api/feed.json') return json({items: [1, 2]});
          throw new Error(`unexpected fetch: ${url}`);
        },
      };

      await ensureTemplateManifest('/_aether/bundles/bundle.web.feed0001.json');

      // Both routes' page modules are preloaded (fetched + compiled, not run).
      const preloads = Array.from(
        dom.window.document.head.querySelectorAll('link[rel="modulepreload"]'),
      ).map((l) => (l as HTMLLinkElement).getAttribute('href'));
      expect(preloads).toContain(trustedScript);
      expect(preloads).toContain(untrustedScript);
      // The untrusted route's sandbox runner and script go to the HTTP cache.
      expect(rawFetches.sort()).toEqual([runner, sandboxScript].sort());
      // Only the trusted route's same-origin seed that was not stored yet is
      // fetched, into the storage its persist mode names.
      expect(fetched).toContain('/api/feed.json');
      expect(fetched).not.toContain('/api/prefs.json');
      expect(fetched).not.toContain('/api/secret.json');
      expect(fetched).not.toContain('https://evil.example/x.json');
      expect(stored.get('feed::/api/feed.json')).toEqual({items: [1, 2]});
      expect(stored.get('prefs::/api/prefs.json')).toEqual({theme: 'kept'});
      expect(adapterModes).toContain(3);
      // The bundle's shell assets are kept for the cold-start worker.
      expect(
        (win['_aether_shell_assets'] as {sandbox_runner_js?: string})
          ?.sandbox_runner_js,
      ).toBe(runner);
      // The hydrated entry keeps its seeds for later page loads.
      const manifest = win['_aether_template_manifest'] as Record<
        string,
        {seed_resources?: unknown[]}
      >;
      expect(manifest['/jsx/warm_a'].seed_resources?.length).toBe(3);
    } finally {
      g.window = savedWin;
      g.navigator = savedNav;
      g.fetch = savedFetch;
    }
  });

  it('stores a detached copy of the server state, without client-owned keys', () => {
    const g = globalThis as Record<string, unknown>;
    const savedWin = g.window;
    try {
      g.window = dom.window;
      const live: Record<string, unknown> = {
        count: 1,
        items: [{id: 'a'}],
        'storage.token': 'secret',
        'session.draft': 'x',
        'sys.online': true,
        diagnostics: [{code: 'W1'}],
      };
      saveRouteToOfflineCache(
        '/jsx/snapshot',
        {
          route: '/jsx/snapshot',
          html_content: '<main id="ae-root"></main>',
          dynamic_state: live,
          offline_mode: 'lazy',
        },
        'lazy',
      );
      // Later (ephemeral) writes to live state never reach the stored copy.
      live['count'] = 99;
      (live['items'] as Array<{id: string}>).push({id: 'b'});
      const manifest = (dom.window as Record<string, unknown>)[
        '_aether_template_manifest'
      ] as Record<string, {dynamic_state?: unknown}>;
      expect(manifest['/jsx/snapshot'].dynamic_state).toEqual({
        count: 1,
        items: [{id: 'a'}],
      });
    } finally {
      g.window = savedWin;
    }
  });

  it('builds one worker URL from the notifications and offline config tags', () => {
    const doc = dom.window.document as Document;
    const addJsonTag = (id: string, json: string) => {
      const el = doc.createElement('script');
      el.id = id;
      el.type = 'application/json';
      el.textContent = json;
      doc.body.appendChild(el);
    };
    expect(serviceWorkerScriptUrl()).toBe('/_aether/sw.js');
    addJsonTag('__AE_OFFLINE_CONFIG__', '{"service_worker":true,"pwa":false}');
    expect(serviceWorkerScriptUrl()).toBe('/_aether/sw.js?offline=1');
    addJsonTag('__AE_NOTIFICATIONS__', '{"foreground":"action"}');
    expect(serviceWorkerScriptUrl()).toBe('/_aether/sw.js?fg=action&offline=1');
    // What the notifications plugin asks for matches what the offline one does.
    expect(serviceWorkerScriptUrl({foregroundAction: true})).toBe(
      serviceWorkerScriptUrl({offline: true}),
    );
  });

  it('lists shell assets, eager routes and this document for the offline worker', () => {
    const g = globalThis as Record<string, unknown>;
    const savedWin = g.window;
    try {
      g.window = dom.window;
      const doc = dom.window.document as Document;
      doc.head.innerHTML =
        '<link rel="stylesheet" href="/_aether/styles/aether.805dc77a.css">' +
        '<link rel="modulepreload" href="/_aether/scripts/plugins/spa.1234abcd.js">' +
        '<link rel="icon" href="/favicon.svg">' +
        '<link rel="stylesheet" href="https://www.gstatic.com/x.css">';
      doc.body.innerHTML =
        '<script type="module" src="/_aether/scripts/aether.0badf00d.js"></script>';
      (dom.window as Record<string, unknown>)['_aether_shell_assets'] = {
        runtime_js: '/_aether/scripts/aether.0badf00d.js',
        global_css: '/_aether/styles/aether.805dc77a.css',
        sandbox_runner_js: '/_aether/scripts/sandbox_runner.cccc3333.js',
        plugins: ['/_aether/scripts/plugins/offline.1111aaaa.js'],
        icons: ['/favicon.svg', '/site.webmanifest'],
      };
      const lists = offlineWorkerSyncLists({
        '/jsx/14_offline': {
          route: '/jsx/14_offline',
          html_content: '<main id="ae-root"></main>',
          offline_mode: 'eager',
          route_script_url:
            '/_aether/scripts/routes/jsx/14_offline.11223344.js',
        },
        '/jsx/ref': {
          route: '/jsx/ref',
          html: '/jsx/ref',
          offline_mode: 'eager',
          route_script: '/_aether/scripts/routes/jsx/ref.55667788.js',
          sandbox_script: '/_aether/scripts/routes/jsx/ref.55667788.sandbox.js',
        },
        '/jsx/visited': {
          route: '/jsx/visited',
          html_content: '<main id="ae-root"></main>',
          offline_mode: 'lazy',
          route_script_url: '/_aether/scripts/routes/jsx/visited.99999999.js',
        },
      });
      expect(lists.pages.sort()).toEqual(['/', '/jsx/14_offline', '/jsx/ref']);
      for (const asset of [
        '/_aether/scripts/aether.0badf00d.js',
        '/_aether/styles/aether.805dc77a.css',
        '/_aether/scripts/plugins/spa.1234abcd.js',
        '/_aether/scripts/routes/jsx/14_offline.11223344.js',
        '/_aether/scripts/routes/jsx/ref.55667788.sandbox.js',
        '/site.webmanifest',
      ]) {
        expect(lists.assets).withContext(asset).toContain(asset);
      }
      expect(lists.assets).not.toContain(
        '/_aether/scripts/routes/jsx/visited.99999999.js',
      );
      expect(lists.assets.some((a) => a.includes('gstatic'))).toBe(false);
      expect(new Set(lists.assets).size).toBe(lists.assets.length);
    } finally {
      g.window = savedWin;
    }
  });
});

describe('resource storage adapters', () => {
  it('map PersistStorageMode numbers and JSX spellings to storage', () => {
    expect(getStorageAdapter(0)).toBeNull();
    expect(getStorageAdapter(1)).withContext('memory').toBeNull();
    expect(getStorageAdapter(undefined)).toBeNull();
    for (const mode of [2, 'localStorage', 'kv', 3, 'indexedDB', 'db']) {
      expect(getStorageAdapter(mode)).withContext(String(mode)).not.toBeNull();
    }
  });
});

describe('per-route derived state', () => {
  // Route scripts run once per document and publish their `__ae_derive` on
  // the shared helpers. `runRouteScripts` makes the helpers hold the active
  // route's derive function only, and re-derives.
  const A = ROUTE_SCRIPTS_URL_PREFIX + 'a.1111.js';
  const B = ROUTE_SCRIPTS_URL_PREFIX + 'b.2222.js';

  it("runs only the active route's derive function", async () => {
    const g = globalThis as {window?: unknown};
    const savedWin = g.window;
    const deriveA = () => {};
    const runDerive = jasmine.createSpy('_runDerive');
    const sandbox: any = {derives: true, currentRoute: 'x'};
    const win: any = {
      Aether: {helpers: {}, _runDerive: runDerive, sandbox},
      // Both scripts already ran, so nothing is imported here.
      __ae_executed_route_scripts: new Set([A, B]),
      __ae_route_derives: new Map<string, unknown>([
        [A, deriveA],
        [B, undefined],
      ]),
    };
    try {
      g.window = win;
      expect(isRouteScriptUrl(A)).toBe(true);
      await runRouteScripts({route_script_url: A} as any);
      expect(win.Aether.helpers.__ae_derive).toBe(deriveA);
      expect(runDerive).toHaveBeenCalledTimes(1);
      // No sandbox script on this route: nothing is forwarded to the frame.
      expect(sandbox.derives).toBe(false);
      expect(sandbox.currentRoute).toBeNull();

      await runRouteScripts({route_script_url: B} as any);
      expect('__ae_derive' in win.Aether.helpers).toBe(false);

      await runRouteScripts({route_script_url: A} as any);
      expect(win.Aether.helpers.__ae_derive).toBe(deriveA);

      await runRouteScripts({} as any);
      expect('__ae_derive' in win.Aether.helpers).toBe(false);
    } finally {
      g.window = savedWin;
    }
  });

  it('counts the route scripts in flight until the route is active', async () => {
    // A lazy plugin chunk hydrates the page before the route script runs;
    // `routeScriptsInFlight` tells it a missing helper is still loading.
    const g = globalThis as {window?: unknown};
    const savedWin = g.window;
    const seen: number[] = [];
    const win: any = {
      Aether: {
        helpers: {},
        _runDerive: () => seen.push(win.Aether.routeScriptsInFlight),
      },
      __ae_executed_route_scripts: new Set([A]),
      __ae_route_derives: new Map<string, unknown>([[A, undefined]]),
    };
    try {
      g.window = win;
      await runRouteScripts({route_script_url: A} as any);
      expect(seen).toEqual([1]);
      expect(win.Aether.routeScriptsInFlight).toBe(0);
      // A failing derive still settles the count.
      win.Aether._runDerive = () => {
        throw new Error('derive failed');
      };
      await expectAsync(
        runRouteScripts({route_script_url: A} as any),
      ).toBeRejected();
      expect(win.Aether.routeScriptsInFlight).toBe(0);
    } finally {
      g.window = savedWin;
    }
  });

  it("registers the active route's entity bindings again on every visit", async () => {
    // A route script publishes `__ae_entity_bindings` once per document, and
    // every navigation clears the previous route's (spa.ts). A revisited
    // route used to stay without its `entities.<name>` keys.
    const g = globalThis as {window?: unknown};
    const savedWin = g.window;
    const bindingA = {
      stateKey: 'entities.product',
      entityType: 'product',
      idExpr: 'e_1',
    };
    const register = jasmine.createSpy('registerEntityBindings');
    const win: any = {
      Aether: {helpers: {}, registerEntityBindings: register},
      __ae_executed_route_scripts: new Set([A, B]),
      __ae_route_entity_bindings: new Map<string, unknown[]>([
        [A, [bindingA]],
        [B, []],
      ]),
      __ae_entity_bindings: [],
    };
    try {
      g.window = win;
      await runRouteScripts({route_script_url: A} as any);
      expect(win.__ae_entity_bindings).toEqual([bindingA]);
      expect(register).toHaveBeenCalledWith([bindingA]);

      await runRouteScripts({route_script_url: B} as any);
      expect(win.__ae_entity_bindings).toEqual([]);
      expect(register).toHaveBeenCalledWith([]);

      // Back on A: its bindings come back although its script does not run.
      await runRouteScripts({route_script_url: A} as any);
      expect(win.__ae_entity_bindings).toEqual([bindingA]);
      expect(register.calls.mostRecent().args[0]).toEqual([bindingA]);
      // The cache holds a copy: a registration cannot change what A gets.
      win.__ae_entity_bindings.push({
        stateKey: 'x',
        entityType: 'y',
        idExpr: 'z',
      });
      await runRouteScripts({route_script_url: A} as any);
      expect(win.__ae_entity_bindings).toEqual([bindingA]);
    } finally {
      g.window = savedWin;
    }
  });
});

describe('per-route helper isolation and modulepreload', () => {
  it('preloads route modules without executing them and isolates Aether.helpers across /studio -> /ingest -> /studio', async () => {
    const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'ae_route_helpers_'));
    const routesDir = path.join(tmpRoot, '_aether', 'scripts', 'routes');
    fs.mkdirSync(routesDir, {recursive: true});

    const studioUrl = `${tmpRoot}${ROUTE_SCRIPTS_URL_PREFIX}studio.1111.js`;
    const ingestUrl = `${tmpRoot}${ROUTE_SCRIPTS_URL_PREFIX}ingest.2222.js`;

    // Landing script ran inline; if `runRouteScripts` ever re-imported it by URL,
    // this counter would increment.
    fs.writeFileSync(
      studioUrl,
      [
        '(function(g) {',
        '  g.__studioUrlImportCount = (g.__studioUrlImportCount || 0) + 1;',
        '})(globalThis);',
      ].join('\n'),
    );
    // Navigated route script: ES modules evaluate at most once per URL.
    fs.writeFileSync(
      ingestUrl,
      [
        '(function(g) {',
        '  const w = g.window || g;',
        '  w.__ingestEvalCount = (w.__ingestEvalCount || 0) + 1;',
        '  const h = w.Aether.helpers;',
        '  h.__ae_canvas_draw_1 = function ingestCanvas() { return "ingest-canvas"; };',
        '  h.drawBlueprint = function ingestBlueprint() { return "ingest-bp"; };',
        '  h.__ae_mount_1 = function ingestMount() { return "ingest-mount"; };',
        '  h.__ae_derive = function ingestDerive() { w.__activeDeriveTag = "ingest"; };',
        '})(globalThis);',
      ].join('\n'),
    );

    interface FakeLink {
      rel: string;
      href: string;
      getAttribute(attr: string): string | null;
    }

    const headLinks: FakeLink[] = [];
    const fakeDoc = {
      head: {
        querySelectorAll(selector: string): FakeLink[] {
          return selector === 'link[rel="modulepreload"]'
            ? headLinks.filter((l) => l.rel === 'modulepreload')
            : [];
        },
        appendChild(link: FakeLink): FakeLink {
          headLinks.push(link);
          return link;
        },
      },
      createElement(tag: string): FakeLink {
        const link: FakeLink = {
          rel: '',
          href: '',
          getAttribute(attr: string) {
            if (attr === 'href') return link.href;
            if (attr === 'rel') return link.rel;
            return null;
          },
        };
        expect(tag).toBe('link');
        return link;
      },
      querySelector(selector: string) {
        if (selector === `script[${ATTR_ROUTE_SCRIPT}]`) {
          return {
            getAttribute(attr: string) {
              return attr === ATTR_ROUTE_SCRIPT ? studioUrl : null;
            },
          };
        }
        return null;
      },
    } as unknown as Document;

    const g = globalThis as {
      window?: unknown;
      document?: unknown;
      __studioUrlImportCount?: number;
    };
    const savedWin = g.window;
    const savedDoc = g.document;
    const hostHelper = () => 'host';
    const studioCanvas = () => 'studio-canvas';
    const studioBlueprint = () => 'studio-bp';
    const studioMount = () => 'studio-mount';

    interface TestHelperMap {
      hostHelper?: () => string;
      __ae_canvas_draw_1?: () => string;
      drawBlueprint?: () => string;
      __ae_mount_1?: () => string;
      __ae_derive?: () => void;
    }

    interface TestRouteWindow {
      origin: string;
      location: {origin: string; pathname: string};
      document: Document;
      __ingestEvalCount?: number;
      __activeDeriveTag?: string;
      Aether: {
        sys: {basePath: string};
        helpers: TestHelperMap;
        _runDerive: () => void;
      };
    }

    const studioDerive = () => {
      win.__activeDeriveTag = 'studio';
    };

    const win: TestRouteWindow = {
      origin: 'https://example.test',
      location: {
        origin: 'https://example.test',
        pathname: `${tmpRoot}/studio`,
      },
      document: fakeDoc,
      Aether: {
        sys: {basePath: tmpRoot},
        helpers: {
          hostHelper,
          __ae_canvas_draw_1: studioCanvas,
          drawBlueprint: studioBlueprint,
          __ae_mount_1: studioMount,
          __ae_derive: studioDerive,
        },
        _runDerive: () => {
          win.Aether.helpers.__ae_derive?.();
        },
      },
    };

    const payloadFor = (url: string): AetherLayoutPayload => ({
      route: '/test',
      html_content: '',
      route_script_url: url,
    });

    try {
      g.window = win;
      g.document = fakeDoc;

      // 1. Header-time Link: rel=modulepreload arrives for `/ingest?format=spa`:
      // appends one <link rel="modulepreload">, does NOT evaluate ingestUrl,
      // and leaves studio's helpers untouched before `adoptLandingDerive`.
      preloadRouteScript(ingestUrl);
      preloadRouteScript(ingestUrl);
      expect(headLinks.length).toBe(1);
      expect(headLinks[0].getAttribute('href')).toBe(ingestUrl);
      expect(isRouteScriptExecuted(ingestUrl)).toBe(false);
      expect(win.__ingestEvalCount).toBeUndefined();
      expect(win.Aether.helpers.__ae_derive).toBe(studioDerive);

      // Opaque origins skip modulepreload injection cleanly.
      win.origin = 'null';
      preloadRouteScript(`${tmpRoot}${ROUTE_SCRIPTS_URL_PREFIX}other.3333.js`);
      expect(headLinks.length).toBe(1);
      win.origin = 'https://example.test';

      // 2. Navigate `/studio -> /ingest`: adopts landing studio helpers, imports
      // ingestUrl once, and activates ingest's __ae_derive & helpers without
      // deleting __ae_derive into undefined.
      adoptLandingDerive(win);
      expect(isRouteScriptExecuted(studioUrl)).toBe(true);

      await runRouteScripts(payloadFor(ingestUrl));
      expect(isRouteScriptExecuted(ingestUrl)).toBe(true);
      expect(win.__ingestEvalCount).toBe(1);
      expect(win.__activeDeriveTag).toBe('ingest');
      expect(typeof win.Aether.helpers.__ae_derive).toBe('function');
      expect(win.Aether.helpers.__ae_canvas_draw_1?.()).toBe('ingest-canvas');
      expect(win.Aether.helpers.drawBlueprint?.()).toBe('ingest-bp');
      expect(win.Aether.helpers.__ae_mount_1?.()).toBe('ingest-mount');
      expect(win.Aether.helpers.hostHelper).toBe(hostHelper);

      // 3. Navigate `/ingest -> /studio`: restores studio's derive, canvas draw,
      // mount, and same-named helper without re-importing studioUrl.
      preloadRouteScript(studioUrl);
      await runRouteScripts(payloadFor(studioUrl));
      expect(g.__studioUrlImportCount).toBeUndefined();
      expect(win.__activeDeriveTag).toBe('studio');
      expect(win.Aether.helpers.__ae_derive).toBe(studioDerive);
      expect(win.Aether.helpers.__ae_canvas_draw_1).toBe(studioCanvas);
      expect(win.Aether.helpers.drawBlueprint).toBe(studioBlueprint);
      expect(win.Aether.helpers.__ae_mount_1).toBe(studioMount);
      expect(win.Aether.helpers.hostHelper).toBe(hostHelper);

      // 4. Navigate `/studio -> /ingest` again: ES module does not re-evaluate,
      // yet ingest's derive and helpers are restored from the per-route snapshot.
      await runRouteScripts(payloadFor(ingestUrl));
      expect(win.__ingestEvalCount).toBe(1);
      expect(win.__activeDeriveTag).toBe('ingest');
      expect(win.Aether.helpers.__ae_canvas_draw_1?.()).toBe('ingest-canvas');
      expect(win.Aether.helpers.drawBlueprint?.()).toBe('ingest-bp');
      expect(win.Aether.helpers.__ae_mount_1?.()).toBe('ingest-mount');
      expect(win.Aether.helpers.hostHelper).toBe(hostHelper);
    } finally {
      g.window = savedWin;
      g.document = savedDoc;
      delete g.__studioUrlImportCount;
      fs.rmSync(tmpRoot, {recursive: true, force: true});
    }
  });
});

describeDom('classic head plugin scripts under url_style="html"', () => {
  it('collects only same-base classic plugin scripts from <head> and loads them on untrusted routes', async () => {
    const {JSDOM} = require('jsdom');
    const dom = new JSDOM(
      '<!DOCTYPE html><html><head><script src="/apps/demo/_aether/scripts/plugins/already.1111.js" defer></script></head><body></body></html>',
      {url: 'https://aether.example/apps/demo/jsx/05.html'},
    );
    const g = globalThis as any;
    const saved = {
      window: g.window,
      document: g.document,
      DOMParser: g.DOMParser,
      location: g.location,
    };
    const appended: string[] = [];
    try {
      dom.window.Aether = {
        sys: {basePath: '/apps/demo', urlStyle: 'html'},
        helpers: {},
        routeScriptsInFlight: 0,
      };
      g.window = dom.window;
      g.document = dom.window.document;
      g.DOMParser = dom.window.DOMParser;
      g.location = dom.window.location;

      expect(pluginScriptsUrlPrefix()).toBe(
        `/apps/demo${PLUGIN_SCRIPTS_URL_PREFIX}`,
      );
      expect(
        isPluginScriptUrl('/apps/demo/_aether/scripts/plugins/gestures.aaa.js'),
      ).toBeTrue();
      expect(
        isPluginScriptUrl('/_aether/scripts/plugins/gestures.aaa.js'),
      ).toBeFalse();
      expect(
        isPluginScriptUrl(
          '/apps/demo/_aether/scripts/plugins/../routes/evil.js',
        ),
      ).toBeFalse();
      expect(
        isPluginScriptUrl('/apps/demo/_aether/scripts/plugins/x.js?q=1'),
      ).toBeFalse();

      const html = `<!DOCTYPE html><html><head>
        <link rel="modulepreload" href="/apps/demo/_aether/scripts/plugins/react_bridge.9999.js">
        <script src="/apps/demo/_aether/scripts/plugins/gestures.aaaa.js" defer></script>
        <script src="/apps/demo/_aether/scripts/plugins/already.1111.js" defer></script>
        <script type="module" src="/apps/demo/_aether/scripts/plugins/esm.bbbb.js"></script>
        <script src="/apps/demo/_aether/scripts/routes/r.cccc.js" defer></script>
        <script src="/apps/demo/other.js" defer></script>
        <script src="https://evil.example/_aether/scripts/plugins/bad.js" defer></script>
      </head><body>
        <main id="ae-root" ae-trusted="false"></main>
        <script src="/apps/demo/native_views/Foo/companion.js"></script>
      </body></html>`;

      const payload = routeDocumentToPayload(
        html,
        fakeResponse({'X-Aether-Trust': '0'}),
        '/jsx/06',
      );
      expect(payload.is_trusted).toBeFalse();
      expect(payload.plugin_urls).toEqual([
        '/apps/demo/_aether/scripts/plugins/react_bridge.9999.js',
      ]);
      expect(payload.plugin_script_urls).toEqual([
        '/apps/demo/_aether/scripts/plugins/gestures.aaaa.js',
        '/apps/demo/_aether/scripts/plugins/already.1111.js',
      ]);
      expect(payload.script_urls).toEqual([
        '/apps/demo/native_views/Foo/companion.js',
      ]);

      const origAppend = dom.window.document.head.appendChild.bind(
        dom.window.document.head,
      );
      dom.window.document.head.appendChild = (node: any) => {
        if (node?.tagName === 'SCRIPT') {
          appended.push(String(node.getAttribute('src') || node.src));
          Promise.resolve().then(() => node.onload?.());
        }
        return origAppend(node);
      };

      await runRouteScripts({
        ...payload,
        plugin_urls: [],
        plugin_script_urls: [
          '/apps/demo/_aether/scripts/plugins/gestures.aaaa.js',
          '/apps/demo/_aether/scripts/plugins/already.1111.js',
          '/apps/demo/native_views/Foo/companion.js',
        ],
      });
      // Already-present `<script defer>` and non-plugin URLs are skipped;
      // the classic plugin script loads even though `is_trusted` is false.
      expect(appended).toEqual([
        '/apps/demo/_aether/scripts/plugins/gestures.aaaa.js',
      ]);

      // Subsequent calls dedupe the already-loaded script.
      await ensureScriptLoaded(
        '/apps/demo/_aether/scripts/plugins/gestures.aaaa.js',
      );
      expect(appended.length).toBe(1);
    } finally {
      g.window = saved.window;
      g.document = saved.document;
      g.DOMParser = saved.DOMParser;
      g.location = saved.location;
      dom.window.close();
    }
  });
});
