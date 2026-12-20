import {appAssetUrl} from '../app_base';
import {AE, StateWriteSource} from '../constants';
import {typedEntityKey} from '../entity_key';
import {installAetherFetch} from '../fetch';
import {
  actionFailure,
  ERROR_STATUS_SUFFIX,
  httpError,
  httpErrorMessage,
} from '../http_errors';
import {
  appendOutbox,
  clearOutbox,
  dropLegacyQueue,
  isQueueableActionUrl,
  newOutboxId,
  offlineQueuePatterns,
  OutboxEntry,
  readOutbox,
  updateOutbox,
  withOutboxLock,
} from '../outbox';
import {
  appendQueryParams,
  applyStateDeltaViaStatePlugin,
  filterActionRequestHeaders,
  isRpcAllowed,
  isRuntimeRouteTrusted,
} from './common';

const ACTION_OPTS = {source: StateWriteSource.ServerAction};
const RESP_OPTS = {source: StateWriteSource.ServerResponse};

// The client-header `Aether.fetch` this plugin's requests go through.
installAetherFetch();
export {isRpcAllowed};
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

export interface AetherResourceSpec {
  id: string;
  fetchUrl: string;
  fetchUrlExpr?: string;
  enabledExpr?: string;
  staleTimeMs?: number;
  revalidateOnFocus?: boolean;
  loadingKey?: string;
  errorKey?: string;
  tags?: string[];
  enabled?: boolean;
  appendKey?: string;
  cursorKey?: string;
  pageSize?: number;
  maxRetries?: number;
  retryBackoffMs?: number;
  persistMode?: string | number;
  /**
   * Set for an entity-set resource (`Resource.entity_type`): each row of a
   * list body is normalized into the entity store as `entityType:<row id>` and
   * the set `id` lists those keys. A plain resource has none and its body is
   * only written to state.
   */
  entityType?: string;
}
export type ResourceSpec = AetherResourceSpec;

// Deltas go straight to the state plugin (common.ts). This plugin used to
// define its own forwarder to `Aether.applyStateDelta` and also install that
// forwarder *as* `Aether.applyStateDelta`, so every call recursed into itself.
const applyStateDelta = applyStateDeltaViaStatePlugin;

class ResourceTagRegistry {
  private tagIndex = new Map<string, Set<string>>();
  private resourceSpecs = new Map<string, ResourceSpec>();

  register(spec: ResourceSpec): void {
    this.resourceSpecs.set(spec.id, spec);
    for (const tag of spec.tags ?? []) {
      if (!this.tagIndex.has(tag)) {
        this.tagIndex.set(tag, new Set());
      }
      this.tagIndex.get(tag)!.add(spec.id);
    }
  }

  /**
   * Resources an invalidation `pattern` covers: its id or one of its tags
   * matches the pattern as a glob anchored at both ends, in which `*` is the
   * only wildcard and everything else matches itself. An empty pattern matches
   * nothing. The rule Android and iOS share
   * (`StateStore::invalidation_matches_resource` in the core), for trusted and
   * untrusted routes alike.
   */
  getMatchedResourceIds(pattern: string): string[] {
    const matched = new Set<string>();
    if (!pattern) return [];
    const regex = new RegExp(
      '^' +
        pattern
          .split('*')
          .map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
          .join('.*') +
        '$',
      's',
    );
    for (const id of this.resourceSpecs.keys()) {
      if (regex.test(id)) matched.add(id);
    }
    for (const [tag, resIds] of this.tagIndex.entries()) {
      if (regex.test(tag)) {
        resIds.forEach((id) => matched.add(id));
      }
    }
    return Array.from(matched);
  }

  getSpec(id: string): ResourceSpec | undefined {
    return this.resourceSpecs.get(id);
  }

  allSpecs(): IterableIterator<ResourceSpec> {
    return this.resourceSpecs.values();
  }
}

export const tagRegistry = new ResourceTagRegistry();

// ---------------------------------------------------------------------------
// Conditional Request Cache (ETag / If-None-Match)
// ---------------------------------------------------------------------------

/** Suffix under which a resource's ETag is persisted alongside its payload. */
const ETAG_KEY_SUFFIX = '::etag';

/**
 * Last-seen validator and payload per resource, keyed by (id, URL): the URL
 * actually fetched, query string and page size included (STATE_SEMANTICS.md
 * §3). A validator is only ever sent back to -- and a 304 only ever answered
 * with the body of -- the URL it came from.
 *
 * Resources that opt into a storage adapter persist both across reloads (under
 * `storageCacheKey`); this map covers everything else, so a resource still
 * revalidates rather than re-downloading within a single session. Append
 * resources are never cached: replaying a page would append it twice.
 */
interface CachedResource {
  payload?: any;
  etag?: string;
  fetchedAt?: number;
}
const resourceCache = new Map<string, Map<string, CachedResource>>();
const lastEvaluatedUrls = new Map<string, string>();
let stateWatcherInstalled = false;

function cachedResource(id: string, url: string): CachedResource | undefined {
  return resourceCache.get(id)?.get(url);
}

function cacheResource(id: string, url: string, entry: CachedResource): void {
  let byUrl = resourceCache.get(id);
  if (!byUrl) resourceCache.set(id, (byUrl = new Map()));
  byUrl.set(url, {...byUrl.get(url), ...entry});
}

/**
 * Clears all cached resource payloads, validators, and evaluated URLs
 * (`STATE_SEMANTICS.md` §22 Rule 4: atomic account-change reset).
 */
export function clearResourceCache(): void {
  resourceCache.clear();
  lastEvaluatedUrls.clear();
  try {
    if (typeof localStorage !== 'undefined') {
      const toRemove: string[] = [];
      for (let i = 0; i < localStorage.length; i++) {
        const k = localStorage.key(i);
        if (k?.startsWith('aether_res:')) {
          toRemove.push(k);
        }
      }
      for (const k of toRemove) {
        localStorage.removeItem(k);
      }
    }
  } catch (_) {}
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const live = win?.Aether?._liveState ?? win?.Aether?.state;
  if (live && typeof live === 'object') {
    for (const spec of tagRegistry.allSpecs()) {
      delete live[spec.id];
      if (spec.loadingKey) delete live[spec.loadingKey];
      if (spec.errorKey) delete live[spec.errorKey];
      if (spec.appendKey) delete live[spec.appendKey];
      if (spec.cursorKey) delete live[spec.cursorKey];
    }
  }
}

/** The storage-adapter key of a resource's payload for one URL. */
function storageCacheKey(id: string, url: string): string {
  return `${id}::${url}`;
}

async function readCachedEtag(
  id: string,
  url: string,
  storageAdapter: any,
): Promise<string | null> {
  if (storageAdapter) {
    try {
      const stored = await storageAdapter.getItem(
        storageCacheKey(id, url) + ETAG_KEY_SUFFIX,
      );
      if (typeof stored === 'string' && stored) return stored;
    } catch (_) {
      // A storage failure just means we fetch unconditionally.
    }
  }
  return cachedResource(id, url)?.etag ?? null;
}

/**
 * Evaluates the URL a spec fetches (`fetchUrlExpr` against `state` when set,
 * otherwise `fetchUrl`) plus its `pageSize`, when it has one. Returns `""`
 * when `fetchUrlExpr` evaluates to null, undefined, or empty string (which
 * treats the resource as disabled).
 */
function resourceRequestUrl(
  spec: ResourceSpec,
  win?: any,
  state?: any,
): string {
  let url = spec.fetchUrl || '';
  if (
    typeof spec.fetchUrlExpr === 'string' &&
    spec.fetchUrlExpr.trim().length > 0
  ) {
    if (typeof win?.Aether?.evalExpr !== 'function') {
      return '';
    }
    try {
      const evaluated = win.Aether.evalExpr(spec.fetchUrlExpr.trim(), state);
      url =
        evaluated === null || evaluated === undefined ? '' : String(evaluated);
    } catch {
      return '';
    }
    if (!url) return '';
  }
  if (
    url &&
    spec.pageSize &&
    !url.includes('pageSize=') &&
    !url.includes('limit=')
  ) {
    url += (url.includes('?') ? '&' : '?') + 'pageSize=' + spec.pageSize;
  }
  return url;
}

/**
 * The URL a resource request goes out to: a root-absolute app path
 * (`/resources/feed.json`, `/docs/search_index.json`) under the app's base
 * path ([appAssetUrl]), so a build hosted under a sub-path fetches its own
 * files. The canonical URL stays the resource's identity (the `allowed_rpc`
 * check, caches); server APIs (`/_aether/api/...`) are left as they are.
 */
export function resourceFetchUrl(url: string): string {
  return url.startsWith('/_aether/api/') ? url : appAssetUrl(url);
}

function isResourceSpecEnabled(
  spec: ResourceSpec,
  win: any,
  state: any,
  force: boolean,
): boolean {
  if (spec.enabled === false) return false;
  if (
    typeof spec.enabledExpr === 'string' &&
    spec.enabledExpr.trim().length > 0 &&
    !force
  ) {
    try {
      if (
        typeof win?.Aether?.evalExpr !== 'function' ||
        !win.Aether.evalExpr(spec.enabledExpr.trim(), state)
      ) {
        return false;
      }
    } catch {
      return false;
    }
  }
  if (
    typeof spec.fetchUrlExpr === 'string' &&
    spec.fetchUrlExpr.trim().length > 0 &&
    !resourceRequestUrl(spec, win, state)
  ) {
    return false;
  }
  return true;
}

function ensureResourceStateWatcher(win: any): void {
  if (stateWatcherInstalled || typeof win?.Aether?.watch !== 'function') return;
  stateWatcherInstalled = true;
  win.Aether.watch('*', (_val: unknown, changedKey: string) => {
    const state = win?.Aether?.state;
    for (const spec of tagRegistry.allSpecs()) {
      if (!spec.fetchUrlExpr && !spec.enabledExpr) continue;
      if (
        changedKey === spec.id ||
        changedKey === spec.loadingKey ||
        changedKey === spec.errorKey ||
        changedKey === spec.appendKey ||
        changedKey === spec.cursorKey
      ) {
        continue;
      }
      const enabled = isResourceSpecEnabled(spec, win, state, false);
      const nextUrl = enabled ? resourceRequestUrl(spec, win, state) : '';
      const prevUrl = lastEvaluatedUrls.get(spec.id) ?? '';
      if (nextUrl === prevUrl) continue;
      lastEvaluatedUrls.set(spec.id, nextUrl);
      if (nextUrl) {
        fetchResource(spec).catch((err) => {
          console.debug(
            `⚡ [Aether RPC] ❌ [Aether Resources] Reactive refetch failed for "${spec.id}":`,
            err,
          );
        });
      }
    }
  });
}

// ---------------------------------------------------------------------------
// Offline action queue (STATE_SEMANTICS.md §6a; storage in ../outbox.ts)
// ---------------------------------------------------------------------------

/** Statuses that ask to try the same request again later. */
function isRetryableStatus(status: number): boolean {
  return (
    status === 401 ||
    status === 408 ||
    status === 425 ||
    status === 429 ||
    status >= 500
  );
}

/** Replies asking to retry after which a queued action is given up. */
export const MAX_OFFLINE_REPLAY_ATTEMPTS = 5;

/** The dispatch options the request of a server action depends on. */
interface ActionRequestOptions {
  method?: string | number;
  rawBody?: unknown;
  headers?: unknown;
  auth?: number;
  invalidateTags?: string[];
}

/** The entity-store calls the offline queue makes. */
interface QueueEntityStore {
  renameMutation?(from: string, to: string): boolean;
  pendingEdit?(rollbackId: string): OutboxEntry['edit'];
  commitMutation?(rollbackId: string): boolean;
  rollbackMutation?(rollbackId: string): boolean;
  restorePendingEdit?(rollbackId: string, edit: unknown): void;
}

/** The page globals the offline queue uses. */
interface QueueWindow {
  location: Location;
  Aether?: {
    fetch?: (url: string, init: RequestInit) => Promise<Response>;
    entities?: {setInitialEntities?(entities: unknown): void};
  };
  AetherPlugins?: {
    entities?: {
      store?: QueueEntityStore;
      normalizedEntityStore?: QueueEntityStore;
    };
  };
  dispatchEvent?(event: Event): boolean;
}

function queueWindow(): QueueWindow | null {
  return typeof window !== 'undefined'
    ? (window as unknown as QueueWindow)
    : null;
}

interface HttpActionRequest {
  url: string;
  method: string;
  headers: Record<string, string>;
  body?: string;
  isStaticJson: boolean;
}

/**
 * The HTTP request a server action sends: method, headers (the action's own,
 * filtered, plus `X-Aether-Rollback-Id`), body, and the URL (a GET or HEAD
 * carries its parameters on the query string). Shared by the live dispatch
 * and the offline queue, which stores and later sends exactly this.
 */
function buildHttpActionRequest(
  requestUrl: string,
  bodyObj: unknown,
  options: ActionRequestOptions | undefined,
  rollbackId: string | undefined,
): HttpActionRequest {
  const rawMethod = options?.method;
  const explicitMethod =
    rawMethod === 1 || rawMethod === 'HTTP_METHOD_GET' || rawMethod === 'GET'
      ? 'GET'
      : rawMethod === 2 ||
          rawMethod === 'HTTP_METHOD_POST' ||
          rawMethod === 'POST'
        ? 'POST'
        : rawMethod === 3 ||
            rawMethod === 'HTTP_METHOD_PUT' ||
            rawMethod === 'PUT'
          ? 'PUT'
          : rawMethod === 4 ||
              rawMethod === 'HTTP_METHOD_PATCH' ||
              rawMethod === 'PATCH'
            ? 'PATCH'
            : rawMethod === 5 ||
                rawMethod === 'HTTP_METHOD_DELETE' ||
                rawMethod === 'DELETE'
              ? 'DELETE'
              : rawMethod === 6 ||
                  rawMethod === 'HTTP_METHOD_HEAD' ||
                  rawMethod === 'HEAD'
                ? 'HEAD'
                : undefined;

  const isStaticJson =
    !explicitMethod &&
    requestUrl.endsWith('.json') &&
    !requestUrl.startsWith('/_aether/api/');
  const method = explicitMethod ?? (isStaticJson ? 'GET' : 'POST');
  const hasBody =
    !isStaticJson &&
    (options?.rawBody !== undefined || (method !== 'GET' && method !== 'HEAD'));

  const headers: Record<string, string> = {
    ...(hasBody && options?.rawBody === undefined
      ? {'Content-Type': 'application/json'}
      : {}),
    ...(filterActionRequestHeaders(options?.headers) || {}),
  };
  if (rollbackId) {
    headers['X-Aether-Rollback-Id'] = rollbackId;
  }
  return {
    url:
      !hasBody && explicitMethod
        ? appendQueryParams(requestUrl, bodyObj)
        : requestUrl,
    method,
    headers,
    body: hasBody
      ? options?.rawBody !== undefined
        ? String(options.rawBody)
        : JSON.stringify(bodyObj)
      : undefined,
    isStaticJson,
  };
}

function entityStoreOf(win: QueueWindow | null): QueueEntityStore | null {
  return (
    win?.AetherPlugins?.entities?.store ??
    win?.AetherPlugins?.entities?.normalizedEntityStore ??
    null
  );
}

function currentRoutePath(): string {
  return typeof window !== 'undefined' ? window.location.pathname : '';
}

/** Publishes the queue's length as `sys.offline.pending`. */
function publishOfflinePending(count: number): void {
  applyStateDelta({[AE.KEY_SYS_OFFLINE_PENDING]: count}, {allowSys: true});
}

/**
 * Keeps an action the device could not send (STATE_SEMANTICS.md §6a): the
 * request exactly as built, the dispatching route's trust (a replay never
 * gains credentials the action did not have) and its pending optimistic
 * entity edit, which stays applied and is re-applied after a reload. Returns
 * false (the caller fails the action as offline) for a GET / HEAD, which
 * changes nothing worth replaying, or when nothing could be stored.
 */
async function enqueueOfflineAction(
  requestUrl: string,
  payload: unknown,
  options: ActionRequestOptions | undefined,
  rollbackId: string | undefined,
  isTrusted: boolean,
): Promise<boolean> {
  const id = newOutboxId();
  // One frame per queued action: actions reuse their compiled rollback id.
  const store = entityStoreOf(queueWindow());
  let entryRollbackId: string | undefined = undefined;
  if (
    rollbackId &&
    store?.renameMutation?.(rollbackId, `${rollbackId}#${id}`)
  ) {
    entryRollbackId = `${rollbackId}#${id}`;
  }
  const req = buildHttpActionRequest(requestUrl, payload, options, rollbackId);
  if (req.method === 'GET' || req.method === 'HEAD') {
    if (entryRollbackId && rollbackId) {
      store?.renameMutation?.(entryRollbackId, rollbackId);
    }
    return false;
  }
  const entry: OutboxEntry = {
    id,
    url: req.url,
    method: req.method,
    headers: req.headers,
    body: req.body,
    endpointAuth: Number(options?.auth ?? 0),
    trusted: isTrusted,
    route: currentRoutePath(),
    rollbackId: entryRollbackId,
    edit: entryRollbackId
      ? (store?.pendingEdit?.(entryRollbackId) ?? null)
      : null,
    invalidateTags: Array.isArray(options?.invalidateTags)
      ? options.invalidateTags
      : undefined,
    createdAt: Date.now(),
    attempts: 0,
  };
  const stored = await appendOutbox(entry);
  if (!stored) {
    if (entryRollbackId && rollbackId) {
      store?.renameMutation?.(entryRollbackId, rollbackId);
    }
    return false;
  }
  publishOfflinePending((await readOutbox()).length);
  console.debug(
    `⚡ [Aether RPC] Offline: queued ${entry.method} ${requestUrl} for replay.`,
  );
  return true;
}

type ReplayOutcome = 'sent' | 'retry' | 'rejected';

/** Sends one queued action and applies the outcome. */
async function replayOfflineAction(entry: OutboxEntry): Promise<ReplayOutcome> {
  const win = queueWindow();
  const fetchFn = win?.Aether?.fetch || fetch;
  const init: RequestInit & {
    enableOfflineFallback: boolean;
    aetherAuth: {kind: string; endpointAuth: number; trusted: boolean};
  } = {
    method: entry.method,
    headers: {...entry.headers, 'Idempotency-Key': entry.id},
    body: entry.body,
    enableOfflineFallback: false,
    aetherAuth: {
      kind: 'server_action',
      endpointAuth: entry.endpointAuth,
      trusted: entry.trusted,
    },
  };
  if (!entry.trusted) init.credentials = 'omit';
  let res: Response;
  try {
    res = await fetchFn(entry.url, init);
  } catch (_) {
    return 'retry';
  }
  const store = entityStoreOf(win);
  if (res.ok) {
    if (entry.rollbackId) store?.commitMutation?.(entry.rollbackId);
    let json: unknown = null;
    try {
      const text = await res.text();
      json = text ? JSON.parse(text) : null;
    } catch (_) {
      json = null;
    }
    if (json && typeof json === 'object') {
      if (entry.route === currentRoutePath()) {
        // Still on the dispatching route: its state envelope applies.
        applyServerActionBody(json, true, true);
      } else {
        // Elsewhere, only the app-wide entity store takes the reply.
        const body = json as {
          initial_entities?: unknown;
          initialEntities?: unknown;
        };
        const entities = body.initial_entities || body.initialEntities;
        if (entities && entry.trusted) {
          win?.Aether?.entities?.setInitialEntities?.(entities);
        }
      }
    }
    for (const tag of entry.invalidateTags ?? []) invalidateResources(tag);
    return 'sent';
  }
  if (
    isRetryableStatus(res.status) &&
    entry.attempts + 1 < MAX_OFFLINE_REPLAY_ATTEMPTS
  ) {
    entry.attempts += 1;
    return 'retry';
  }
  // A final answer (409, 412, 422, ...): the edit never happened.
  if (entry.rollbackId) store?.rollbackMutation?.(entry.rollbackId);
  let path = entry.url;
  try {
    path = new URL(entry.url, win?.location?.href).pathname;
  } catch (_) {}
  const rejected = {url: path, status: res.status};
  applyStateDelta({[AE.KEY_SYS_OFFLINE_REJECTED]: rejected}, {allowSys: true});
  try {
    win?.dispatchEvent?.(
      new CustomEvent('aether:offline_action_rejected', {detail: rejected}),
    );
  } catch (_) {}
  console.debug(
    `⚡ [Aether RPC] Queued ${entry.method} ${path} rejected with HTTP ${res.status}; its edit was rolled back.`,
  );
  return 'rejected';
}

let flushInFlight: Promise<void> | null = null;

/**
 * Sends the queued actions in order while the device is online. Stops at the
 * first one that cannot be sent yet (network failure, or a reply asking to
 * retry), so later actions never overtake it. One tab drains at a time.
 */
export function flushOfflineActionQueue(): Promise<void> {
  if (typeof navigator !== 'undefined' && navigator.onLine === false) {
    return Promise.resolve();
  }
  if (flushInFlight) return flushInFlight;
  flushInFlight = (async () => {
    try {
      await withOutboxLock(
        'aether-offline-drain',
        async () => {
          const entries = await readOutbox();
          for (const entry of entries) {
            const outcome = await replayOfflineAction(entry);
            if (outcome === 'retry') {
              await updateOutbox((list) =>
                list.map((e) =>
                  e.id === entry.id ? {...e, attempts: entry.attempts} : e,
                ),
              );
              break;
            }
            await updateOutbox((list) => list.filter((e) => e.id !== entry.id));
          }
          publishOfflinePending((await readOutbox()).length);
        },
        true,
      );
    } catch (e) {
      console.debug('⚡ [Aether RPC] ⚠️ Offline action replay failed:', e);
    } finally {
      flushInFlight = null;
    }
  })();
  return flushInFlight;
}

/**
 * Discards every queued action and rolls back their edits in this page (an
 * account change, or `clearOfflineData()` on sign-out): a queued request must
 * never be sent under another account.
 */
export async function clearOfflineActionQueue(): Promise<void> {
  const store = entityStoreOf(queueWindow());
  for (const entry of await readOutbox()) {
    if (entry.rollbackId) store?.rollbackMutation?.(entry.rollbackId);
  }
  await clearOutbox();
  publishOfflinePending(0);
}

/** How many actions wait in the queue. */
export async function pendingOfflineActionCount(): Promise<number> {
  return (await readOutbox()).length;
}

let offlineQueueBooted = false;

/**
 * Once per document: re-applies queued actions' optimistic edits (a reload
 * lost them), publishes `sys.offline.pending`, and sends the queue if online.
 * Runs after the plugins initialize, so the entity store holds the page's own
 * entities first and the restored edits rebase over them.
 */
async function bootOfflineQueue(): Promise<void> {
  if (offlineQueueBooted) return;
  offlineQueueBooted = true;
  dropLegacyQueue();
  const entries = await readOutbox();
  if (!entries.length) {
    // Bindings of `sys.offline.pending` read 0, not undefined, in an app
    // that queues actions.
    if (offlineQueuePatterns().length) publishOfflinePending(0);
    return;
  }
  const store = entityStoreOf(queueWindow());
  for (const entry of entries) {
    if (entry.rollbackId && entry.edit) {
      store?.restorePendingEdit?.(entry.rollbackId, entry.edit);
    }
  }
  publishOfflinePending(entries.length);
  await flushOfflineActionQueue();
}

if (typeof window !== 'undefined') {
  window.addEventListener('online', () => void flushOfflineActionQueue());
  if (typeof document !== 'undefined') {
    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'visible') {
        void flushOfflineActionQueue();
      }
    });
    const boot = () => setTimeout(() => void bootOfflineQueue(), 0);
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', boot, {once: true});
    } else {
      boot();
    }
  }
}

// ---------------------------------------------------------------------------
// Unified Resource Fetching (supports raw fetch function or ResourceSpec)
// ---------------------------------------------------------------------------

export async function fetchResource(
  specOrKey: ResourceSpec | string,
  urlOrFetchFn?: string | (() => Promise<any>),
  forceRefetch?: boolean,
): Promise<any> {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const state = win?.Aether?.state;

  // 1. Simple client fetch or registered ResourceSpec ID
  if (typeof specOrKey === 'string') {
    const resourceKey = specOrKey;
    const registeredSpec =
      tagRegistry.getSpec(resourceKey) ||
      win?.[AE.EXPANDO_RESOURCES]?.[resourceKey];
    if (typeof urlOrFetchFn === 'function') {
      if (state) {
        state[`${resourceKey}_loading`] = true;
        state[`${resourceKey}_error`] = null;
      }
      try {
        const data = await urlOrFetchFn();
        if (state) {
          state[resourceKey] = data;
          state[`${resourceKey}_loading`] = false;
        }
        return data;
      } catch (err: any) {
        const errorMsg = err?.message ?? String(err) ?? 'Fetch failed';
        if (state) {
          state[`${resourceKey}_error`] = errorMsg;
          state[`${resourceKey}_loading`] = false;
        }
        throw err;
      }
    }
    if (registeredSpec) {
      const mergedSpec: any = {
        ...registeredSpec,
        fetchUrl:
          typeof urlOrFetchFn === 'string' && urlOrFetchFn
            ? urlOrFetchFn
            : registeredSpec.fetchUrl,
        force: Boolean(forceRefetch || (registeredSpec as any).force),
      };
      return fetchResource(mergedSpec);
    }
    if (typeof urlOrFetchFn === 'string' && urlOrFetchFn) {
      return fetchResource({
        id: resourceKey,
        fetchUrl: urlOrFetchFn,
        force: Boolean(forceRefetch),
      } as any);
    }
    return undefined;
  }

  // 2. Full declarative ResourceSpec
  const spec = specOrKey as any;
  const force = Boolean(forceRefetch || spec.force);
  tagRegistry.register(spec);
  if (spec.fetchUrlExpr || spec.enabledExpr) {
    ensureResourceStateWatcher(win);
  }
  const enabled = isResourceSpecEnabled(spec, win, state, force);
  const requestUrl = enabled ? resourceRequestUrl(spec, win, state) : '';
  lastEvaluatedUrls.set(spec.id, requestUrl);
  if (!enabled) return undefined;

  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : false;
  if (!isTrusted && requestUrl && !isRpcAllowed(requestUrl)) {
    console.debug(
      `⚡ [Aether RPC] ❌ [Aether Security] Untrusted route blocked from fetching unallowed resource: ${requestUrl}`,
    );
    if (spec.errorKey && state) {
      state[spec.errorKey] = 'Network request blocked: untrusted route';
    }
    if (spec.loadingKey && state) {
      state[spec.loadingKey] = false;
    }
    const secErr = new Error(
      `[Aether Security] Network request to '${requestUrl}' blocked. Untrusted routes may only dispatch allowlisted RPC endpoints.`,
    );
    secErr.name = 'SecurityError';
    throw secErr;
  }

  const storagePlugin = win?.AetherPlugins?.storage;
  const storageAdapter = storagePlugin?.getStorageAdapter
    ? storagePlugin.getStorageAdapter(spec.persistMode || 0)
    : null;

  // Append resources bypass the cache entirely (STATE_SEMANTICS.md §3).
  const cacheable = !spec.appendKey && Boolean(requestUrl);
  if (cacheable && !force && spec.staleTimeMs && spec.staleTimeMs > 0) {
    const memCached = cachedResource(spec.id, requestUrl);
    if (
      memCached?.payload !== undefined &&
      memCached.fetchedAt !== undefined &&
      Date.now() - memCached.fetchedAt < spec.staleTimeMs
    ) {
      if (state) {
        const entityStore =
          isTrusted &&
          spec.entityType &&
          win?.AetherPlugins?.entities?.normalizedEntityStore;
        if (entityStore && entityStore.getSet(spec.id)) {
          const hydrated = entityStore.getHydratedSetItems(spec.id);
          applyStateDelta({
            [`entity_sets.${spec.id}`]: hydrated,
            [spec.id]: hydrated,
          });
        } else {
          applyResourceData(spec, memCached.payload);
        }
        if (spec.errorKey) state[spec.errorKey] = null;
        if (spec.loadingKey) state[spec.loadingKey] = false;
      }
      return memCached.payload;
    }
  }

  if (spec.loadingKey && state) {
    state[spec.loadingKey] = true;
  }

  if (force) {
    resourceCache.get(spec.id)?.delete(requestUrl);
  }

  // Check storage adapter for cold cache paint (this URL's body only).
  let cachedPayload: any = undefined;
  if (cacheable && !force && storageAdapter) {
    const cached = await storageAdapter.getItem(
      storageCacheKey(spec.id, requestUrl),
    );
    if (cached !== null && cached !== undefined) {
      cachedPayload = cached;
      if (state) {
        applyResourceData(spec, cached);
      }
    }
  }
  if (cacheable && !force && cachedPayload === undefined) {
    cachedPayload = cachedResource(spec.id, requestUrl)?.payload;
  }
  const cachedEtag =
    cacheable && !force
      ? await readCachedEtag(spec.id, requestUrl, storageAdapter)
      : null;

  const maxRetries = spec.maxRetries || 0;
  const backoffMs = spec.retryBackoffMs || 1000;
  let attempt = 0;
  let success = false;
  let json: any = null;
  let freshEtag: string | null = null;
  let lastError: unknown = undefined;

  while (attempt <= maxRetries && !success) {
    try {
      const fetchFn = win?.Aether?.fetch || fetch;
      const url = resourceFetchUrl(requestUrl);
      if (!url) {
        throw new Error(
          `[Aether Resources] Missing fetchUrl for resource "${spec.id}"`,
        );
      }
      // The user's credentials where the page's policy allows (§22).
      const fetchOpts: any = {
        aetherAuth: {kind: 'resource', trusted: isTrusted},
      };
      if (!isTrusted) {
        fetchOpts.credentials = 'omit';
      }
      // Revalidate rather than re-download, but only when this URL's body is
      // cached to fall back on if the server answers 304.
      if (cachedEtag && cachedPayload !== undefined) {
        fetchOpts.headers = {'If-None-Match': cachedEtag};
      }
      const res = await fetchFn(url, fetchOpts);
      if (res.status === 304) {
        // Only this URL's cached body is ever replayed; with none there is
        // nothing to apply.
        json = cachedPayload;
        success = true;
      } else if (res.ok) {
        json = await res.json();
        freshEtag = res.headers?.get?.('ETag') ?? null;
        success = true;
      } else {
        throw httpError(res.status);
      }
    } catch (e) {
      lastError = e;
      console.debug(
        `⚡ [Aether RPC] ❌ [Aether Resources] Fetch of ${requestUrl} for resource "${spec.id}" failed:`,
        e,
      );
      attempt++;
      if (attempt <= maxRetries) {
        await new Promise((r) =>
          setTimeout(r, backoffMs * Math.pow(2, attempt - 1)),
        );
      }
    }
  }

  if (success && json !== null && json !== undefined) {
    if (cacheable) {
      // Rewritten even on a 304, which refreshes the entry's freshness window
      // without having transferred the body again.
      const key = storageCacheKey(spec.id, requestUrl);
      if (storageAdapter) {
        await storageAdapter.setItem(key, json, spec.staleTimeMs);
        if (freshEtag) {
          await storageAdapter.setItem(
            key + ETAG_KEY_SUFFIX,
            freshEtag,
            spec.staleTimeMs,
          );
        }
      }
      cacheResource(
        spec.id,
        requestUrl,
        freshEtag
          ? {payload: json, etag: freshEtag, fetchedAt: Date.now()}
          : {payload: json, fetchedAt: Date.now()},
      );
    }
    if (state) {
      applyResourceData(spec, json);
      if (spec.errorKey) state[spec.errorKey] = null;
    }
  } else if (spec.errorKey && state) {
    state[spec.errorKey] = actionFailure(lastError).message;
  }

  if (spec.loadingKey && state) {
    state[spec.loadingKey] = false;
  }
  return json;
}

/** JavaScript truthiness, which the resource field fallbacks use on every client. */
function truthy(v: unknown): boolean {
  return Boolean(v);
}

/**
 * Writes a JSON resource body to state (STATE_SEMANTICS.md §3), as one
 * canonical delta:
 *
 * 1. With `appendKey`: `add` (list values spread) of the body when it is an
 *    array, else of the first truthy of `body[appendKey]`, `body.items`,
 *    `body.data`, `body.results` (else nothing).
 * 2. Without: the body, object or array, replaces state key `id`. With
 *    `entityType`, the rows (the body when it is an array, else the first
 *    array of `body.items`, `body.data`, `body.results`) are also normalized
 *    into the entity store, and the hydrated set replaces `entity_sets.<id>`.
 * 3. With `cursorKey` and an object body: the cursor is the first truthy of
 *    `body.nextCursor`, `body.cursor`, else `body[cursorKey]`; it is written
 *    only when present.
 */
export function applyResourceData(spec: ResourceSpec, data: any): void {
  const isObject =
    typeof data === 'object' && data !== null && !Array.isArray(data);
  const operations: Array<{op: string; path: string; value: unknown}> = [];
  if (spec.appendKey) {
    const page = Array.isArray(data)
      ? data
      : isObject
        ? [data[spec.appendKey], data.items, data.data, data.results].find(
            truthy,
          )
        : undefined;
    if (page !== undefined) {
      operations.push({op: 'add', path: spec.appendKey, value: page});
    }
  } else {
    const win = typeof window !== 'undefined' ? (window as any) : null;
    const isTrusted = isRuntimeRouteTrusted(win);
    // Entity-set rows: the body when it is an array, else the first array of
    // `body.items`, `body.data`, `body.results` -- the same envelope the core
    // reads (`apply_resource_json` in core/src/lib.rs).
    const rows: any[] | undefined = Array.isArray(data)
      ? data
      : isObject
        ? [data.items, data.data, data.results].find(Array.isArray)
        : undefined;
    if (
      isTrusted &&
      spec.entityType &&
      win?.AetherPlugins?.entities?.normalizedEntityStore &&
      rows
    ) {
      // Entity-set resource: each row is normalized under the declared type
      // (never inferred) and the set lists canonical `type:id` keys.
      const store = win.AetherPlugins.entities.normalizedEntityStore;
      const itemKeys: string[] = [];
      for (const item of rows) {
        if (item && typeof item === 'object') {
          const id = String(
            item.id || item._id || item.key || `item_${itemKeys.length + 1}`,
          );
          const key = typedEntityKey(spec.entityType, id);
          if (key === null) continue;
          itemKeys.push(key);
          store.setEntity(spec.entityType, id, item);
        }
      }
      store.setSet(spec.id, {item_ids: itemKeys, is_loading: false});
      // Bindings read the set through its `entity_sets.<id>` scope, as the
      // hydrated rows the store now holds (not the raw body).
      operations.push({
        op: 'replace',
        path: `entity_sets.${spec.id}`,
        value: store.getHydratedSetItems(spec.id),
      });
    }
    operations.push({op: 'replace', path: spec.id, value: data});
  }

  if (spec.cursorKey && isObject) {
    const cursor = truthy(data.nextCursor)
      ? data.nextCursor
      : truthy(data.cursor)
        ? data.cursor
        : Object.prototype.hasOwnProperty.call(data, spec.cursorKey)
          ? data[spec.cursorKey]
          : undefined;
    if (cursor !== undefined) {
      operations.push({op: 'replace', path: spec.cursorKey, value: cursor});
    }
  }
  if (operations.length > 0) {
    applyStateDelta({operations});
  }
}

/**
 * Whether an untrusted route may invalidate `pattern`. The same rule as
 * Android (`isUntrustedInvalidationAllowed`, ActionDispatcher.kt) and iOS
 * (SecurityPolicy.swift); it fails closed:
 *
 * 1. Not empty and not made only of `*` / `.` (no global wildcard).
 * 2. Only `[A-Za-z0-9_.:*-]`, so no regex syntax (`|`, `^`, groups) can reach
 *    the matcher.
 * 3. The route must be known: a page with no route has nothing to confine
 *    the pattern to.
 * 4. It is the route's tag prefix (`/explore/plugin` -> `explore_plugin`),
 *    bare or as `route:<prefix>`, alone or followed by a separator
 *    (`_ . : -`), so `/home` cannot reach `homepage_*` with `home*`.
 *
 * Every pattern is matched as an anchored literal glob
 * (`getMatchedResourceIds`), so the prefix actually confines it.
 */
export function isUntrustedInvalidationAllowed(
  pattern: string,
  currentRoute: string,
): boolean {
  if (!pattern || /^[*.]+$/.test(pattern)) return false;
  if (!/^[A-Za-z0-9_.:*-]+$/.test(pattern)) return false;
  const cleanRoute = String(currentRoute || '')
    .replace(/^\/+|\/+$/g, '')
    .replace(/[\/.-]/g, '_');
  if (!cleanRoute) return false;
  const scopedTo = (prefix: string) =>
    pattern === prefix ||
    (pattern.startsWith(prefix) &&
      '_.:-'.includes(pattern.charAt(prefix.length)));
  return scopedTo(cleanRoute) || scopedTo(`route:${cleanRoute}`);
}

export function invalidateResources(patternOrTag: string): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : (win?.[AE.ID_SYSTEM]?.is_trusted ?? false);

  if (!isTrusted) {
    const currentRoute =
      typeof win?.Aether?.getCurrentRoute === 'function'
        ? win.Aether.getCurrentRoute()
        : win?.[AE.ID_SYSTEM]?.active_route || '';
    if (!isUntrustedInvalidationAllowed(patternOrTag, currentRoute)) {
      console.debug(
        `🛡️ [Security] Blocked cache invalidation ('${patternOrTag}') on untrusted route '${currentRoute}'.`,
      );
      return;
    }
  }

  if (!patternOrTag) return;
  // The same records as Android and iOS.
  applyStateDelta(
    {
      operations: [
        {op: 'replace', path: 'sys.resources.invalidated', value: patternOrTag},
        {
          op: 'replace',
          path: `resource.invalidated.${patternOrTag}`,
          value: String(Date.now()),
        },
      ],
    },
    {allowSys: true},
  );
  const matchedIds = tagRegistry.getMatchedResourceIds(patternOrTag);
  for (const id of matchedIds) {
    resourceCache.delete(id);
    const spec = tagRegistry.getSpec(id);
    if (spec) {
      fetchResource({...spec, force: true} as any);
    }
  }
}

// ---------------------------------------------------------------------------
// Server Actions & Action Dispatching
// ---------------------------------------------------------------------------

export function serverAction(
  urlOrActionId: string,
  params?: Record<string, any>,
  options?: {
    targetStateKey?: string;
    targetKey?: string;
    targetBinding?: string;
    errorStateKey?: string;
    optimisticState?: any;
    rollbackOnError?: boolean;
    rollbackId?: string;
    invalidateTags?: string[];
    onSuccess?: any;
    onError?: any;
    transport?: string;
    grpcPath?: string;
    endpointOrigin?: string;
    timeoutMs?: number;
  },
): any {
  const actionObj = {
    __action_type: 'serverAction',
    url: urlOrActionId,
    params: params || {},
    targetStateKey: options?.targetStateKey || options?.targetKey || '',
    targetBinding: options?.targetBinding || '',
    errorStateKey: options?.errorStateKey || '',
    options: options || {},
  };
  const fn = function () {
    return dispatchAction(urlOrActionId, params, undefined, undefined, options);
  };
  Object.assign(fn, actionObj);
  return fn;
}

interface SubtreeWindow {
  AetherPlugins?: {
    subtree?: {
      applyTreePatches?: (payload: unknown) => Promise<void>;
    };
  };
  Aether?: {
    _liveState?: Record<string, unknown>;
    applyStateUpdateImmediate?: (
      data: Record<string, unknown>,
      options?: unknown,
    ) => void;
    applyTreePatches?: (payload: unknown) => Promise<void>;
    entities?: {
      setInitialEntities?: (entities: unknown) => void;
    };
  };
}

async function applyTreePatchesViaSubtreePlugin(
  treePatchesPayload: unknown,
): Promise<void> {
  if (!treePatchesPayload || typeof window === 'undefined') return;
  const win = window as unknown as SubtreeWindow;
  let fn =
    win?.AetherPlugins?.subtree?.applyTreePatches ??
    win?.Aether?.applyTreePatches;
  if (typeof fn !== 'function') {
    const subtreeModule = 'aether/plugins/subtree';
    await import(/* @vite-ignore */ subtreeModule).catch(() => {});
    fn =
      win?.AetherPlugins?.subtree?.applyTreePatches ??
      win?.Aether?.applyTreePatches;
  }
  if (typeof fn === 'function') {
    await fn(treePatchesPayload);
    const live = win?.Aether?._liveState;
    if (
      live &&
      typeof live === 'object' &&
      Object.keys(live).length > 0 &&
      typeof win?.Aether?.applyStateUpdateImmediate === 'function'
    ) {
      win.Aether.applyStateUpdateImmediate(Object.assign({}, live), {
        allowSys: true,
      });
    }
  }
}

/**
 * Applies a 2xx HTTP+JSON server-action body (STATE_SEMANTICS §20) and returns
 * the action's value: what its target receives and what `await` resolves to.
 *
 * A state envelope -- an object whose `state_delta` / `stateDelta` is an
 * object or array -- is the server's own patch and always applies, whether
 * or not the action has a target; the value is then the envelope's `result`,
 * or the whole body when it has none (the JSON form of gRPC's
 * `ActionResponse.result`). Any other body is the value as a whole; with no
 * target, an object or array body is merged as state. An object body's
 * `initial_entities` always seed the entity store.
 *
 * The SSR-emitted `SERVER_ACTION` handler calls this as
 * `Aether.applyServerActionBody`, so typed and script actions agree.
 */
export function applyServerActionBody(
  json: unknown,
  hasTarget: boolean,
  skipTreePatches = false,
): unknown {
  if (!json || typeof json !== 'object') return json;
  const rec = json as Record<string, unknown>;
  const win =
    typeof window !== 'undefined' ? (window as unknown as SubtreeWindow) : null;
  const isTrusted = isRuntimeRouteTrusted(win);
  const initialEntities = rec.initial_entities || rec.initialEntities;
  if (initialEntities && isTrusted) {
    win?.Aether?.entities?.setInitialEntities?.(initialEntities);
  }
  const delta = rec.state_delta ?? rec.stateDelta;
  if (delta && typeof delta === 'object') {
    applyStateDelta(delta, RESP_OPTS);
  }
  const treePatchesPayload =
    rec.tree_patches ?? rec.treePatches ?? rec.web_patches ?? rec.webPatches;
  if (treePatchesPayload && !skipTreePatches) {
    void applyTreePatchesViaSubtreePlugin(treePatchesPayload);
  }
  if ((delta && typeof delta === 'object') || treePatchesPayload) {
    return 'result' in rec ? rec.result : json;
  }
  if (!hasTarget) applyStateDelta(json, RESP_OPTS);
  return json;
}

export async function dispatchAction(
  actionIdOrObj: any,
  payload?: any,
  applyStateUpdateFn?: Function,
  applyRangePatchFn?: Function,
  options?: {
    optimisticState?: any;
    rollbackOnError?: boolean;
    rollbackId?: string;
    invalidateTags?: string[];
    targetStateKey?: string;
    targetKey?: string;
    targetBinding?: string;
    errorStateKey?: string;
    onSuccess?: any;
    onError?: any;
    /** `'grpc'` sends the action over gRPC-Web via the lazy grpc plugin. */
    transport?: string;
    grpcPath?: string;
    endpointOrigin?: string;
    timeoutMs?: number;
    responseMode?: string | number;
    method?: string | number;
    headers?: Record<string, string>;
    rawBody?: string;
    responseBinding?: string;
    httpErrorsSucceed?: boolean;
    /** Bind the raw body as text (`await res.text()`), never parsed. */
    responseAsText?: boolean;
    /** `ServerActionParams.auth`: the credentials the action asks for (§22). */
    auth?: number;
  },
): Promise<any> {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const state = win?.Aether?.state;
  let snapshot: any = null;
  let prevTargetVal: any = undefined;
  let hasPrevTargetVal = false;

  const isTrusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : false;

  // Handle client fetch shortcut
  if (
    payload?.__action_type === 'client_fetch' &&
    payload.resourceKey &&
    payload.url
  ) {
    if (!isTrusted && !isRpcAllowed(payload.url)) {
      console.debug(
        `⚡ [Aether RPC] ❌ [Aether Security] Untrusted route blocked from client_fetch: ${payload.url}`,
      );
      const secErr = new Error(
        `[Aether Security] Network request to '${payload.url}' blocked. Untrusted routes may only dispatch allowlisted RPC endpoints.`,
      );
      secErr.name = 'SecurityError';
      throw secErr;
    }
    return fetchResource(payload.resourceKey, async () => {
      const fetchOpts = payload.options ?? {};
      if (!isTrusted) {
        fetchOpts.credentials = 'omit';
      }
      const res = await fetch(resourceFetchUrl(payload.url), fetchOpts);
      if (!res.ok) throw httpError(res.status);
      return res.json();
    });
  }

  let actionId = '';
  // The endpoint is the action's own path. A bare action name (no leading
  // `/`) has nowhere to go: the Aether server serves no generic action route.
  let requestUrl = '';
  let requestPayload = payload;
  let targetKey = options?.targetStateKey || options?.targetKey;
  let targetBinding = options?.targetBinding;
  let errorStateKey = options?.errorStateKey;
  const rollbackId =
    options?.rollbackId ||
    (typeof actionIdOrObj === 'object' ? actionIdOrObj?.rollbackId : undefined);

  if (typeof actionIdOrObj === 'object' && actionIdOrObj !== null) {
    actionId = actionIdOrObj.url || actionIdOrObj.actionId || '';
    if (actionIdOrObj.url && actionIdOrObj.url.startsWith('/')) {
      requestUrl = actionIdOrObj.url;
    }
    requestPayload = actionIdOrObj.params || payload;
    targetKey =
      targetKey ||
      actionIdOrObj.targetStateKey ||
      actionIdOrObj.target_state_key ||
      actionIdOrObj.targetKey;
    targetBinding =
      targetBinding ||
      actionIdOrObj.targetBinding ||
      actionIdOrObj.target_binding;
    errorStateKey =
      errorStateKey ||
      actionIdOrObj.errorStateKey ||
      actionIdOrObj.error_state_key;
    options = options || actionIdOrObj.options;
  } else if (typeof actionIdOrObj === 'string') {
    actionId = actionIdOrObj;
    if (actionId.startsWith('/') && !actionId.startsWith('/_aether/api/')) {
      requestUrl = actionId;
    }
  }

  const actionObj =
    typeof actionIdOrObj === 'object' && actionIdOrObj !== null
      ? actionIdOrObj
      : null;
  const grpcPath: string =
    options?.grpcPath || actionObj?.grpcPath || actionObj?.grpc_path || '';
  const isGrpc = (options?.transport || actionObj?.transport) === 'grpc';
  if (isGrpc && actionId) {
    // gRPC endpoints are addressed by `grpcPath` (empty for the default
    // SubmitAction method); `url` travels in `FormData.action`.
    requestUrl = actionId;
    // Carried in `options` so an offline-queued replay takes the same route.
    options = {
      ...(options || {}),
      transport: 'grpc',
      grpcPath,
      endpointOrigin:
        options?.endpointOrigin ||
        actionObj?.endpointOrigin ||
        actionObj?.endpoint_origin ||
        '',
      timeoutMs: Number(
        options?.timeoutMs ||
          actionObj?.timeoutMs ||
          actionObj?.timeout_ms ||
          0,
      ),
    };
  }

  const stateTarget = targetKey || targetBinding || '';
  const onSuccess =
    options?.onSuccess ??
    (typeof actionIdOrObj === 'object'
      ? (actionIdOrObj?.onSuccess ?? actionIdOrObj?.on_success)
      : undefined);
  const onError =
    options?.onError ??
    (typeof actionIdOrObj === 'object'
      ? (actionIdOrObj?.onError ?? actionIdOrObj?.on_error)
      : undefined);
  const rollbackOnError =
    options?.rollbackOnError ??
    (typeof actionIdOrObj === 'object'
      ? Boolean(
          actionIdOrObj?.rollbackOnError ?? actionIdOrObj?.rollback_on_error,
        )
      : false);
  const optimisticState =
    options?.optimisticState ??
    (typeof actionIdOrObj === 'object'
      ? (actionIdOrObj?.optimisticState ?? actionIdOrObj?.optimistic_state)
      : undefined);

  if (optimisticState !== undefined && state) {
    if (stateTarget) {
      prevTargetVal = state[stateTarget];
      hasPrevTargetVal = true;
      applyStateDelta({[stateTarget]: optimisticState}, ACTION_OPTS);
    } else if (typeof optimisticState === 'object' && optimisticState !== null) {
      const prevMap: Record<string, unknown> = {};
      for (const k of Object.keys(optimisticState)) {
        prevMap[k] = state[k];
      }
      snapshot = prevMap;
      applyStateDelta(optimisticState, ACTION_OPTS);
    }
  }

  const performRollback = () => {
    if (rollbackOnError && state) {
      if (stateTarget && hasPrevTargetVal) {
        applyStateDelta({[stateTarget]: prevTargetVal}, ACTION_OPTS);
      } else if (snapshot) {
        applyStateDelta(snapshot, ACTION_OPTS);
      }
    }
    if (rollbackId) {
      // Either restore or discard the frame; a leaked frame would pin a stale
      // pre-mutation snapshot for any later reuse of the same rollbackId.
      const entityStore = win?.AetherPlugins?.entities?.store;
      if (rollbackOnError) {
        entityStore?.rollbackMutation?.(rollbackId);
      } else {
        entityStore?.commitMutation?.(rollbackId);
      }
    }
  };

  if (!requestUrl) {
    // Same outcome as a failed request (rollback, error state, onError), but
    // without sending anything: there is no server route to send it to.
    const noRouteErr = new Error(
      `[Aether RPC] Action '${actionId}' has no endpoint; server actions must be a path such as '/api/${actionId || 'action'}'.`,
    );
    console.warn(noRouteErr.message);
    performRollback();
    if (errorStateKey && state) {
      applyStateDelta(
        {[errorStateKey]: noRouteErr.message},
        ACTION_OPTS,
      );
    }
    if (onError) {
      if (typeof onError === 'function') {
        onError(noRouteErr);
      } else {
        const exec =
          win?.Aether?.executeAction ??
          win?.AetherPlugins?.actions?.executeAction;
        if (typeof exec === 'function') {
          exec(onError);
        }
      }
    }
    return undefined;
  }

  if (!isTrusted && !isGrpc) {
    if (!isRpcAllowed(requestUrl)) {
      console.debug(
        `⚡ [Aether RPC] ❌ [Aether Security] Untrusted route blocked from dispatching unallowed action: '${requestUrl}'`,
      );
      performRollback();
      const secErr = new Error(
        `[Aether Security] Network request to '${requestUrl}' blocked. Untrusted routes may only dispatch allowlisted RPC endpoints.`,
      );
      secErr.name = 'SecurityError';
      if (errorStateKey && state) {
        applyStateDelta(
          {[errorStateKey]: secErr.message},
          ACTION_OPTS,
        );
      }
      throw secErr;
    }
  }

  // Offline, an action the app queues (`offline.queue`) is kept for replay
  // with its optimistic edit applied (§6a); any other is sent and fails as
  // `Network error: offline` like on Android and iOS (§6).
  const queueable = !isGrpc && isQueueableActionUrl(requestUrl);
  if (
    queueable &&
    typeof navigator !== 'undefined' &&
    navigator.onLine === false &&
    (await enqueueOfflineAction(
      requestUrl,
      requestPayload,
      options,
      rollbackId,
      isTrusted,
    ))
  ) {
    return undefined;
  }

  const reportFailure = (err: any) => {
    performRollback();
    if (errorStateKey && state) {
      // gRPC failures keep the status message; `_code` carries the gRPC code.
      const errDelta: Record<string, unknown> = {
        [errorStateKey]: String(err?.message || err),
        [errorStateKey + ERROR_STATUS_SUFFIX]: 0,
      };
      if (typeof err?.code === 'number') {
        errDelta[errorStateKey + '_code'] = err.code;
      }
      applyStateDelta(errDelta, ACTION_OPTS);
    }
    if (onError) {
      if (typeof onError === 'function') {
        onError(err);
      } else {
        const exec =
          win?.Aether?.executeAction ??
          win?.AetherPlugins?.actions?.executeAction;
        if (typeof exec === 'function') {
          exec(onError);
        }
      }
    }
  };

  if (isGrpc) {
    // The lazy grpc plugin checks the allowlist (URL and method),
    // encodes FormData, applies state_delta / entities and resolves to
    // ActionResponse.result. A gRPC status is a server answer (no offline
    // queueing); only a transport failure (`network`) is queued for replay.
    try {
      let run = win?.Aether?.executeGrpcAction;
      if (typeof run !== 'function') {
        const grpcModule = 'aether/plugins/grpc';
        await import(/* @vite-ignore */ grpcModule);
        run = win?.Aether?.executeGrpcAction;
      }
      const result = await run({
        url: actionId,
        grpcPath,
        endpointOrigin: options?.endpointOrigin,
        timeoutMs: options?.timeoutMs,
        params: requestPayload,
        rollbackId,
        endpointAuth: Number(options?.auth ?? 0),
      });
      if (rollbackId) {
        win?.AetherPlugins?.entities?.store?.commitMutation(rollbackId);
      }
      if (result !== undefined) {
        if (targetKey) {
          applyStateDelta({[targetKey]: result}, ACTION_OPTS);
        }
        if (targetBinding) {
          applyStateDelta({[targetBinding]: result}, ACTION_OPTS);
        }
      }
      if (options?.invalidateTags?.length) {
        for (const tag of options.invalidateTags) {
          invalidateResources(tag);
        }
      }
      if (onSuccess) {
        if (typeof onSuccess === 'function') {
          onSuccess(result);
        } else {
          const exec =
            win?.Aether?.executeAction ??
            win?.AetherPlugins?.actions?.executeAction;
          if (typeof exec === 'function') {
            exec(onSuccess);
          }
        }
      }
      return result;
    } catch (e: any) {
      reportFailure(e);
      return undefined;
    }
  }

  let wroteResponseMeta = false;
  // Set once a response arrived: a later failure (applying the body, a
  // continuation) is not a network failure, and the action is never queued.
  let responded = false;
  try {
    const fetchFn = win?.Aether?.fetch || fetch;
    const req = buildHttpActionRequest(
      requestUrl,
      requestPayload,
      options,
      rollbackId,
    );
    const fetchOptions: any = {
      method: req.method,
      headers:
        req.isStaticJson && Object.keys(req.headers).length === 0
          ? undefined
          : req.headers,
      body: req.body,
      enableOfflineFallback: false,
      aetherAuth: {
        kind: 'server_action',
        endpointAuth: Number(options?.auth ?? 0),
        trusted: isTrusted,
      },
    };
    if (!isTrusted) {
      fetchOptions.credentials = 'omit';
    }
    const res = await fetchFn(req.url, fetchOptions);
    responded = true;

    if (options?.responseBinding && state) {
      applyStateDelta(
        {[options.responseBinding]: {ok: res.ok, status: res.status}},
        ACTION_OPTS,
      );
      wroteResponseMeta = true;
    }

    if (!res.ok && !options?.httpErrorsSucceed) {
      const httpErr = httpError(res.status);
      const endpointAuth = Number(options?.auth ?? 0);
      const isAuthAction =
        endpointAuth > 1 ||
        Boolean(win?.Aether?.auth?.isAuthEnabledForAction?.(endpointAuth));
      if (res.status === 401 && isAuthAction) {
        win?.Aether?.auth?.markSignedOut?.();
      }
      const errMessage =
        res.status === 401 && isAuthAction
          ? 'unauthenticated'
          : httpErr.message;
      console.debug(
        `⚡ [Aether RPC] ❌ ${fetchOptions.method} ${requestUrl} failed with HTTP ${res.status}`,
      );
      performRollback();
      if (errorStateKey && state) {
        applyStateDelta(
          {
            [errorStateKey]: errMessage,
            [errorStateKey + ERROR_STATUS_SUFFIX]: res.status,
          },
          ACTION_OPTS,
        );
      }
      if (onError) {
        if (typeof onError === 'function') {
          onError(
            res.status === 401 && isAuthAction
              ? Object.assign(new Error('unauthenticated'), {
                  status: 401,
                  code: 'unauthenticated',
                })
              : httpErr,
          );
        } else {
          const exec =
            win?.Aether?.executeAction ??
            win?.AetherPlugins?.actions?.executeAction;
          if (typeof exec === 'function') {
            exec(onError);
          }
        }
      }
      return undefined;
    }

    // Server success: commit optimistic mutation if registered
    if (rollbackId) {
      win?.AetherPlugins?.entities?.store?.commitMutation(rollbackId);
    }

    const text = await res.text();
    let json: any = null;
    try {
      json = JSON.parse(text);
    } catch {
      json = text;
    }

    const isRawMode =
      options?.responseMode === 2 ||
      options?.responseMode === 'ACTION_RESPONSE_MODE_RAW' ||
      options?.responseMode === 'raw';
    const value = isRawMode
      ? options?.responseAsText
        ? text
        : json
      : applyServerActionBody(json, !!(targetKey || targetBinding), true);
    if (targetKey) {
      applyStateDelta({[targetKey]: value}, ACTION_OPTS);
    }
    if (targetBinding) {
      applyStateDelta({[targetBinding]: value}, ACTION_OPTS);
    }

    // Delegate range patching to range_patching plugin
    const rangePatchHandler =
      applyRangePatchFn || win?.AetherPlugins?.range_patching?.applyRangePatch;
    if (
      json?.rangePatches &&
      Array.isArray(json.rangePatches) &&
      rangePatchHandler
    ) {
      json.rangePatches.forEach((patch: any) => {
        rangePatchHandler(patch.rangeId, patch.op, patch.html);
      });
    }

    // Delegate incremental tree patches to subtree plugin
    const treePatchesPayload =
      json?.tree_patches ??
      json?.treePatches ??
      json?.web_patches ??
      json?.webPatches;
    if (treePatchesPayload) {
      await applyTreePatchesViaSubtreePlugin(treePatchesPayload);
    }

    if (options?.invalidateTags?.length) {
      for (const tag of options.invalidateTags) {
        invalidateResources(tag);
      }
    }

    if (onSuccess) {
      if (typeof onSuccess === 'function') {
        onSuccess(value);
      } else {
        const exec =
          win?.Aether?.executeAction ??
          win?.AetherPlugins?.actions?.executeAction;
        if (typeof exec === 'function') {
          exec(onSuccess);
        }
      }
    }
    return value;
  } catch (e: any) {
    console.debug(`⚡ [Aether RPC] ❌ ${requestUrl} failed:`, e);
    if (
      !responded &&
      queueable &&
      (await enqueueOfflineAction(
        requestUrl,
        requestPayload,
        options,
        rollbackId,
        isTrusted,
      ))
    ) {
      return undefined;
    }
    performRollback();
    // No response arrived: `<r>` reads `{ok: false, status: 0}` before
    // `on_error` (STATE_SEMANTICS.md §6), as on Android and iOS.
    if (options?.responseBinding && state && !wroteResponseMeta) {
      applyStateDelta(
        {[options.responseBinding]: {ok: false, status: 0}},
        ACTION_OPTS,
      );
    }
    if (errorStateKey && state) {
      const failure = actionFailure(e);
      applyStateDelta(
        {
          [errorStateKey]: failure.message,
          [errorStateKey + ERROR_STATUS_SUFFIX]: failure.status,
        },
        ACTION_OPTS,
      );
    }
    if (onError) {
      if (typeof onError === 'function') {
        onError(e);
      } else {
        const exec =
          win?.Aether?.executeAction ??
          win?.AetherPlugins?.actions?.executeAction;
        if (typeof exec === 'function') {
          exec(onError);
        }
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Action Execution & Combinators (Delegated to modular actions plugin)
// ---------------------------------------------------------------------------
// executeAction, executeSingleCommand, delayed, parallel, sequence, and Commands
// are implemented in ./actions.ts and re-exported above for backward compatibility.

// ---------------------------------------------------------------------------
// Plugin Registration & Global Bindings
// ---------------------------------------------------------------------------

export function initRpc(ctx?: any): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win) return;
  win.Aether = win.Aether || {};
  win.Aether.fetchResource = fetchResource;
  win.Aether.invalidateResources = invalidateResources;
  win.Aether.clearResourceCache = clearResourceCache;
  // `Aether.applyStateDelta` belongs to the kernel and the state plugin; this
  // plugin only calls it (through the state plugin), never replaces it.
  win.Aether.dispatchAction = dispatchAction;
  win.Aether.serverAction = serverAction;
  win.Aether.applyServerActionBody = applyServerActionBody;
  win.Aether.isRpcAllowed = isRpcAllowed;
  // The canonical error contract (STATE_SEMANTICS §5), also used by SSR-emitted handlers.
  win.Aether.httpError = httpError;
  win.Aether.httpErrorMessage = httpErrorMessage;
  win.Aether.actionFailure = actionFailure;

  const resScript =
    typeof document !== 'undefined'
      ? document.getElementById(AE.ID_RESOURCES)
      : null;
  if (resScript?.textContent) {
    try {
      const specs: ResourceSpec[] = JSON.parse(resScript.textContent);
      if (Array.isArray(specs)) {
        win[AE.EXPANDO_RESOURCES] = win[AE.EXPANDO_RESOURCES] || {};
        for (const s of specs) {
          win[AE.EXPANDO_RESOURCES][s.id] = s;
          tagRegistry.register(s);
          if (s.enabled !== false) {
            // An entity set already in the global store (hydrated on another
            // screen, or mutated by a delta) paints from the store at once;
            // `fetchResource` then serves a fresh cache from the store too and
            // revalidates only once `staleTimeMs` has passed.
            const entityStore =
              isRuntimeRouteTrusted(win) &&
              s.entityType &&
              win?.AetherPlugins?.entities?.normalizedEntityStore;
            if (entityStore && entityStore.getSet(s.id)) {
              const hydrated = entityStore.getHydratedSetItems(s.id);
              applyStateDelta({
                [`entity_sets.${s.id}`]: hydrated,
                [s.id]: hydrated,
                ...(s.loadingKey ? {[s.loadingKey]: false} : {}),
                ...(s.errorKey ? {[s.errorKey]: null} : {}),
              });
            }
            fetchResource(s).catch((err) => {
              console.debug(
                `⚡ [Aether RPC] ❌ [Aether Resources] Auto-fetch failed for "${s.id}":`,
                err,
              );
            });
          }
        }
      }
    } catch (e) {
      console.debug(
        `⚡ [Aether RPC] ⚠️ [Aether Resources] Failed to parse ${AE.ID_RESOURCES}:`,
        e,
      );
    }
  }
}

const plugin = {
  name: 'rpc',
  init: initRpc,
  dispatchAction,
  fetchResource,
  invalidateResources,
  clearResourceCache,
  tagRegistry,
  serverAction,
  applyServerActionBody,
  isRpcAllowed,
  flushOfflineActionQueue,
  clearOfflineActionQueue,
  pendingOfflineActionCount,
};

const win = typeof window !== 'undefined' ? (window as any) : null;
if (win) {
  win.AetherPlugins = win.AetherPlugins || {};
  win.AetherPlugins['rpc'] = plugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('rpc', plugin);
  }
}

if (typeof window !== 'undefined') {
  initRpc();
}

export default plugin;
