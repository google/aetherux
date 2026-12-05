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

// Route <-> URL resolution (src/route_url.ts) against
// tools/testing/testdata/route_url_vectors.json -- the table
// aether_common::route_url (bundler, native client core) walks too -- and the
// runtime's navigation URLs under `sys.base_path` / `sys.url_style`.

import {serviceWorkerScope} from '../../src/app_base';
import {
  appAssetUrl,
  appBasePath,
  resolveBasePathTarget,
} from '../../src/plugins/common';
import {
  isRouteScriptUrl,
  routeDocumentUrl,
  routeScriptsUrlPrefix,
} from '../../src/plugins/route_document';
import {
  assetUrl,
  displayUrl,
  parseUrlStyle,
  routeFileStem,
  routeUrl,
  urlRoute,
  type RouteFormat,
} from '../../src/route_url';
import {appPathOf, workerBasePath} from '../../src/sw_offline';
import {serviceWorkerScriptUrl} from '../../src/sw_url';
import {describeDom, readTestdataJson} from '../harness';

interface Vectors {
  route_url: Array<{
    route: string;
    base_path: string;
    format: RouteFormat;
    expected: string;
  }>;
  display_url: Array<{
    route: string;
    base_path: string;
    url_style: string;
    expected: string;
  }>;
  url_route: Array<{url: string; base_path: string; expected: string}>;
  asset_url: Array<{path: string; base_path: string; expected: string}>;
  route_file_stem: Array<{route: string; expected: string}>;
}

const vectors = readTestdataJson<Vectors>('route_url_vectors.json');

describe('route URL vectors (shared with aether_common::route_url)', () => {
  it('carries the table', () => {
    expect(vectors.route_url.length).toBeGreaterThanOrEqual(30);
    expect(vectors.display_url.length).toBeGreaterThanOrEqual(10);
  });

  for (const c of vectors.route_url) {
    it(`route_url ${JSON.stringify(c.route)} under ${JSON.stringify(c.base_path)} as ${c.format}`, () => {
      const got = routeUrl(c.route, c.base_path, c.format);
      expect(got).toBe(c.expected);
      expect(routeUrl(got, c.base_path, c.format)).toBe(got);
    });
  }
  for (const c of vectors.display_url) {
    it(`display_url ${JSON.stringify(c.route)} under ${JSON.stringify(c.base_path)} (${c.url_style || 'clean'})`, () => {
      const style = parseUrlStyle(c.url_style);
      const got = displayUrl(c.route, c.base_path, style);
      expect(got).toBe(c.expected);
      expect(displayUrl(got, c.base_path, style)).toBe(got);
    });
  }
  for (const c of vectors.url_route) {
    it(`url_route ${JSON.stringify(c.url)} under ${JSON.stringify(c.base_path)}`, () => {
      expect(urlRoute(c.url, c.base_path)).toBe(c.expected);
    });
  }
  for (const c of vectors.asset_url) {
    it(`asset_url ${JSON.stringify(c.path)} under ${JSON.stringify(c.base_path)}`, () => {
      const got = assetUrl(c.path, c.base_path);
      expect(got).toBe(c.expected);
      expect(assetUrl(got, c.base_path)).toBe(got);
    });
  }
  for (const c of vectors.route_file_stem) {
    it(`route_file_stem ${JSON.stringify(c.route)}`, () => {
      expect(routeFileStem(c.route)).toBe(c.expected);
    });
  }
});

describeDom('navigation URLs under sys.base_path / sys.url_style', () => {
  interface DomGlobals {
    window?: unknown;
    document?: unknown;
    CSS?: unknown;
  }
  let saved: DomGlobals;

  function page(url: string, sys: Record<string, unknown> | undefined): void {
    const {JSDOM} = require('jsdom');
    const dom = new JSDOM('<!DOCTYPE html><html><body></body></html>', {url});
    const g = globalThis as unknown as DomGlobals;
    g.window = dom.window;
    g.document = dom.window.document;
    g.CSS = {escape: (s: string) => s};
    dom.window.Aether = sys === undefined ? {} : {sys};
  }

  beforeEach(() => {
    const g = globalThis as unknown as DomGlobals;
    saved = {window: g.window, document: g.document, CSS: g.CSS};
  });
  afterEach(() => {
    const g = globalThis as unknown as DomGlobals;
    g.window = saved.window;
    g.document = saved.document;
    g.CSS = saved.CSS;
  });

  it('links a static sub-path host as <base>/<route>.html', () => {
    page('https://cdn.example/apps/site/index.html', {
      basePath: '/apps/site',
      urlStyle: 'html',
    });
    expect(appBasePath()).toBe('/apps/site');
    expect(resolveBasePathTarget('/studio')).toBe('/apps/site/studio.html');
    // Idempotent: a link the bundler already resolved is left as it is.
    expect(resolveBasePathTarget('/apps/site/studio.html')).toBe(
      '/apps/site/studio.html',
    );
    // A runtime-computed relative target resolves against the page's folder.
    expect(resolveBasePathTarget('gallery')).toBe('/apps/site/gallery.html');
    expect(resolveBasePathTarget('/')).toBe('/apps/site/index.html');
    expect(resolveBasePathTarget('#top')).toBe('#top');
    expect(resolveBasePathTarget('https://example.com/a')).toBe(
      'https://example.com/a',
    );
    expect(routeDocumentUrl('/apps/site/jsx/09_todomvc')).toBe(
      '/apps/site/jsx/09_todomvc.html',
    );
    expect(appAssetUrl('/_aether/styles/aether.abc.css')).toBe(
      '/apps/site/_aether/styles/aether.abc.css',
    );
    expect(
      isRouteScriptUrl('/apps/site/_aether/scripts/routes/studio.ab.js'),
    ).toBeTrue();
    expect(
      isRouteScriptUrl('/_aether/scripts/routes/studio.ab.js'),
    ).toBeFalse();
  });

  it('keeps clean URLs under a server base path', () => {
    page('https://app.example/site/studio', {basePath: '/site'});
    expect(resolveBasePathTarget('/gallery')).toBe('/site/gallery');
    expect(resolveBasePathTarget('/')).toBe('/site/index');
    expect(routeDocumentUrl('/site/gallery')).toBe('/site/gallery');
  });

  it('ignores the base path while the page is served outside it', () => {
    // AetherUX's server answers the app at the root as well as under `/_aether`.
    page('https://aetherux.example/jsx/00_overview_hub', {
      basePath: '/_aether',
    });
    expect(appBasePath()).toBe('');
    expect(resolveBasePathTarget('/studio')).toBe('/studio');
    expect(appAssetUrl('/_aether/styles/a.css')).toBe('/_aether/styles/a.css');
  });

  it('keeps the /_aether base for a page that predates sys.base_path', () => {
    page('https://aetherux.example/_aether/jsx/00_overview_hub', undefined);
    expect(resolveBasePathTarget('/jsx/01_layout')).toBe(
      '/_aether/jsx/01_layout',
    );
    expect(resolveBasePathTarget('/')).toBe('/_aether/index');
    expect(resolveBasePathTarget('/_aether/studio')).toBe('/_aether/studio');
    expect(routeScriptsUrlPrefix()).toBe('/_aether/scripts/routes/');
    expect(isRouteScriptUrl('/_aether/scripts/routes/docs.ab.js')).toBeTrue();
  });

  it('does not double-prefix route script URLs when base_path is /_aether', () => {
    page('https://aetherux.example/_aether/index', {basePath: '/_aether'});
    expect(appBasePath()).toBe('/_aether');
    expect(routeScriptsUrlPrefix()).toBe('/_aether/scripts/routes/');
    expect(
      isRouteScriptUrl('/_aether/scripts/routes/docs.b82464a6.js'),
    ).toBeTrue();
    expect(
      isRouteScriptUrl('/_aether/_aether/scripts/routes/docs.b82464a6.js'),
    ).toBeFalse();
  });

  it('leaves a root-hosted clean app unchanged', () => {
    page('https://app.example/studio', {});
    expect(resolveBasePathTarget('/gallery')).toBe('/gallery');
    expect(isRouteScriptUrl('/_aether/scripts/routes/studio.ab.js')).toBeTrue();
  });

  it('registers the service worker under the base path', () => {
    page('https://cdn.example/apps/site/index.html', {
      basePath: '/apps/site',
      urlStyle: 'html',
    });
    expect(serviceWorkerScope()).toBe('/apps/site/');
    expect(serviceWorkerScriptUrl({offline: true})).toBe(
      '/apps/site/_aether/sw.js?offline=1',
    );
  });

  it('keeps the root scope for a root app and the /_aether showcase', () => {
    page('https://app.example/studio', {});
    expect(serviceWorkerScope()).toBe('/');
    expect(serviceWorkerScriptUrl({})).toBe('/_aether/sw.js');
    page('https://aetherux.example/_aether/jsx/00_overview_hub', undefined);
    expect(serviceWorkerScope()).toBe('/');
    expect(serviceWorkerScriptUrl({})).toBe('/_aether/sw.js');
  });
});

describe('offline worker paths under a base path', () => {
  it('reads the base path from the worker URL', () => {
    expect(
      workerBasePath('https://h.example/site/_aether/sw.js?offline=1'),
    ).toBe('/site');
    expect(workerBasePath('https://h.example/_aether/sw.js')).toBe('');
    expect(workerBasePath('not a url')).toBe('');
  });

  it('matches paths relative to the base path', () => {
    expect(appPathOf('/site/_aether/scripts/a.js', '/site')).toBe(
      '/_aether/scripts/a.js',
    );
    expect(appPathOf('/site', '/site')).toBe('/');
    expect(appPathOf('/sitemap.xml', '/site')).toBeNull();
    expect(appPathOf('/_aether/scripts/a.js', '')).toBe(
      '/_aether/scripts/a.js',
    );
  });
});
