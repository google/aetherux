import {AE} from '../constants';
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

import {appAssetUrl, serviceWorkerScope} from '../app_base';
import {OFFLINE_ASSETS_CACHE, OFFLINE_PAGES_CACHE} from '../sw_offline';
import {
  foregroundPushAction,
  offlineWorkerEnabled,
  serviceWorkerScriptUrl,
} from '../sw_url';
import {trustedScriptURL} from '../trusted_types';
import {
  effectiveOrigin,
  isBackgroundActivityPermitted,
  normalizeRouteKey,
  verifyRouteResponse,
} from './common';
import {
  ROUTE_DOCUMENT_ACCEPT,
  ROUTE_DOCUMENT_MEDIA_TYPES,
  fetchRouteDocument,
  isRouteScriptUrl,
  readRouteDocument,
  routeDocumentUrl,
} from './route_document';

const CACHE_NAME = 'ae_offline_manifest_v1';
const MANIFEST_CACHE_KEY = `https://aether.local/${AE.ID_MANIFEST.toLowerCase()}`;

/** Hydrated or reference route entry stored in the offline template manifest. */
export interface OfflineRouteRecord {
  route?: string;
  lfh?: string;
  etag?: string;
  html?: string;
  html_content?: string;
  page_title?: string;
  html_lang?: string;
  html_dir?: string;
  locale?: string;
  is_trusted?: boolean;
  style_hash?: string;
  style_content?: string;
  route_script?: string;
  route_script_url?: string | null;
  sandbox_script?: string;
  offline_mode?: string;
  revalidate_seconds?: number;
  dynamic_state?: Record<string, unknown> | string;
  resources?: unknown;
  messages?: Record<string, string>;
  headers?: unknown;
  telemetry?: Record<string, unknown>;
  seed_resources?: OfflineSeedResource[];
  [key: string]: unknown;
}

/**
 * A resource an eager route reads that the bundler found static and persisted
 * (`seed_resources` in `bundle.web.<hash>.json`): fetched ahead of a first
 * visit into the storage the resources plugin reads (`<id>::<url>`).
 */
export interface OfflineSeedResource {
  id: string;
  url: string;
  /** `PersistStorageMode` (2 key-value, 3 database). */
  persist_mode?: number | string;
}

/**
 * The app-wide files every route needs (`shell_assets` in
 * `bundle.web.<hash>.json`): content-hashed framework scripts and styles, and
 * the app icons.
 */
export interface OfflineShellAssets {
  runtime_js?: string;
  global_css?: string;
  sandbox_runner_js?: string;
  host_functions_js?: string;
  plugins?: string[];
  icons?: string[];
}

type OfflineRouteValue = OfflineRouteRecord | string;

interface ResourceStorageAdapterLike {
  getItem(key: string): Promise<unknown>;
  setItem(key: string, val: unknown): Promise<void>;
}

interface OfflineWindow {
  _aether_template_manifest?: Record<string, OfflineRouteValue>;
  _aether_bundle_url?: string;
  _aether_bundle_hash?: string;
  _aether_bundle_id?: string;
  _aether_shell_assets?: OfflineShellAssets;
  _aether_sublayout_manifest?: Record<string, unknown>;
  Aether?: {
    fetch?: (
      input: RequestInfo | URL,
      init?: RequestInit & {
        enableOfflineFallback?: boolean;
        aetherAuth?: {kind: string; trusted: boolean};
      },
    ) => Promise<Response>;
    bundleUrl?: string;
  };
  AetherPlugins?: {
    storage?: {
      getStorageAdapter?: (
        mode: number | string | undefined,
      ) => ResourceStorageAdapterLike | null;
    };
  };
  requestIdleCallback?: (cb: () => void, opts?: {timeout?: number}) => number;
}

let manifestInFlightPromise: Promise<Record<string, OfflineRouteValue>> | null =
  null;
const hydrationInFlight = new Map<string, Promise<OfflineRouteRecord | null>>();
let lastLoggedHash = '';
/** Script URLs already warmed in this document (module map / HTTP cache). */
const warmedScriptUrls = new Set<string>();

function isHydratedRouteEntry(entry: unknown): boolean {
  if (typeof entry === 'string') return true;
  if (!entry || typeof entry !== 'object') return false;
  const rec = entry as OfflineRouteRecord;
  return typeof rec.html_content === 'string' && rec.html_content.trim() !== '';
}

function isReferenceRouteEntry(entry: unknown): entry is OfflineRouteRecord {
  if (!entry || typeof entry !== 'object' || isHydratedRouteEntry(entry)) {
    return false;
  }
  const rec = entry as OfflineRouteRecord;
  return typeof rec.html === 'string' && rec.html.trim() !== '';
}

/**
 * State keys the client owns rather than the route: persisted stores
 * (`storage.*`, `session.*`, which have their own backing) and system values
 * (`sys.*`). Replaying a stored copy of them with an offline route would
 * overwrite their current values with stale ones.
 */
const CLIENT_OWNED_STATE_PREFIXES = ['storage.', 'session.', 'sys.'];

/**
 * A detached copy of a route's `dynamic_state` as stored offline: the
 * server's state for the route, never live reactive state. `useState` is
 * ephemeral, so the copy is taken when the payload is saved (later writes
 * cannot reach it) and client-owned keys are dropped.
 */
function snapshotDynamicState(
  state: unknown,
): Record<string, unknown> | undefined {
  if (!state || (typeof state !== 'object' && typeof state !== 'string')) {
    return undefined;
  }
  let copy: unknown;
  try {
    copy = JSON.parse(
      typeof state === 'string' ? state : JSON.stringify(state),
    );
  } catch (_) {
    return {};
  }
  if (!copy || typeof copy !== 'object' || Array.isArray(copy)) return {};
  const out = copy as Record<string, unknown>;
  for (const key of Object.keys(out)) {
    if (
      key === 'diagnostics' ||
      CLIENT_OWNED_STATE_PREFIXES.some((p) => key.startsWith(p))
    ) {
      delete out[key];
    }
  }
  return out;
}

function toSerializablePayload(layoutPayload: unknown): OfflineRouteValue {
  if (typeof layoutPayload === 'string') {
    return layoutPayload;
  }
  if (!layoutPayload || typeof layoutPayload !== 'object') {
    return {};
  }
  const {headers: _headers, ...rest} = layoutPayload as OfflineRouteRecord;
  if ('dynamic_state' in rest) {
    const snapshot = snapshotDynamicState(rest.dynamic_state);
    if (snapshot) {
      rest.dynamic_state = snapshot;
    } else {
      delete rest.dynamic_state;
    }
  }
  return rest;
}

/** A framework script (`<base>/_aether/scripts/...js`) under the app's base path. */
function isFrameworkScriptUrl(url: unknown): url is string {
  return (
    typeof url === 'string' &&
    url.startsWith(appAssetUrl('/_aether/scripts/')) &&
    url.endsWith('.js') &&
    !url.includes('..') &&
    !/[?#\\"'<>\s]/.test(url)
  );
}

function isSameOriginUrl(url: string): boolean {
  const origin = effectiveOrigin();
  if (!origin) return false;
  try {
    const u = new URL(url, window.location.href);
    return (
      u.origin === origin && (u.protocol === 'https:' || u.protocol === 'http:')
    );
  } catch (_) {
    return false;
  }
}

/**
 * Fetches and compiles a route's page script as a module
 * (`<link rel="modulepreload">`) so the `import()` an offline navigation to
 * the route makes resolves from this document's module map. Route scripts are
 * content-hashed and immutable, so later documents read them from the HTTP
 * cache too.
 */
function warmRouteModule(url: unknown): void {
  if (
    !isRouteScriptUrl(url as string) ||
    !isFrameworkScriptUrl(url) ||
    warmedScriptUrls.has(url) ||
    typeof document === 'undefined' ||
    !document.head
  ) {
    return;
  }
  warmedScriptUrls.add(url);
  if (document.querySelector(`link[rel="modulepreload"][href="${url}"]`)) {
    return;
  }
  const link = document.createElement('link');
  link.rel = 'modulepreload';
  link.href = url;
  document.head.appendChild(link);
}

/**
 * Puts a framework script in the HTTP cache without running it: the sandbox
 * runner and an untrusted route's sandbox script are loaded by the sandbox
 * frame, not by this document, so a modulepreload here would not reach them.
 * Best effort: browsers that partition the cache by frame may still miss
 * offline; the opt-in Service Worker serves them reliably.
 */
async function warmHttpCache(url: unknown): Promise<void> {
  if (!isFrameworkScriptUrl(url) || warmedScriptUrls.has(url)) return;
  warmedScriptUrls.add(url);
  const rawFetch = (globalThis as {fetch?: typeof fetch}).fetch;
  if (typeof rawFetch !== 'function') return;
  try {
    await rawFetch(url, {credentials: 'same-origin'});
  } catch (_) {}
}

/**
 * Stores a trusted eager route's static, persisted resources where the
 * resources plugin cold-paints from, so a first offline visit shows data.
 * Never fetched for an untrusted route (its resource allowlist is enforced by
 * the live page only), for another origin, or over a body already stored.
 */
async function warmSeedResources(record: OfflineRouteRecord): Promise<void> {
  const seeds = record.seed_resources;
  if (record.is_trusted !== true || !Array.isArray(seeds) || !seeds.length) {
    return;
  }
  const win = window as unknown as OfflineWindow;
  const getAdapter = win.AetherPlugins?.storage?.getStorageAdapter;
  if (typeof getAdapter !== 'function') return;
  const fetchFn = win.Aether?.fetch || fetch;
  for (const seed of seeds) {
    if (
      !seed ||
      typeof seed.id !== 'string' ||
      typeof seed.url !== 'string' ||
      !seed.id ||
      !seed.url ||
      !isSameOriginUrl(seed.url)
    ) {
      continue;
    }
    const adapter = getAdapter(seed.persist_mode);
    if (!adapter) continue;
    const key = `${seed.id}::${seed.url}`;
    try {
      const existing = await adapter.getItem(key);
      if (existing !== undefined && existing !== null) continue;
      const res = await fetchFn(seed.url, {
        headers: {Accept: 'application/json'},
        enableOfflineFallback: false,
        aetherAuth: {kind: 'resource', trusted: true},
      });
      if (!res || !res.ok) continue;
      const body = await res.json();
      if (body === undefined || body === null) continue;
      await adapter.setItem(key, body);
    } catch (_) {}
  }
}

/**
 * Warms what an offline visit to a hydrated eager route needs besides its
 * page: its module, its sandbox scripts and its seed resources.
 */
async function prewarmRouteAssets(entry: unknown): Promise<void> {
  if (!entry || typeof entry !== 'object' || !isHydratedRouteEntry(entry)) {
    return;
  }
  if (typeof navigator !== 'undefined' && navigator.onLine === false) return;
  const record = entry as OfflineRouteRecord;
  if (record.offline_mode === 'none' || record.offline_mode === 'never') return;
  warmRouteModule(record.route_script_url);
  const tasks: Array<Promise<void>> = [];
  if (isRouteScriptUrl(record.sandbox_script)) {
    const runner = (window as unknown as OfflineWindow)._aether_shell_assets
      ?.sandbox_runner_js;
    tasks.push(warmHttpCache(runner));
    tasks.push(warmHttpCache(record.sandbox_script));
  }
  tasks.push(warmSeedResources(record));
  await Promise.all(tasks);
}

/**
 * Takes the bundle's (or the stored manifest's) `shell_assets`, when this
 * document has none yet.
 */
function adoptShellAssets(win: OfflineWindow, source: unknown): void {
  if (win._aether_shell_assets || !source || typeof source !== 'object') return;
  const shell = (source as {shell_assets?: unknown}).shell_assets;
  if (shell && typeof shell === 'object' && !Array.isArray(shell)) {
    win._aether_shell_assets = shell as OfflineShellAssets;
  }
}

/** Warms every hydrated eager route in the manifest (see prewarmRouteAssets). */
async function prewarmEagerRoutes(
  manifest: Record<string, OfflineRouteValue> | undefined,
): Promise<void> {
  if (!manifest || !isBackgroundActivityPermitted()) return;
  const seen = new Set<OfflineRouteValue>();
  const tasks: Array<Promise<void>> = [];
  for (const entry of Object.values(manifest)) {
    if (seen.has(entry) || typeof entry !== 'object') continue;
    seen.add(entry);
    if (entry.offline_mode === 'eager') tasks.push(prewarmRouteAssets(entry));
  }
  await Promise.all(tasks);
}

/**
 * The localStorage key of the manifest where the Cache API is unavailable
 * (insecure contexts). Not under `storage.`: the storage plugin merges every
 * `storage.*` key into page state.
 */
const LOCAL_MANIFEST_KEY = 'ae_layout_manifest';
/** Where earlier runtimes kept it (and so leaked it into page state). */
const LEGACY_LOCAL_MANIFEST_KEY = 'storage.layout_manifest';

function readLocalManifest(): string | null {
  return (
    localStorage.getItem(LOCAL_MANIFEST_KEY) ||
    localStorage.getItem(LEGACY_LOCAL_MANIFEST_KEY)
  );
}

function writeLocalManifest(json: string): void {
  localStorage.setItem(LOCAL_MANIFEST_KEY, json);
  localStorage.removeItem(LEGACY_LOCAL_MANIFEST_KEY);
}

function hasCachesApi(): boolean {
  try {
    return typeof caches !== 'undefined' && Boolean(caches);
  } catch (_) {
    return false;
  }
}

function hasLocalStorageApi(): boolean {
  try {
    return typeof localStorage !== 'undefined' && Boolean(localStorage);
  } catch (_) {
    return false;
  }
}

async function persistOfflineManifest(
  routes: Record<string, OfflineRouteValue>,
  bundleHash: string,
): Promise<void> {
  const payload = {
    bundle_id: bundleHash,
    bundle_hash: bundleHash,
    routes,
    shell_assets: (window as unknown as OfflineWindow)._aether_shell_assets,
    timestamp: Date.now(),
  };
  if (hasCachesApi()) {
    try {
      const cache = await caches.open(CACHE_NAME);
      await cache.put(
        MANIFEST_CACHE_KEY,
        new Response(JSON.stringify(payload), {
          headers: {'Content-Type': 'application/json'},
        }),
      );
    } catch (_) {}
  } else if (hasLocalStorageApi()) {
    try {
      writeLocalManifest(JSON.stringify(payload));
    } catch (_) {}
  }
}

function mergeBundleRoutes(
  existingManifest: Record<string, OfflineRouteValue>,
  incomingRoutes: Record<string, OfflineRouteValue>,
): {
  merged: Record<string, OfflineRouteValue>;
  toHydrate: Array<[string, OfflineRouteRecord]>;
} {
  const merged: Record<string, OfflineRouteValue> = {...existingManifest};
  const toHydrate: Array<[string, OfflineRouteRecord]> = [];
  for (const [rawKey, rawEntry] of Object.entries(incomingRoutes || {})) {
    const canonicalKey = normalizeRouteKey(rawKey) || rawKey;
    const existing = merged[canonicalKey] ?? merged[rawKey];
    if (isHydratedRouteEntry(rawEntry)) {
      merged[canonicalKey] = toSerializablePayload(rawEntry);
    } else if (isReferenceRouteEntry(rawEntry)) {
      if (
        isHydratedRouteEntry(existing) &&
        typeof existing === 'object' &&
        (!rawEntry.lfh || !existing.lfh || existing.lfh === rawEntry.lfh)
      ) {
        merged[canonicalKey] = {
          ...existing,
          lfh: existing.lfh || rawEntry.lfh,
          style_hash: existing.style_hash || rawEntry.style_hash,
          route_script_url: existing.route_script_url || rawEntry.route_script,
          sandbox_script: existing.sandbox_script || rawEntry.sandbox_script,
          is_trusted:
            typeof existing.is_trusted === 'boolean'
              ? existing.is_trusted
              : typeof rawEntry.is_trusted === 'boolean'
                ? rawEntry.is_trusted
                : typeof (rawEntry as {trusted?: unknown}).trusted === 'boolean'
                  ? Boolean((rawEntry as {trusted?: unknown}).trusted)
                  : undefined,
          offline_mode:
            existing.offline_mode || rawEntry.offline_mode || 'eager',
          seed_resources: rawEntry.seed_resources ?? existing.seed_resources,
        };
      } else {
        merged[canonicalKey] = rawEntry;
        toHydrate.push([canonicalKey, rawEntry]);
      }
    } else if (rawEntry && typeof rawEntry === 'object') {
      merged[canonicalKey] = toSerializablePayload(rawEntry);
    }
  }
  return {merged, toHydrate};
}

async function hydrateEagerRouteEntry(
  routeKey: string,
  refEntry: OfflineRouteRecord,
): Promise<OfflineRouteRecord | null> {
  const canonicalRoute = normalizeRouteKey(routeKey) || routeKey;
  const inflight = hydrationInFlight.get(canonicalRoute);
  if (inflight) return inflight;

  const task = (async () => {
    try {
      const win = window as unknown as OfflineWindow;
      const pageUrl = routeDocumentUrl(refEntry?.html || canonicalRoute);
      const sep = pageUrl.includes('?') ? '&' : '?';
      const fetchUrl = `${pageUrl}${sep}format=spa`;
      const fetchFn = win.Aether?.fetch || fetch;
      const res = await fetchRouteDocument(fetchFn, fetchUrl, {
        headers: {Accept: ROUTE_DOCUMENT_ACCEPT},
        enableOfflineFallback: false,
      });
      if (
        !res ||
        !res.ok ||
        !verifyRouteResponse(res, ROUTE_DOCUMENT_MEDIA_TYPES)
      ) {
        return null;
      }
      const payload = await readRouteDocument(res, canonicalRoute);
      if (!payload || !isHydratedRouteEntry(payload)) {
        return null;
      }
      const refTrusted =
        typeof refEntry?.is_trusted === 'boolean'
          ? refEntry.is_trusted
          : typeof (refEntry as {trusted?: unknown})?.trusted === 'boolean'
            ? Boolean((refEntry as {trusted?: unknown}).trusted)
            : undefined;
      const hasTrustHeader =
        res.headers?.get(AE.HEADER_TRUST) !== null &&
        res.headers?.get(AE.HEADER_TRUST) !== undefined;
      const hydrated = toSerializablePayload({
        ...payload,
        route: canonicalRoute,
        lfh: payload.lfh || refEntry?.lfh,
        style_hash: payload.style_hash || refEntry?.style_hash,
        route_script_url: payload.route_script_url || refEntry?.route_script,
        sandbox_script: payload.sandbox_script || refEntry?.sandbox_script,
        is_trusted: hasTrustHeader
          ? payload.is_trusted
          : Boolean(payload.is_trusted || refTrusted),
        offline_mode: payload.offline_mode || refEntry?.offline_mode || 'eager',
        seed_resources: refEntry?.seed_resources,
      }) as OfflineRouteRecord;
      win._aether_template_manifest = win._aether_template_manifest || {};
      win._aether_template_manifest[canonicalRoute] = hydrated;
      const effectiveHash =
        win._aether_bundle_hash || win._aether_bundle_id || '';
      await persistOfflineManifest(
        win._aether_template_manifest,
        effectiveHash,
      );
      return hydrated;
    } catch (_) {
      return null;
    } finally {
      hydrationInFlight.delete(canonicalRoute);
    }
  })();

  hydrationInFlight.set(canonicalRoute, task);
  return task;
}

/**
 * Loads the offline template manifest from Cache API / localStorage and, if a
 * `bundleUrl` is provided, fetches the web bundle manifest and hydrates any
 * eager route reference entries.
 */
export async function ensureTemplateManifest(
  bundleUrl?: string,
): Promise<Record<string, OfflineRouteValue>> {
  const win = window as unknown as OfflineWindow;
  if (
    win._aether_template_manifest &&
    (!bundleUrl || win._aether_bundle_url === bundleUrl)
  ) {
    return win._aether_template_manifest;
  }
  if (manifestInFlightPromise) {
    return manifestInFlightPromise;
  }

  manifestInFlightPromise = (async () => {
    try {
      // 1. Try reading from Cache API (or localStorage fallback if Cache API unavailable)
      if (
        !win._aether_template_manifest ||
        Object.keys(win._aether_template_manifest).length === 0 ||
        !win._aether_bundle_hash
      ) {
        if (hasCachesApi()) {
          try {
            const cache = await caches.open(CACHE_NAME);
            const resp = await cache.match(MANIFEST_CACHE_KEY);
            if (resp) {
              const cached = await resp.json();
              const routes =
                cached && typeof cached === 'object' && cached.routes
                  ? cached.routes
                  : cached;
              win._aether_template_manifest = {
                ...(win._aether_template_manifest || {}),
                ...routes,
              };
              const cleanHash =
                (cached && typeof cached === 'object'
                  ? cached.bundle_id || cached.bundle_hash
                  : '') || '';
              if (cleanHash) {
                win._aether_bundle_hash = String(cleanHash);
              }
              adoptShellAssets(win, cached);
              console.debug(
                '💾 [Aether Offline]',
                `Loaded cached routes from Cache API (${Object.keys(win._aether_template_manifest ?? {}).length} routes)`,
              );
            }
          } catch (e) {
            console.debug(
              '💾 [Aether Offline]',
              'Error reading layout manifest from Cache API:',
              e,
            );
          }
        } else if (hasLocalStorageApi()) {
          try {
            const cachedStr = readLocalManifest();
            if (cachedStr) {
              const cached = JSON.parse(cachedStr);
              const routes =
                cached && typeof cached === 'object' && cached.routes
                  ? cached.routes
                  : cached;
              win._aether_template_manifest = {
                ...(win._aether_template_manifest || {}),
                ...routes,
              };
              const cleanHash =
                (cached && typeof cached === 'object'
                  ? cached.bundle_id || cached.bundle_hash
                  : '') || '';
              if (cleanHash) {
                win._aether_bundle_hash = String(cleanHash);
              }
              adoptShellAssets(win, cached);
              console.debug(
                '💾 [Aether Offline]',
                `Loaded cached routes from storage (${Object.keys(win._aether_template_manifest ?? {}).length} routes)`,
              );
            }
          } catch (e) {
            console.debug(
              '💾 [Aether Offline]',
              'Error reading layout manifest from storage:',
              e,
            );
          }
        }
      }

      if (
        !bundleUrl ||
        (typeof navigator !== 'undefined' && navigator.onLine === false)
      ) {
        return win._aether_template_manifest || {};
      }

      const targetHash =
        bundleUrl.match(/bundle[._]web\.([a-f0-9]+)\.json/i)?.[1] || '';
      const currentHash = win._aether_bundle_hash;
      const hasRoutes =
        win._aether_template_manifest &&
        Object.keys(win._aether_template_manifest).length > 0;

      // Fast-path: If Cache API already holds this exact bundle hash, skip redundant network re-download
      if (
        hasRoutes &&
        targetHash &&
        currentHash &&
        targetHash === currentHash
      ) {
        win._aether_bundle_url = bundleUrl;
        if (isBackgroundActivityPermitted()) {
          const pending: Array<[string, OfflineRouteRecord]> = [];
          for (const [k, entry] of Object.entries(
            win._aether_template_manifest ?? {},
          )) {
            if (isReferenceRouteEntry(entry)) pending.push([k, entry]);
          }
          if (pending.length > 0) {
            await Promise.all(
              pending.map(([k, ref]) => hydrateEagerRouteEntry(k, ref)),
            );
          }
          await prewarmEagerRoutes(win._aether_template_manifest);
        }
        if (lastLoggedHash !== targetHash) {
          lastLoggedHash = targetHash;
          console.debug(
            '💾 [Aether Offline]',
            `Cached bundle is up-to-date (${Object.keys(win._aether_template_manifest ?? {}).length} routes, hash: ${targetHash}, skipping re-download)`,
          );
        }
        return win._aether_template_manifest ?? {};
      }

      // 2. Check Data Saver before downloading full bundle
      if (!isBackgroundActivityPermitted()) {
        console.debug(
          '💾 [Aether Offline]',
          'Data Saver or 2G connection detected; skipping eager bundle download.',
        );
        return win._aether_template_manifest || {};
      }

      if (currentHash && targetHash && currentHash !== targetHash) {
        console.debug(
          '💾 [Aether Offline]',
          `🔄 Bundle hash changed (cached: ${currentHash} -> server: ${targetHash}). Syncing new bundle...`,
        );
      } else {
        console.debug(
          '💾 [Aether Offline]',
          `⬇️ Downloading offline bundle from "${bundleUrl}"...`,
        );
      }

      // 3. Fetch eager bundle from network
      try {
        const fetchFn = win.Aether?.fetch || fetch;
        const res = await fetchFn(bundleUrl, {enableOfflineFallback: false});
        if (res.ok && verifyRouteResponse(res, ['application/json'])) {
          const bundleData = await res.json();
          const routes =
            bundleData && typeof bundleData === 'object' && bundleData.routes
              ? bundleData.routes
              : bundleData;
          if (
            bundleData &&
            typeof bundleData === 'object' &&
            bundleData.sublayouts &&
            typeof bundleData.sublayouts === 'object'
          ) {
            win._aether_sublayout_manifest = {
              ...(win._aether_sublayout_manifest || {}),
              ...bundleData.sublayouts,
            };
          }
          const {merged, toHydrate} = mergeBundleRoutes(
            win._aether_template_manifest || {},
            routes || {},
          );
          win._aether_template_manifest = merged;
          win._aether_bundle_url = bundleUrl;
          if (bundleData && typeof bundleData === 'object') {
            win._aether_shell_assets = undefined;
            adoptShellAssets(win, bundleData);
          }

          const cleanHash =
            (bundleData && typeof bundleData === 'object'
              ? bundleData.bundle_id || bundleData.bundle_hash
              : '') ||
            targetHash ||
            '';
          if (cleanHash) {
            win._aether_bundle_hash = String(cleanHash);
          }

          await persistOfflineManifest(
            win._aether_template_manifest,
            cleanHash,
          );
          if (toHydrate.length > 0) {
            await Promise.all(
              toHydrate.map(([k, ref]) => hydrateEagerRouteEntry(k, ref)),
            );
          }
          await prewarmEagerRoutes(win._aether_template_manifest);
          console.debug(
            '💾 [Aether Offline]',
            `✨ Successfully synced ${Object.keys(routes || {}).length} routes to Cache API (hash: ${cleanHash || 'n/a'})`,
          );
          return win._aether_template_manifest ?? {};
        }
      } catch (err) {
        console.debug(
          '💾 [Aether Offline]',
          'Failed to fetch eager layout bundle from network:',
          err,
        );
      }
      return win._aether_template_manifest || {};
    } finally {
      manifestInFlightPromise = null;
    }
  })();

  return manifestInFlightPromise;
}

export async function getOfflineLayout(cleanPath: string): Promise<any | null> {
  const win = window as any;
  const canonicalRoute = normalizeRouteKey(cleanPath);

  // Fast path: In-Memory template manifest (0 ns)
  if (win._aether_template_manifest) {
    let entry =
      win._aether_template_manifest[canonicalRoute] ||
      win._aether_template_manifest[cleanPath];
    if (
      isReferenceRouteEntry(entry) &&
      (typeof navigator === 'undefined' || navigator.onLine !== false)
    ) {
      entry = await hydrateEagerRouteEntry(canonicalRoute, entry);
      void prewarmRouteAssets(entry);
    }
    if (isHydratedRouteEntry(entry)) {
      const layoutObj =
        typeof entry === 'string'
          ? {
              route: canonicalRoute,
              html_content: entry,
              page_title: 'Offline App',
            }
          : JSON.parse(JSON.stringify(entry));
      return layoutObj;
    }
  }

  const manifest = await ensureTemplateManifest();
  let entry: OfflineRouteValue | null | undefined =
    manifest[canonicalRoute] || manifest[cleanPath];
  if (
    isReferenceRouteEntry(entry) &&
    (typeof navigator === 'undefined' || navigator.onLine !== false)
  ) {
    entry = await hydrateEagerRouteEntry(canonicalRoute, entry);
    void prewarmRouteAssets(entry);
  }
  if (!isHydratedRouteEntry(entry)) return null;

  const layoutObj =
    typeof entry === 'string'
      ? {route: canonicalRoute, html_content: entry, page_title: 'Offline App'}
      : JSON.parse(JSON.stringify(entry));

  if (layoutObj.telemetry) {
    layoutObj.telemetry = {
      ...layoutObj.telemetry,
      tier: 0,
      sub_tier: 'Client Disk',
    };
  } else {
    layoutObj.telemetry = {
      format: 'TSX',
      tier: 0,
      sub_tier: 'Client Disk',
      latency: {compile_us: 0, io_us: 0},
      payload: {egress_bytes: 0, raw_egress_bytes: 0},
      tree: {node_count: 0, tree_depth: 0},
    };
  }
  return layoutObj;
}

/**
 * Persists a hydrated route payload to the in-memory and persistent offline
 * cache unless `offlineMode` (or `layoutPayload.offline_mode`) is `"none"` or
 * `"never"`.
 */
export function saveRouteToOfflineCache(
  route: string,
  layoutPayload: OfflineRouteValue,
  offlineMode?: string,
): void {
  const rec =
    typeof layoutPayload === 'object' && layoutPayload ? layoutPayload : null;
  const effectiveMode = offlineMode ?? rec?.offline_mode;
  if (effectiveMode === 'never' || effectiveMode === 'none') {
    return; // Strict opt-out from persistent caching
  }
  const canonicalRoute = normalizeRouteKey(route) || route;
  const serializablePayload = toSerializablePayload(layoutPayload);
  const win = window as unknown as OfflineWindow;
  win._aether_template_manifest = win._aether_template_manifest || {};
  win._aether_template_manifest[canonicalRoute] = serializablePayload;
  if (route && route !== canonicalRoute) {
    win._aether_template_manifest[route] = serializablePayload;
  }

  const currentHash = win._aether_bundle_hash || win._aether_bundle_id || '';

  if (hasCachesApi()) {
    caches
      .open(CACHE_NAME)
      .then(async (cache) => {
        let existingManifest: Record<string, any> = {};
        let effectiveHash = currentHash;
        let existingShell: unknown = undefined;
        try {
          const existingResp = await cache.match(MANIFEST_CACHE_KEY);
          if (existingResp) {
            const existingData = await existingResp.json();
            if (existingData && typeof existingData === 'object') {
              existingManifest = existingData.routes || existingData;
              existingShell = existingData.shell_assets;
              if (!effectiveHash) {
                effectiveHash =
                  existingData.bundle_id || existingData.bundle_hash || '';
              }
            }
          }
        } catch (_) {}

        const mergedRoutes = {
          ...existingManifest,
          ...win._aether_template_manifest,
          [canonicalRoute]: serializablePayload,
        };
        win._aether_template_manifest = mergedRoutes;
        if (effectiveHash && !win._aether_bundle_hash) {
          win._aether_bundle_hash = effectiveHash;
        }

        if (existingShell) adoptShellAssets(win, {shell_assets: existingShell});
        const cachePayload = {
          bundle_id: effectiveHash,
          bundle_hash: effectiveHash,
          routes: mergedRoutes,
          shell_assets: win._aether_shell_assets,
          timestamp: Date.now(),
        };

        await cache.put(
          MANIFEST_CACHE_KEY,
          new Response(JSON.stringify(cachePayload), {
            headers: {'Content-Type': 'application/json'},
          }),
        );
      })
      .catch(() => {});
  } else if (hasLocalStorageApi()) {
    try {
      let existingManifest: Record<string, any> = {};
      let effectiveHash = currentHash;
      const cachedStr = readLocalManifest();
      if (cachedStr) {
        const existingData = JSON.parse(cachedStr);
        if (existingData && typeof existingData === 'object') {
          existingManifest = existingData.routes || existingData;
          if (!effectiveHash) {
            effectiveHash =
              existingData.bundle_id || existingData.bundle_hash || '';
          }
        }
      }
      const mergedRoutes = {
        ...existingManifest,
        ...win._aether_template_manifest,
        [canonicalRoute]: serializablePayload,
      };
      win._aether_template_manifest = mergedRoutes;
      if (effectiveHash && !win._aether_bundle_hash) {
        win._aether_bundle_hash = effectiveHash;
      }
      writeLocalManifest(
        JSON.stringify({
          bundle_id: effectiveHash,
          bundle_hash: effectiveHash,
          routes: mergedRoutes,
          shell_assets: win._aether_shell_assets,
          timestamp: Date.now(),
        }),
      );
    } catch (e) {}
  }
}

export function getHeaders(urlStr: string): Record<string, string> {
  const win = window as any;
  const canonicalRoute = normalizeRouteKey(urlStr);
  const manifest = win._aether_template_manifest || {};
  const cached = canonicalRoute
    ? manifest[canonicalRoute] || manifest[urlStr]
    : manifest[urlStr];

  const headers: Record<string, string> = {};
  if (win._aether_bundle_hash) {
    headers['X-Aether-Client-Bundle-Id'] = win._aether_bundle_hash;
  }
  if (win._aether_bundle_url) {
    headers['X-Aether-Bundle-Url'] = win._aether_bundle_url;
  }
  // The validator is the ETag stored with the payload (salted by the server
  // build); the bare content hash is not sent.
  if (
    cached &&
    typeof cached === 'object' &&
    typeof cached.etag === 'string' &&
    cached.etag &&
    cached.html_content &&
    cached.html_content.trim() !== ''
  ) {
    headers['If-None-Match'] = cached.etag;
  }
  return headers;
}

/**
 * Initializes the offline caching plugin and wraps `window.Aether.fetch`.
 */
export function initOffline(_ctx?: unknown): void {
  const win = window as any;

  if (
    typeof win.Aether?.fetch === 'function' &&
    !win.Aether.fetch.__ae_offline
  ) {
    const innerFetch = win.Aether.fetch.bind(win.Aether);
    const wrappedFetch = async (
      input: RequestInfo | URL,
      init?: RequestInit & {enableOfflineFallback?: boolean},
    ): Promise<Response> => {
      const urlStr =
        typeof input === 'string'
          ? input
          : input instanceof URL
            ? input.toString()
            : (input as Request)?.url || '';
      const reqInit: RequestInit & {enableOfflineFallback?: boolean} = {
        ...(init ?? {}),
      };
      const headers: Record<string, string> = {...getHeaders(urlStr)};
      if (reqInit.headers) {
        if (
          typeof Headers !== 'undefined' &&
          reqInit.headers instanceof Headers
        ) {
          reqInit.headers.forEach((v, k) => {
            headers[k] = v;
          });
        } else if (Array.isArray(reqInit.headers)) {
          for (const [k, v] of reqInit.headers) headers[k] = v;
        } else {
          Object.assign(headers, reqInit.headers as Record<string, string>);
        }
      }
      reqInit.headers = headers;
      const intercepted = await handleFetch(urlStr, reqInit);
      if (intercepted) return intercepted;
      try {
        return await innerFetch(input, reqInit);
      } catch (err) {
        const fallback = await handleFetchError(urlStr, reqInit, err);
        if (fallback) return fallback;
        throw err;
      }
    };
    (wrappedFetch as unknown as {__ae_offline?: boolean}).__ae_offline = true;
    win.Aether.fetch = wrappedFetch;
  }

  // Resolve eager bundle URL from script tag or window context
  const bundleScript = document.getElementById(AE.ID_BUNDLE_URL);
  const rawBundleUrl = bundleScript?.textContent || win.Aether?.bundleUrl;
  const bundleUrl = rawBundleUrl?.trim().replace(/^["']|["']$/g, '');

  // Pre-fetch the eager bundle during browser idle periods (non-blocking),
  // then hand the offline worker (when the app enables it) what to keep.
  const idleTask = bundleUrl
    ? () =>
        ensureTemplateManifest(bundleUrl).then((manifest) =>
          syncOfflineWorker(manifest),
        )
    : () => syncOfflineWorker(win._aether_template_manifest);
  const idleWin =
    typeof window !== 'undefined' ? (window as unknown as OfflineWindow) : null;
  if (idleWin && typeof idleWin.requestIdleCallback === 'function') {
    idleWin.requestIdleCallback(() => void idleTask(), {timeout: 3000});
  } else {
    setTimeout(() => void idleTask(), 1500);
  }
}

/** The worker-container subset the offline plugin uses. */
interface OfflineWorkerContainer {
  register(url: string, options: {scope: string}): Promise<unknown>;
  getRegistration?(scope?: string): Promise<
    | {
        active?: {scriptURL?: string} | null;
        unregister?(): Promise<boolean>;
      }
    | undefined
  >;
  ready: Promise<{active?: {postMessage(msg: unknown): void} | null}>;
}

function workerContainer(): OfflineWorkerContainer | null {
  if (typeof navigator === 'undefined') return null;
  const container = (navigator as {serviceWorker?: OfflineWorkerContainer})
    .serviceWorker;
  if (!container || typeof container.register !== 'function') return null;
  if (
    typeof window !== 'undefined' &&
    (window as {isSecureContext?: boolean}).isSecureContext === false
  ) {
    return null;
  }
  return container;
}

/** Same-origin `pathname + search` of `raw`, or null. */
function sameOriginPath(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const origin = effectiveOrigin();
  if (!origin) return null;
  try {
    const url = new URL(raw, window.location.href);
    if (url.origin !== origin) return null;
    return `${url.pathname}${url.search}`;
  } catch (_) {
    return null;
  }
}

/**
 * What the offline worker should keep for a cold start: the bundle's shell
 * assets, every eager route's scripts and page, and the files this document
 * loaded (runtime, stylesheets, preloaded modules, icons) plus this page.
 */
export function offlineWorkerSyncLists(
  manifest: Record<string, OfflineRouteValue> | undefined,
): {assets: string[]; pages: string[]} {
  const assets = new Set<string>();
  const pages = new Set<string>();
  const addAsset = (raw: unknown) => {
    const path = typeof raw === 'string' ? sameOriginPath(raw) : null;
    if (path) assets.add(path);
  };
  const shell = (window as unknown as OfflineWindow)._aether_shell_assets;
  if (shell) {
    addAsset(shell.runtime_js);
    addAsset(shell.global_css);
    addAsset(shell.sandbox_runner_js);
    addAsset(shell.host_functions_js);
    for (const p of Array.isArray(shell.plugins) ? shell.plugins : []) {
      addAsset(p);
    }
    for (const i of Array.isArray(shell.icons) ? shell.icons : []) addAsset(i);
  }
  for (const [key, entry] of Object.entries(manifest ?? {})) {
    if (!entry || typeof entry !== 'object') continue;
    const eager =
      entry.offline_mode === 'eager' || isReferenceRouteEntry(entry);
    if (!eager) continue;
    addAsset(entry.route_script_url || entry.route_script);
    addAsset(entry.sandbox_script);
    const page = sameOriginPath(
      routeDocumentUrl(String(entry.html || entry.route || key)),
    );
    if (page) pages.add(page);
  }
  if (typeof document !== 'undefined') {
    document.querySelectorAll('script[src]').forEach((el) => {
      addAsset(el.getAttribute('src'));
    });
    document
      .querySelectorAll(
        'link[rel="stylesheet"][href], link[rel="modulepreload"][href], link[rel~="icon"][href], link[rel="apple-touch-icon"][href], link[rel="manifest"][href]',
      )
      .forEach((el) => addAsset(el.getAttribute('href')));
    const here = sameOriginPath(window.location.href);
    if (here) pages.add(here);
  }
  return {assets: [...assets], pages: [...pages]};
}

/**
 * Registers the offline worker (`offline.service_worker`) under the shared
 * script URL (sw_url.ts) and tells it what to keep. On an app that no longer
 * enables it, retires a worker an earlier version registered.
 */
async function syncOfflineWorker(
  manifest: Record<string, OfflineRouteValue> | undefined,
): Promise<void> {
  const container = workerContainer();
  if (!container) return;
  try {
    if (!offlineWorkerEnabled()) {
      await retireOfflineWorker(container);
      return;
    }
    if (typeof navigator !== 'undefined' && navigator.onLine === false) return;
    await container.register(
      trustedScriptURL(serviceWorkerScriptUrl({offline: true})) as string,
      {scope: serviceWorkerScope()},
    );
    const registration = await container.ready;
    const worker = registration?.active;
    if (!worker || typeof worker.postMessage !== 'function') return;
    const win = window as unknown as OfflineWindow;
    worker.postMessage({
      type: 'aether:offline_sync',
      bundleHash: win._aether_bundle_hash || win._aether_bundle_id || '',
      ...offlineWorkerSyncLists(manifest),
    });
  } catch (_) {}
}

/**
 * A worker registered with `offline=1` by an earlier config that this page's
 * config no longer asks for: re-registered without it when push notifications
 * still need a worker (which also drops its caches on activation), else
 * unregistered, and its caches deleted.
 */
async function retireOfflineWorker(
  container: OfflineWorkerContainer,
): Promise<void> {
  if (typeof container.getRegistration !== 'function') return;
  const registration = await container.getRegistration(serviceWorkerScope());
  const script = registration?.active?.scriptURL || '';
  if (!/[?&]offline=1\b/.test(script)) return;
  const pushNeedsWorker =
    typeof document !== 'undefined' &&
    !!document.getElementById(AE.ID_NOTIFICATIONS);
  if (pushNeedsWorker) {
    await container.register(
      trustedScriptURL(
        serviceWorkerScriptUrl({
          foregroundAction: foregroundPushAction(),
          offline: false,
        }),
      ) as string,
      {scope: serviceWorkerScope()},
    );
  } else if (typeof registration?.unregister === 'function') {
    await registration.unregister();
  }
  await deleteWorkerCaches();
}

async function deleteWorkerCaches(): Promise<void> {
  if (!hasCachesApi()) return;
  try {
    await caches.delete(OFFLINE_PAGES_CACHE);
    await caches.delete(OFFLINE_ASSETS_CACHE);
  } catch (_) {}
}

/**
 * Deletes everything this app keeps for offline use on this device: the
 * in-page route cache, queued offline actions and, when present, the offline
 * worker's caches. For a
 * sign-out, so the next user of the device never sees the last one's pages.
 */
export async function clearOfflineData(): Promise<void> {
  const win = window as unknown as OfflineWindow;
  win._aether_template_manifest = {};
  win._aether_bundle_hash = undefined;
  // Queued offline actions too: never sent for the next user of the device.
  const rpc = (
    window as unknown as {
      AetherPlugins?: {rpc?: {clearOfflineActionQueue?: () => Promise<void>}};
    }
  ).AetherPlugins?.rpc;
  if (typeof rpc?.clearOfflineActionQueue === 'function') {
    try {
      await rpc.clearOfflineActionQueue();
    } catch (_) {}
  }
  if (hasCachesApi()) {
    try {
      await caches.delete(CACHE_NAME);
    } catch (_) {}
  }
  if (hasLocalStorageApi()) {
    try {
      localStorage.removeItem(LOCAL_MANIFEST_KEY);
      localStorage.removeItem(LEGACY_LOCAL_MANIFEST_KEY);
    } catch (_) {}
  }
  const container = workerContainer();
  if (container) {
    try {
      const registration = await container.getRegistration?.('/');
      (
        registration?.active as {postMessage?(msg: unknown): void} | undefined
      )?.postMessage?.({type: 'aether:offline_clear'});
    } catch (_) {}
  }
  await deleteWorkerCaches();
}

/** JSON for a `<script type="application/json">` body: `<` never closes it. */
function jsonInScript(value: unknown): string {
  return JSON.stringify(value).replace(/</g, '\\u003c');
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/**
 * A stored payload as the response the network would have given: the trust
 * decision recorded with it (from the header of the fetch that stored it, or
 * from the bundle) travels in the trust header, so the consumer has one
 * header-only path for live and replayed payloads alike.
 */
export function offlineResponse(offlineData: OfflineRouteValue): Response {
  const isHtml = isHydratedRouteEntry(offlineData);
  const rec =
    typeof offlineData === 'object' && offlineData ? offlineData : null;
  const headers: Record<string, string> = {
    'Content-Type': isHtml ? 'text/html; charset=utf-8' : 'application/json',
    'X-Aether-Offline': 'true',
    [AE.HEADER_TRUST]: rec && rec.is_trusted === true ? '1' : '0',
  };
  if (rec && typeof rec.etag === 'string' && rec.etag) {
    headers['ETag'] = rec.etag;
  }
  if (rec && typeof rec.route === 'string' && rec.route) {
    headers[AE.HEADER_ROUTE] = rec.route;
  }
  if (rec && isRouteScriptUrl(rec.route_script_url)) {
    headers['Link'] = `<${rec.route_script_url}>; rel=modulepreload`;
  }
  if (!isHtml) {
    return new Response(JSON.stringify(offlineData), {status: 200, headers});
  }
  const htmlContent =
    typeof offlineData === 'string' ? offlineData : rec?.html_content || '';
  const manifestJson = rec
    ? jsonInScript({
        route: rec.route,
        lfh: rec.lfh,
        revalidate_seconds: rec.revalidate_seconds,
      })
    : '{}';
  const systemObj: Record<string, unknown> = {};
  if (rec) {
    systemObj.is_trusted = rec.is_trusted === true;
    if (rec.locale) systemObj.locale = rec.locale;
    if (rec.html_dir) systemObj.dir = rec.html_dir;
    if (isRouteScriptUrl(rec.sandbox_script)) {
      systemObj.sandbox_script = rec.sandbox_script;
    }
    if (rec.messages && typeof rec.messages === 'object') {
      systemObj.messages = rec.messages;
    }
  }
  const systemJson = jsonInScript(systemObj);
  const state = snapshotDynamicState(rec?.dynamic_state);
  const stateJson = state ? jsonInScript(state) : '';
  const resourcesJson =
    rec?.resources !== undefined ? jsonInScript(rec.resources) : '';
  const offlineModeJson =
    typeof rec?.offline_mode === 'string' && rec.offline_mode
      ? jsonInScript(rec.offline_mode)
      : '';
  const styleTag =
    typeof rec?.style_hash === 'string' && rec.style_hash
      ? `<style id="${AE.ID_STYLES}" ${AE.ATTR_STYLES}="${escapeHtml(rec.style_hash)}">${String(rec.style_content || '').replace(/<\/style/gi, '<\\/style')}</style>`
      : '';
  const htmlLangAttr = rec?.html_lang
    ? ` lang="${escapeHtml(String(rec.html_lang))}"`
    : '';
  const htmlDirAttr = rec?.html_dir
    ? ` dir="${escapeHtml(String(rec.html_dir))}"`
    : '';
  const body =
    `<!DOCTYPE html><html${htmlLangAttr}${htmlDirAttr}><head><title>${escapeHtml(String(rec?.page_title || ''))}</title>${styleTag}</head><body>` +
    (htmlContent.includes('id="ae-root"') ||
    htmlContent.includes("id='ae-root'")
      ? htmlContent
      : `<main id="ae-root">${htmlContent}</main>`) +
    `<script id="${AE.ID_SYSTEM}" type="application/json">${systemJson}</script>` +
    `<script id="${AE.ID_MANIFEST}" type="application/json">${manifestJson}</script>` +
    (stateJson
      ? `<script id="${AE.ID_STATE}" type="application/json">${stateJson}</script>`
      : '') +
    (resourcesJson
      ? `<script id="${AE.ID_RESOURCES}" type="application/json">${resourcesJson}</script>`
      : '') +
    (offlineModeJson
      ? `<script id="${AE.ID_OFFLINE_MODE}" type="application/json">${offlineModeJson}</script>`
      : '') +
    `</body></html>`;
  return new Response(body, {status: 200, headers});
}

export async function handleFetch(
  urlStr: string,
  reqInit: RequestInit & {enableOfflineFallback?: boolean},
): Promise<Response | null> {
  if (
    typeof navigator !== 'undefined' &&
    !navigator.onLine &&
    reqInit.enableOfflineFallback !== false
  ) {
    const offlineData = await getOfflineLayout(urlStr);
    if (offlineData) {
      console.debug(
        '💾 [Aether Offline]',
        `Served offline response for "${urlStr}" from storage`,
      );
      return offlineResponse(offlineData);
    }
  }
  return null;
}

export async function handleFetchError(
  urlStr: string,
  reqInit: RequestInit & {enableOfflineFallback?: boolean},
  err: any,
): Promise<Response | null> {
  if (reqInit.enableOfflineFallback !== false) {
    const offlineData = await getOfflineLayout(urlStr);
    if (offlineData) {
      console.debug(
        '💾 [Aether Offline]',
        `Served offline fallback response for "${urlStr}"`,
      );
      return offlineResponse(offlineData);
    }
  }
  return null;
}

const pluginDef = {
  name: 'offline',
  init: initOffline,
  ensureTemplateManifest,
  getOfflineLayout,
  saveRouteToOfflineCache,
  getHeaders,
  handleFetch,
  handleFetchError,
  clearOfflineData,
};

const win = typeof window !== 'undefined' ? (window as any) : null;
if (win) {
  win.AetherPlugins = win.AetherPlugins || {};
  win.AetherPlugins['offline'] = pluginDef;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('offline', pluginDef);
  }
}

export default pluginDef;
