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

import {applyAttrSpec} from '../../src/attr_spec';
import {serviceWorkerScope} from '../../src/app_base';
import {
  activeAppLocale,
  appAssetUrl,
  appBasePath,
  localizeHref,
  localizedPath,
  resolveBasePathTarget,
  resolveBoundUrl,
  splitLocalePrefix,
  stripAppBase,
} from '../../src/plugins/common';
import {useEntitySet} from '../../src/plugins/entities';
import {createAetherI18n} from '../../src/plugins/i18n';
import {resourceFetchUrl} from '../../src/plugins/rpc';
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

  const LOCALES = {
    locales: ['en', 'es', 'ja'],
    default: 'en',
    prefix_default: false,
  };

  it('puts locale prefixes after a static host base path', () => {
    page('https://aetherux.example/apps/site/es/docs/why.html', {
      basePath: '/apps/site',
      urlStyle: 'html',
      localePrefix: LOCALES,
    });
    expect(splitLocalePrefix('/apps/site/es/docs/why.html')).toEqual([
      'es',
      '/apps/site/docs/why.html',
    ]);
    expect(splitLocalePrefix('/apps/site/es/')).toEqual(['es', '/apps/site/']);
    expect(splitLocalePrefix('/apps/site/docs.html')).toEqual([
      null,
      '/apps/site/docs.html',
    ]);
    // A route named like the base's first segment is not a locale.
    expect(splitLocalePrefix('/apps/site/_aether/scripts/a.js')).toEqual([
      null,
      '/apps/site/_aether/scripts/a.js',
    ]);
    expect(localizedPath('/apps/site/docs.html', 'ja')).toBe(
      '/apps/site/ja/docs.html',
    );
    expect(localizedPath('/apps/site/', 'ja')).toBe('/apps/site/ja/');
    expect(localizedPath('/apps/site', 'ja')).toBe('/apps/site/ja');
    expect(localizedPath('/apps/site/docs.html', 'en')).toBe(
      '/apps/site/docs.html',
    );
    expect(stripAppBase('/apps/site/jsx/a.html')).toBe('/jsx/a.html');
    expect(stripAppBase('/apps/site')).toBe('/');
    expect(stripAppBase('/elsewhere')).toBe('/elsewhere');
  });

  it('keeps the page locale on SPA links under a static host base path', () => {
    page('https://aetherux.example/apps/site/es/docs/why.html', {
      basePath: '/apps/site',
      urlStyle: 'html',
      localePrefix: LOCALES,
    });
    const nav = (target: string) => localizeHref(resolveBasePathTarget(target));
    expect(nav('/docs/state')).toBe('/apps/site/es/docs/state.html');
    expect(nav('/docs/state#scopes')).toBe(
      '/apps/site/es/docs/state.html#scopes',
    );
    // Already localized, framework files, and the English-only tutorial.
    expect(nav('/apps/site/ja/docs.html')).toBe('/apps/site/ja/docs.html');
    expect(localizeHref('/apps/site/_aether/scripts/a.js')).toBe(
      '/apps/site/_aether/scripts/a.js',
    );
    expect(nav('/jsx/01_layout_fundamentals')).toBe(
      '/apps/site/jsx/01_layout_fundamentals.html',
    );
    expect(nav('/')).toBe('/apps/site/index.html');
    expect(nav('/jsx/17_i18n')).toBe('/apps/site/es/jsx/17_i18n.html');
    expect(activeAppLocale('/apps/site/ja/docs.html')).toBe('ja');
    expect(activeAppLocale('/apps/site/jsx/01_layout_fundamentals.html')).toBe(
      '',
    );
  });

  it('keeps the legacy /_aether and root locale prefixes', () => {
    page('https://aetherux.example/_aether/es/docs', {
      basePath: '/_aether',
      localePrefix: LOCALES,
    });
    expect(splitLocalePrefix('/_aether/es/docs')).toEqual([
      'es',
      '/_aether/docs',
    ]);
    expect(localizedPath('/_aether/', 'es')).toBe('/_aether/es');
    expect(localizedPath('/_aether/docs', 'es')).toBe('/_aether/es/docs');
    expect(localizeHref('/_aether/docs/state')).toBe('/_aether/es/docs/state');
    expect(localizeHref('/_aether/api/v1/x')).toBe('/_aether/api/v1/x');
    expect(localizeHref('/_aether/jsx/01_layout')).toBe(
      '/_aether/jsx/01_layout',
    );
    page('https://aetherux.example/es/docs', {localePrefix: LOCALES});
    expect(splitLocalePrefix('/es')).toEqual(['es', '/']);
    expect(localizedPath('/', 'ja')).toBe('/ja');
    expect(localizeHref('/pricing')).toBe('/es/pricing');
    expect(localizeHref('/index')).toBe('/index');
  });

  it('switches the address bar locale under a static host base path', async () => {
    page('https://aetherux.example/apps/site/es/docs/why.html?lang=es#top', {
      basePath: '/apps/site',
      urlStyle: 'html',
      localePrefix: LOCALES,
    });
    const win = (globalThis as unknown as {window: any}).window;
    const revalidate = jasmine.createSpy('revalidate').and.resolveTo();
    win.Aether.revalidate = revalidate;
    const i18n = createAetherI18n();
    await i18n.changeLanguage('ja');
    expect(win.location.pathname).toBe('/apps/site/ja/docs/why.html');
    expect(win.location.search).toBe('');
    expect(win.location.hash).toBe('#top');
    await i18n.changeLanguage('en');
    expect(win.location.pathname).toBe('/apps/site/docs/why.html');
    expect(revalidate).toHaveBeenCalledTimes(2);
  });

  it('fetches resources and binds URLs under a static host base path', () => {
    page('https://aetherux.example/apps/site/jsx/16_entities.html', {
      basePath: '/apps/site',
      urlStyle: 'html',
    });
    expect(resourceFetchUrl('/resources/initial_feed.json')).toBe(
      '/apps/site/resources/initial_feed.json',
    );
    expect(resourceFetchUrl('/es/docs/search_index.json')).toBe(
      '/apps/site/es/docs/search_index.json',
    );
    expect(resourceFetchUrl('/apps/site/resources/a.json?pageSize=2')).toBe(
      '/apps/site/resources/a.json?pageSize=2',
    );
    expect(resourceFetchUrl('/_aether/api/v1/subscribe')).toBe(
      '/_aether/api/v1/subscribe',
    );
    expect(resourceFetchUrl('https://api.example/feed.json')).toBe(
      'https://api.example/feed.json',
    );
    expect(resolveBoundUrl('src', '/images/logo_white.svg')).toBe(
      '/apps/site/images/logo_white.svg',
    );
    expect(resolveBoundUrl('poster', '/images/p.png')).toBe(
      '/apps/site/images/p.png',
    );
    expect(resolveBoundUrl('href', '/docs/state')).toBe(
      '/apps/site/docs/state.html',
    );
    expect(resolveBoundUrl('href', '/images/big.png')).toBe(
      '/apps/site/images/big.png',
    );
    expect(resolveBoundUrl('href', '#top')).toBe('#top');
    expect(resolveBoundUrl('src', 'https://cdn.example/a.png')).toBe(
      'https://cdn.example/a.png',
    );
    expect(resolveBoundUrl('ae-to', '/docs')).toBe('/docs');
    expect(resolveBoundUrl('action', '/resources/a.json')).toBe(
      '/resources/a.json',
    );

    const doc = (globalThis as unknown as {document: Document}).document;
    const img = doc.createElement('img');
    applyAttrSpec(img, 'src', '/images/logo_white.svg', {
      resolveUrl: resolveBoundUrl,
    });
    expect(img.getAttribute('src')).toBe('/apps/site/images/logo_white.svg');
    // Without a resolver (no common plugin) the value is written as it is,
    // and the URL policy still applies first.
    applyAttrSpec(img, 'src', '/images/logo_black.svg');
    expect(img.getAttribute('src')).toBe('/images/logo_black.svg');
    applyAttrSpec(img, 'src', 'javascript:alert(1)', {
      resolveUrl: resolveBoundUrl,
    });
    expect(img.getAttribute('src')).not.toContain('javascript:');
  });

  it('leaves resource and bound URLs of a root app unchanged', () => {
    page('https://app.example/jsx/16_entities', {});
    expect(resourceFetchUrl('/resources/initial_feed.json')).toBe(
      '/resources/initial_feed.json',
    );
    expect(resolveBoundUrl('src', '/images/logo.svg')).toBe('/images/logo.svg');
    expect(resolveBoundUrl('href', '/docs')).toBe('/docs');
  });

  it('resolves useEntitySet fetchUrl under base_path while leaving /_aether/api untouched', async () => {
    page('https://aether.example/apps/demo/jsx/16.html', {
      basePath: '/apps/demo',
      urlStyle: 'html',
    });
    const fetched: string[] = [];
    (globalThis as any).window.Aether.isCurrentRouteTrusted = () => true;
    (globalThis as any).window.Aether.fetch = async (u: string) => {
      fetched.push(u);
      return {ok: true, status: 200, json: async () => []};
    };
    const [, setRes] = useEntitySet('base_path_res_test', {
      fetchUrl: '/resources/initial_feed.json',
      entityType: 'product',
    });
    setRes.refetch();
    const [, setApi] = useEntitySet('base_path_api_test', {
      fetchUrl: '/_aether/api/items',
      entityType: 'product',
    });
    setApi.refetch();
    await Promise.resolve();
    await Promise.resolve();
    expect(fetched).toContain('/apps/demo/resources/initial_feed.json');
    expect(fetched).toContain('/_aether/api/items');
    expect(fetched).not.toContain('/resources/initial_feed.json');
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
