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

/**
 * Offline cold start for `/_aether/sw.js` (opt-in: `offline.service_worker` or
 * `offline.pwa` in `aether_app_config.json`, which pages register as
 * `/_aether/sw.js?offline=1`).
 *
 * The in-page offline plugin (plugins/offline.ts) already serves SPA
 * navigations from its own cache while a tab is open. What it cannot do is
 * load the document itself, or the runtime and stylesheet it references, when
 * the browser starts with no network. This worker covers exactly that:
 *
 * - Top-level navigations: network first (with navigation preload); a
 *   successful HTML page whose route opted into offline caching (the page
 *   carries `__AE_OFFLINE_MODE__`) and is not `no-store` is kept, and served
 *   when the network fails. Without a kept copy the browser's own offline page
 *   shows (`Response.error()`).
 * - Content-hashed `/_aether/scripts|styles|assets/` files: cache first (they
 *   never change under one URL). Other files the page asked to keep (icons,
 *   the web app manifest, unhashed scripts): network first, cache fallback.
 * - `aether:offline_sync` messages from the offline plugin name what to keep
 *   ahead of time: the shell assets and eager routes' scripts, and the eager
 *   routes' pages, refreshed when the bundle hash changes.
 * - `aether:offline_clear` drops everything (e.g. on sign-out).
 *
 * Everything else (SPA `?format=spa` fetches, APIs, other origins, non-GET)
 * passes through untouched. Sandbox frames (opaque origin) are never
 * controlled by a worker, so an untrusted route's sandbox scripts rely on the
 * HTTP cache the offline plugin warms.
 */

/** Cache of whole pages kept for offline navigations, keyed by URL. */
export const OFFLINE_PAGES_CACHE = 'ae_offline_pages_v1';
/** Cache of scripts, styles, icons and other files pages reference. */
export const OFFLINE_ASSETS_CACHE = 'ae_offline_assets_v1';
/** Key (in the pages cache) of the sync state: the last synced bundle hash. */
const OFFLINE_STATE_PATH = '/_aether/__offline_state__';
/** Most pages kept; the oldest go first beyond it. */
export const MAX_OFFLINE_PAGES = 200;
/** Most assets kept; the oldest go first beyond it. */
export const MAX_OFFLINE_ASSETS = 600;
/** The marker of a page whose route opted into offline caching. */
const OFFLINE_MODE_MARKER = 'id="__AE_OFFLINE_MODE__"';
/** Concurrent fetches while syncing. */
const SYNC_CONCURRENCY = 4;

/** Minimal `Cache` used by the offline worker. */
export interface OfflineCache {
  match(request: string): Promise<Response | undefined>;
  put(request: string, response: Response): Promise<void>;
  delete(request: string): Promise<boolean>;
  keys(): Promise<ReadonlyArray<{readonly url: string}>>;
}

/** Minimal `CacheStorage` used by the offline worker. */
export interface OfflineCacheStorage {
  open(cacheName: string): Promise<OfflineCache>;
  delete(cacheName: string): Promise<boolean>;
}

/** Minimal `Request` of a `FetchEvent`. */
export interface OfflineFetchRequest {
  readonly url: string;
  readonly method: string;
  readonly mode?: string;
}

/** Minimal `FetchEvent`. */
export interface OfflineFetchEvent {
  readonly request: OfflineFetchRequest;
  readonly preloadResponse?: Promise<Response | undefined>;
  respondWith(response: Promise<Response>): void;
  waitUntil(promise: Promise<unknown>): void;
}

/** Minimal `ExtendableMessageEvent`. */
export interface OfflineMessageEvent {
  readonly data: unknown;
  waitUntil?(promise: Promise<unknown>): void;
}

/** Minimal `ExtendableEvent`. */
export interface OfflineExtendableEvent {
  waitUntil(promise: Promise<unknown>): void;
}

/** The `ServiceWorkerGlobalScope` subset the offline worker uses. */
export interface OfflineSwScope {
  readonly location: {readonly href: string; readonly origin?: string};
  readonly caches: OfflineCacheStorage;
  readonly registration?: {
    readonly navigationPreload?: {enable(): Promise<void>};
  };
  fetch(
    input: OfflineFetchRequest | string,
    init?: RequestInit,
  ): Promise<Response>;
  addEventListener(
    type: 'fetch',
    listener: (event: OfflineFetchEvent) => void,
  ): void;
  addEventListener(
    type: 'message',
    listener: (event: OfflineMessageEvent) => void,
  ): void;
  addEventListener(
    type: 'activate',
    listener: (event: OfflineExtendableEvent) => void,
  ): void;
}

/** What `aether:offline_sync` asks the worker to keep. */
export interface OfflineSyncMessage {
  type: 'aether:offline_sync';
  bundleHash?: string;
  assets?: unknown;
  pages?: unknown;
}

/** Handle for tests: the work a message or event started. */
export interface InstalledOfflineWorker {
  sync(message: OfflineSyncMessage): Promise<void>;
  clear(): Promise<void>;
}

/** Whether this worker was registered with offline caching on. */
export function offlineCachingRequested(href: string): boolean {
  try {
    return new URL(href).searchParams.get('offline') === '1';
  } catch {
    return false;
  }
}

/** Drops every offline cache (a worker registered without `offline=1`). */
export async function purgeOfflineCaches(
  caches: OfflineCacheStorage | undefined,
): Promise<void> {
  if (!caches) return;
  try {
    await caches.delete(OFFLINE_PAGES_CACHE);
    await caches.delete(OFFLINE_ASSETS_CACHE);
  } catch {}
}

function scopeOrigin(sw: OfflineSwScope): string {
  if (sw.location.origin) return sw.location.origin;
  try {
    return new URL(sw.location.href).origin;
  } catch {
    return '';
  }
}

const WORKER_SCRIPT_PATH = '/_aether/sw.js';

/**
 * The app's base path, read from this worker's own URL
 * (`<base>/_aether/sw.js`, sw_url.ts): `''` for a worker at the root.
 */
export function workerBasePath(href: string): string {
  try {
    const path = new URL(href).pathname;
    return path.endsWith(WORKER_SCRIPT_PATH)
      ? path.slice(0, -WORKER_SCRIPT_PATH.length)
      : '';
  } catch {
    return '';
  }
}

/**
 * `pathname` relative to the app's base path (`/x` for `<base>/x`), or null
 * for a path outside it.
 */
export function appPathOf(pathname: string, base: string): string | null {
  if (!base) return pathname;
  if (pathname === base) return '/';
  return pathname.startsWith(`${base}/`) ? pathname.slice(base.length) : null;
}

/** Aether Studio (`/_aether/studio`), which is not part of any app. */
export function isStudioPath(pathname: string): boolean {
  return pathname === '/_aether/studio' || pathname.startsWith('/_aether/studio/');
}

/** A content-hashed framework file: never changes under one URL. */
export function isImmutableAssetPath(pathname: string): boolean {
  return (
    /^\/_aether\/(scripts|styles|assets)\//.test(pathname) &&
    /\.[0-9a-f]{6,}(\.sandbox)?\.[a-z0-9]+$/i.test(pathname)
  );
}

/** A file under a framework asset prefix or a well-known app icon. */
function isKeepableAssetPath(pathname: string): boolean {
  return (
    /^\/_aether\/(scripts|styles|assets|fonts)\//.test(pathname) ||
    /^\/(favicon\.(svg|ico)|apple-touch-icon\.png|icon(-\d+)?\.png|site\.webmanifest)$/.test(
      pathname,
    )
  );
}

/** The cache key of a page: its same-origin URL without the fragment. */
function pageKey(url: URL): string {
  return `${url.origin}${url.pathname}${url.search}`;
}

function sameOriginUrl(sw: OfflineSwScope, raw: unknown): URL | null {
  if (typeof raw !== 'string' || !raw) return null;
  try {
    const url = new URL(raw, sw.location.href);
    if (url.origin !== scopeOrigin(sw)) return null;
    if (url.protocol !== 'https:' && url.protocol !== 'http:') return null;
    url.hash = '';
    return url;
  } catch {
    return null;
  }
}

function hasNoStore(res: Response): boolean {
  return /\bno-store\b/i.test(res.headers.get('Cache-Control') || '');
}

/**
 * Whether `res` came from a redirect to another path than `requested` (a
 * sign-in page, say), which must not be kept under the requested URL. Read on
 * the response itself: a clone does not carry `redirected`.
 */
function redirectedElsewhere(res: Response, requested: URL): boolean {
  if (!res.redirected || !res.url) return false;
  try {
    return new URL(res.url).pathname !== requested.pathname;
  } catch {
    return true;
  }
}

/**
 * The copy of a navigation response to keep, or null: a 200 HTML page,
 * cacheable, whose route opted into offline caching.
 */
async function keepablePage(res: Response): Promise<Response | null> {
  if (res.status !== 200 || res.type === 'opaque' || hasNoStore(res)) {
    return null;
  }
  if (!/text\/html/i.test(res.headers.get('Content-Type') || '')) return null;
  const text = await res.text();
  if (!text.includes(OFFLINE_MODE_MARKER)) return null;
  return new Response(text, {
    status: 200,
    headers: {'Content-Type': 'text/html; charset=utf-8'},
  });
}

async function trimCache(cache: OfflineCache, max: number): Promise<void> {
  const keys = await cache.keys();
  const excess = keys.length - max;
  for (let i = 0; i < excess; i++) {
    // `keys()` lists in insertion order: the oldest first.
    if (!keys[i].url.endsWith(OFFLINE_STATE_PATH)) {
      await cache.delete(keys[i].url);
    }
  }
}

async function runLimited<T>(
  items: T[],
  limit: number,
  task: (item: T) => Promise<void>,
): Promise<void> {
  let next = 0;
  const workers: Array<Promise<void>> = [];
  for (let w = 0; w < Math.min(limit, items.length); w++) {
    workers.push(
      (async () => {
        while (next < items.length) {
          const item = items[next++];
          try {
            await task(item);
          } catch {}
        }
      })(),
    );
  }
  await Promise.all(workers);
}

/** Adds the offline cold-start handlers to a Service Worker scope. */
export function installOfflineCaching(
  sw: OfflineSwScope,
): InstalledOfflineWorker {
  // Paths are matched relative to the app's base path, so an app hosted
  // under a sub-path keeps the same framework asset rules.
  const base = workerBasePath(sw.location.href);
  const appPath = (url: URL): string => appPathOf(url.pathname, base) ?? '';
  const stateKey = `${scopeOrigin(sw) || 'https://aether.local'}${base}${OFFLINE_STATE_PATH}`;

  async function keepPage(key: string, res: Response): Promise<void> {
    const copy = await keepablePage(res);
    if (!copy) return;
    const cache = await sw.caches.open(OFFLINE_PAGES_CACHE);
    await cache.delete(key);
    await cache.put(key, copy);
    await trimCache(cache, MAX_OFFLINE_PAGES + 1);
  }

  async function keepAsset(key: string, res: Response): Promise<void> {
    if (res.status !== 200 || res.type === 'opaque' || hasNoStore(res)) return;
    const cache = await sw.caches.open(OFFLINE_ASSETS_CACHE);
    await cache.put(key, res);
    await trimCache(cache, MAX_OFFLINE_ASSETS);
  }

  async function handleNavigation(
    event: OfflineFetchEvent,
    url: URL,
  ): Promise<Response> {
    const key = pageKey(url);
    try {
      const preloaded = event.preloadResponse
        ? await event.preloadResponse.catch(() => undefined)
        : undefined;
      const res = preloaded || (await sw.fetch(event.request));
      if (res.status === 200 && !redirectedElsewhere(res, url)) {
        event.waitUntil(keepPage(key, res.clone()).catch(() => {}));
      }
      return res;
    } catch (err) {
      const cache = await sw.caches.open(OFFLINE_PAGES_CACHE);
      const cached = await cache.match(key);
      if (cached) return cached;
      return Response.error();
    }
  }

  async function handleAsset(
    event: OfflineFetchEvent,
    url: URL,
  ): Promise<Response> {
    const key = url.href;
    const cache = await sw.caches.open(OFFLINE_ASSETS_CACHE);
    if (isImmutableAssetPath(appPath(url))) {
      const cached = await cache.match(key);
      if (cached) return cached;
      const res = await sw.fetch(event.request);
      if (res.status === 200) {
        event.waitUntil(keepAsset(key, res.clone()).catch(() => {}));
      }
      return res;
    }
    try {
      const res = await sw.fetch(event.request);
      if (res.status === 200 && (await cache.match(key))) {
        // Refresh only what a page asked to keep; others pass through.
        event.waitUntil(keepAsset(key, res.clone()).catch(() => {}));
      }
      return res;
    } catch (err) {
      const cached = await cache.match(key);
      if (cached) return cached;
      throw err;
    }
  }

  async function sync(message: OfflineSyncMessage): Promise<void> {
    const assets = (Array.isArray(message.assets) ? message.assets : [])
      .map((a) => sameOriginUrl(sw, a))
      .filter((u): u is URL => u !== null && isKeepableAssetPath(appPath(u)));
    const pages = (Array.isArray(message.pages) ? message.pages : [])
      .map((p) => sameOriginUrl(sw, p))
      .filter(
        (u): u is URL =>
          u !== null &&
          appPathOf(u.pathname, base) !== null &&
          !appPath(u).startsWith('/_aether/'),
      );
    const bundleHash =
      typeof message.bundleHash === 'string' ? message.bundleHash : '';

    const assetCache = await sw.caches.open(OFFLINE_ASSETS_CACHE);
    await runLimited(assets, SYNC_CONCURRENCY, async (url) => {
      const key = url.href;
      if (isImmutableAssetPath(appPath(url)) && (await assetCache.match(key))) {
        return;
      }
      const res = await sw.fetch(key, {credentials: 'same-origin'});
      await keepAsset(key, res);
    });

    const pageCache = await sw.caches.open(OFFLINE_PAGES_CACHE);
    const state = await pageCache.match(stateKey);
    const lastHash = state ? (await state.text()).trim() : '';
    const refresh = Boolean(bundleHash) && bundleHash !== lastHash;
    await runLimited(pages, SYNC_CONCURRENCY, async (url) => {
      const key = pageKey(url);
      if (!refresh && (await pageCache.match(key))) return;
      const res = await sw.fetch(key, {
        credentials: 'same-origin',
        headers: {Accept: 'text/html'},
      });
      if (!redirectedElsewhere(res, url)) await keepPage(key, res);
    });
    if (bundleHash && refresh) {
      await pageCache.put(stateKey, new Response(bundleHash));
    }
  }

  async function clear(): Promise<void> {
    await purgeOfflineCaches(sw.caches);
  }

  sw.addEventListener('activate', (event: OfflineExtendableEvent) => {
    const preload = sw.registration?.navigationPreload;
    if (preload && typeof preload.enable === 'function') {
      event.waitUntil(preload.enable().catch(() => {}));
    }
  });

  sw.addEventListener('message', (event: OfflineMessageEvent) => {
    const msg = event.data;
    if (!msg || typeof msg !== 'object' || Array.isArray(msg)) return;
    const type = (msg as {type?: unknown}).type;
    let work: Promise<void> | null = null;
    if (type === 'aether:offline_sync') {
      work = sync(msg as OfflineSyncMessage).catch(() => {});
    } else if (type === 'aether:offline_clear') {
      work = clear();
    }
    if (work && typeof event.waitUntil === 'function') event.waitUntil(work);
  });

  sw.addEventListener('fetch', (event: OfflineFetchEvent) => {
    const req = event.request;
    if (req.method !== 'GET') return;
    let url: URL;
    try {
      url = new URL(req.url);
    } catch {
      return;
    }
    if (url.origin !== scopeOrigin(sw)) return;
    // Aether Studio is a development tool with its own runtime, never part of
    // the app this worker keeps offline: its pages pass straight through.
    if (isStudioPath(url.pathname)) return;
    if (req.mode === 'navigate') {
      event.respondWith(handleNavigation(event, url));
      return;
    }
    if (url.searchParams.has('format')) return;
    if (isKeepableAssetPath(appPath(url))) {
      event.respondWith(handleAsset(event, url));
    }
  });

  return {sync, clear};
}
