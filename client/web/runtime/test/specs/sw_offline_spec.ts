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

// The offline cold-start worker (src/sw_offline.ts) against an in-memory
// CacheStorage and network, and the page side that registers and feeds it
// (sw_url.ts, plugins/offline.ts; in route_document_spec.ts).

import {
  MAX_OFFLINE_ASSETS,
  OFFLINE_ASSETS_CACHE,
  OFFLINE_PAGES_CACHE,
  OfflineCache,
  OfflineCacheStorage,
  OfflineFetchEvent,
  OfflineFetchRequest,
  OfflineSwScope,
  installOfflineCaching,
  isImmutableAssetPath,
  isStudioPath,
  offlineCachingRequested,
  purgeOfflineCaches,
} from '../../src/sw_offline';

const ORIGIN = 'https://app.example';
const OFFLINE_PAGE =
  '<!DOCTYPE html><html><body><main id="ae-root">Feed</main>' +
  '<script id="__AE_OFFLINE_MODE__" type="application/json">"eager"</script>' +
  '<script type="module" src="/_aether/scripts/aether.0badf00d.js"></script>' +
  '</body></html>';
const PLAIN_PAGE =
  '<!DOCTYPE html><html><body><main id="ae-root">Account</main></body></html>';

function memoryCaches(): OfflineCacheStorage & {
  stores: Map<string, Map<string, Response>>;
} {
  const stores = new Map<string, Map<string, Response>>();
  const open = async (name: string): Promise<OfflineCache> => {
    let store = stores.get(name);
    if (!store) {
      store = new Map();
      stores.set(name, store);
    }
    const s = store;
    return {
      match: async (key) => s.get(key)?.clone(),
      put: async (key, res) => {
        s.delete(key);
        s.set(key, res.clone());
      },
      delete: async (key) => s.delete(key),
      keys: async () => [...s.keys()].map((url) => ({url})),
    };
  };
  return {
    stores,
    open,
    delete: async (name) => stores.delete(name),
  };
}

interface Net {
  online: boolean;
  routes: Map<string, () => Response>;
  requests: string[];
}

function html(body: string, headers: Record<string, string> = {}): Response {
  return new Response(body, {
    status: 200,
    headers: {'Content-Type': 'text/html; charset=utf-8', ...headers},
  });
}

function createWorker() {
  const caches = memoryCaches();
  const net: Net = {online: true, routes: new Map(), requests: []};
  const listeners = new Map<string, Array<(ev: unknown) => void>>();
  const sw: OfflineSwScope = {
    location: {href: `${ORIGIN}/_aether/sw.js?offline=1`, origin: ORIGIN},
    caches,
    fetch: async (input: OfflineFetchRequest | string) => {
      const url = typeof input === 'string' ? input : input.url;
      net.requests.push(url);
      if (!net.online) throw new TypeError('Failed to fetch');
      const make = net.routes.get(url);
      return make ? make() : new Response('missing', {status: 404});
    },
    addEventListener: (type: string, cb: (ev: never) => void) => {
      listeners.set(type, [
        ...(listeners.get(type) ?? []),
        cb as (ev: unknown) => void,
      ]);
    },
  };
  const worker = installOfflineCaching(sw);

  /** Dispatches a fetch; resolves with the response, or null when not handled. */
  async function dispatchFetch(
    url: string,
    mode = 'no-cors',
    method = 'GET',
  ): Promise<Response | null> {
    let responded: Promise<Response> | null = null;
    const pending: Array<Promise<unknown>> = [];
    const event: OfflineFetchEvent = {
      request: {url, method, mode},
      respondWith: (p) => {
        responded = p;
      },
      waitUntil: (p) => void pending.push(p),
    };
    for (const cb of listeners.get('fetch') ?? []) cb(event);
    if (!responded) return null;
    const res = await (responded as Promise<Response>);
    await Promise.all(pending);
    return res;
  }

  return {caches, net, worker, dispatchFetch, listeners};
}

describe('offline worker (src/sw_offline.ts)', () => {
  it('is installed only for an ?offline=1 registration', () => {
    expect(offlineCachingRequested(`${ORIGIN}/_aether/sw.js?offline=1`)).toBe(
      true,
    );
    expect(
      offlineCachingRequested(`${ORIGIN}/_aether/sw.js?fg=action&offline=1`),
    ).toBe(true);
    expect(offlineCachingRequested(`${ORIGIN}/_aether/sw.js`)).toBe(false);
    expect(offlineCachingRequested(`${ORIGIN}/_aether/sw.js?fg=action`)).toBe(
      false,
    );
  });

  it('treats only content-hashed framework files as immutable', () => {
    expect(isImmutableAssetPath('/_aether/scripts/aether.0badf00d.js')).toBe(
      true,
    );
    expect(
      isImmutableAssetPath('/_aether/scripts/routes/a/b.0123abcd.sandbox.js'),
    ).toBe(true);
    expect(isImmutableAssetPath('/_aether/styles/aether.805dc77a.css')).toBe(
      true,
    );
    expect(isImmutableAssetPath('/_aether/scripts/aether.latest.js')).toBe(
      false,
    );
    expect(isImmutableAssetPath('/images/hero.0badf00d.png')).toBe(false);
  });

  it('never takes Aether Studio for part of the app', () => {
    // Studio has its own runtime; the app's worker lets its pages through.
    expect(isStudioPath('/_aether/studio')).toBe(true);
    expect(isStudioPath('/_aether/studio/scripts/aether.0badf00d.js')).toBe(true);
    expect(isStudioPath('/studio')).toBe(false);
    expect(isStudioPath('/_aether/studiox')).toBe(false);
  });

  it('keeps an offline-enabled page from the network and serves it offline', async () => {
    const h = createWorker();
    h.net.routes.set(`${ORIGIN}/feed`, () => html(OFFLINE_PAGE));
    const online = await h.dispatchFetch(`${ORIGIN}/feed`, 'navigate');
    expect(await online!.text()).toContain('Feed');

    h.net.online = false;
    const offline = await h.dispatchFetch(`${ORIGIN}/feed`, 'navigate');
    expect(offline!.status).toBe(200);
    expect(await offline!.text()).toContain('Feed');
  });

  it('never keeps a page without the offline marker, a no-store page or a redirect', async () => {
    const h = createWorker();
    h.net.routes.set(`${ORIGIN}/account`, () => html(PLAIN_PAGE));
    h.net.routes.set(`${ORIGIN}/private`, () =>
      html(OFFLINE_PAGE, {'Cache-Control': 'private, no-store'}),
    );
    h.net.routes.set(`${ORIGIN}/moved`, () => {
      const res = html(OFFLINE_PAGE);
      Object.defineProperty(res, 'redirected', {value: true});
      Object.defineProperty(res, 'url', {value: `${ORIGIN}/login`});
      return res;
    });
    for (const path of ['/account', '/private', '/moved']) {
      await h.dispatchFetch(`${ORIGIN}${path}`, 'navigate');
    }
    expect(h.caches.stores.get(OFFLINE_PAGES_CACHE)?.size ?? 0).toBe(0);

    h.net.online = false;
    const res = await h.dispatchFetch(`${ORIGIN}/account`, 'navigate');
    expect(res!.type).toBe('error');
  });

  it('serves hashed assets cache-first and leaves SPA, API and cross-origin requests alone', async () => {
    const h = createWorker();
    const runtime = `${ORIGIN}/_aether/scripts/aether.0badf00d.js`;
    let served = 0;
    h.net.routes.set(runtime, () => {
      served++;
      return new Response('runtime', {status: 200});
    });
    expect(await (await h.dispatchFetch(runtime))!.text()).toBe('runtime');
    expect(await (await h.dispatchFetch(runtime))!.text()).toBe('runtime');
    expect(served).toBe(1);

    expect(await h.dispatchFetch(`${ORIGIN}/feed?format=spa`)).toBeNull();
    expect(await h.dispatchFetch(`${ORIGIN}/api/feed.json`)).toBeNull();
    expect(
      await h.dispatchFetch(
        'https://cdn.example/_aether/scripts/x.0badf00d.js',
      ),
    ).toBeNull();
    expect(
      await h.dispatchFetch(`${ORIGIN}/feed`, 'navigate', 'POST'),
    ).toBeNull();
  });

  it('syncs listed assets and pages, refreshing pages when the bundle hash changes', async () => {
    const h = createWorker();
    let version = 1;
    h.net.routes.set(
      `${ORIGIN}/_aether/scripts/aether.0badf00d.js`,
      () => new Response('rt'),
    );
    h.net.routes.set(`${ORIGIN}/favicon.svg`, () => new Response('<svg/>'));
    h.net.routes.set(`${ORIGIN}/jsx/14_offline`, () =>
      html(OFFLINE_PAGE.replace('Feed', `Feed v${version}`)),
    );
    const message = {
      type: 'aether:offline_sync' as const,
      bundleHash: 'aaaa1111',
      assets: [
        '/_aether/scripts/aether.0badf00d.js',
        '/favicon.svg',
        'https://evil.example/_aether/scripts/x.0badf00d.js',
        '/api/secret.json',
      ],
      pages: ['/jsx/14_offline', 'https://evil.example/phish'],
    };
    await h.worker.sync(message);
    const assets = h.caches.stores.get(OFFLINE_ASSETS_CACHE)!;
    expect([...assets.keys()].sort()).toEqual([
      `${ORIGIN}/_aether/scripts/aether.0badf00d.js`,
      `${ORIGIN}/favicon.svg`,
    ]);
    expect(h.net.requests).not.toContain('https://evil.example/phish');
    expect(h.net.requests).not.toContain(`${ORIGIN}/api/secret.json`);

    // Same bundle: the hashed asset and the kept page are not fetched again.
    h.net.requests.length = 0;
    version = 2;
    await h.worker.sync(message);
    expect(h.net.requests).toEqual([`${ORIGIN}/favicon.svg`]);

    // New bundle: eager pages are refreshed.
    await h.worker.sync({...message, bundleHash: 'bbbb2222'});
    h.net.online = false;
    const page = await h.dispatchFetch(`${ORIGIN}/jsx/14_offline`, 'navigate');
    expect(await page!.text()).toContain('Feed v2');
  });

  it('caps the asset cache, dropping the oldest entries', async () => {
    const h = createWorker();
    const assets: string[] = [];
    for (let i = 0; i < MAX_OFFLINE_ASSETS + 5; i++) {
      const path = `/_aether/scripts/routes/r${i}.${(0x10000000 + i).toString(16)}.js`;
      assets.push(path);
      h.net.routes.set(`${ORIGIN}${path}`, () => new Response('x'));
    }
    await h.worker.sync({type: 'aether:offline_sync', assets, pages: []});
    const store = h.caches.stores.get(OFFLINE_ASSETS_CACHE)!;
    expect(store.size).toBe(MAX_OFFLINE_ASSETS);
    expect(store.has(`${ORIGIN}${assets[0]}`)).toBe(false);
    expect(store.has(`${ORIGIN}${assets[assets.length - 1]}`)).toBe(true);
  });

  it('clears everything on aether:offline_clear and on a non-offline registration', async () => {
    const h = createWorker();
    h.net.routes.set(`${ORIGIN}/feed`, () => html(OFFLINE_PAGE));
    await h.dispatchFetch(`${ORIGIN}/feed`, 'navigate');
    expect(h.caches.stores.has(OFFLINE_PAGES_CACHE)).toBe(true);
    const pending: Array<Promise<unknown>> = [];
    for (const cb of h.listeners.get('message') ?? []) {
      cb({
        data: {type: 'aether:offline_clear'},
        waitUntil: (p: Promise<unknown>) => void pending.push(p),
      });
    }
    await Promise.all(pending);
    expect(h.caches.stores.has(OFFLINE_PAGES_CACHE)).toBe(false);

    const other = memoryCaches();
    await other.open(OFFLINE_ASSETS_CACHE);
    await purgeOfflineCaches(other);
    expect(other.stores.size).toBe(0);
  });
});
