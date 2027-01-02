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
 * The credential provider on web (STATE_SEMANTICS.md §22): which of Aether's
 * own requests carry the user's credentials, and one refresh and retry on a
 * 401. A leaf like `fetch.ts`, which calls it for requests that say what they
 * are (`aetherAuth` in the `Aether.fetch` init); script `http.fetch`, images
 * and media never do, so they never carry credentials.
 *
 * The policy is the page's `__AE_AUTH__` JSON tag, which the server and the
 * bundler write from the app's config (`{"mode":"bearer","origins":[..]}`);
 * without it nothing is attached. Same-origin cookies flow as the browser
 * sends them anyway; this adds the provider's headers (`Authorization`, ...)
 * and, for `cookie` on an auth origin, `credentials: 'include'`.
 *
 * `attachment` is a port of `aether_common::auth::AuthPolicy::attachment` and
 * runs `conformance/testdata/auth_attachment_corpus.json`; keep them in step.
 */

import {AE} from './constants';

/** Credential kinds, as `EndpointAuth` numbers (`layout.proto`). */
export const AUTH_NONE = 0;
export const AUTH_COOKIE = 1;
export const AUTH_BEARER = 2;
export const AUTH_SESSION = 3;

const MODE_NAMES: Record<string, number> = {
  none: AUTH_NONE,
  cookie: AUTH_COOKIE,
  bearer: AUTH_BEARER,
  session: AUTH_SESSION,
};
const KIND_NAMES = ['none', 'cookie', 'bearer', 'session'];

/** What a request is for, as far as credentials are concerned. */
export type AuthRequestKind =
  | 'server_action'
  | 'route'
  | 'layout'
  | 'lazy_view'
  | 'resource'
  | 'media'
  | 'script_fetch'
  | 'notifications';

/** The app's credential policy. */
export interface AuthPolicy {
  /** The app default (`EndpointAuth` number) for route/layout/lazy/resource requests. */
  mode: number;
  /** Origins besides the page's own that may receive credentials. */
  origins: string[];
  /**
   * Where an unauthenticated route goes first: `errors.401`, else the login
   * route (`auth.login_route`, by convention `/login`).
   */
  loginRoute?: string;
}

/** The app's sign-in screen by convention (`src/login.tsx`). */
export const DEFAULT_LOGIN_ROUTE = '/login';

/** How an `Aether.fetch` caller describes its request (`init.aetherAuth`). */
export interface AetherAuthInit {
  kind: AuthRequestKind;
  /** `ServerActionParams.auth` for server actions. */
  endpointAuth?: number;
  /** Whether the route that issued the request is trusted. */
  trusted: boolean;
  /**
   * Explicit credential snapshot (e.g. an outgoing account's credential used to
   * unregister its push token during account switch/sign-out without touching
   * the incoming account's cache or triggering 401 sign-out).
   */
  explicitCredential?: Credential | null;
}

/** Fired synchronously when `sys.auth` transitions between effective accounts. */
export interface AccountChangeEvent {
  prevAccountId: string | null;
  nextAccountId: string | null;
  outgoingCredentials: ReadonlyMap<string, Credential>;
  credentialForOutgoingOrigin(
    url: string,
    kind: AuthRequestKind,
  ): Credential | null;
}

/** Callback invoked whenever `sys.auth` transitions between effective accounts. */
export type AccountChangeListener = (event: AccountChangeEvent) => void;

/** Credentials: request headers, valid until `expiresAt` (epoch ms). */
export interface Credential {
  headers: Record<string, string>;
  expiresAt?: number;
}

/** Builds a bearer `Credential` whose `toString`/`toJSON` redact the token. */
export function bearerCredential(
  token: string,
  expiresAt?: number,
): Credential {
  const cred: Credential = {
    headers: {Authorization: `Bearer ${token}`},
    ...(expiresAt !== undefined ? {expiresAt} : {}),
  };
  Object.defineProperty(cred, 'toJSON', {
    value: () => ({
      headers: Object.keys(cred.headers),
      expiresAt: cred.expiresAt,
    }),
    enumerable: false,
  });
  Object.defineProperty(cred, 'toString', {
    value: () => `Credential([${Object.keys(cred.headers).join(', ')}])`,
    enumerable: false,
  });
  return cred;
}

/** What a provider is asked for. */
export interface CredentialRequest {
  origin: string;
  kind: 'cookie' | 'bearer' | 'session';
}

/** The app's source of credentials (`Aether.registerCredentialProvider`). */
export interface CredentialProvider {
  credentialFor(
    request: CredentialRequest,
  ): Credential | null | undefined | Promise<Credential | null | undefined>;
  refresh?(
    request: CredentialRequest,
    rejected: Credential,
  ): Credential | null | undefined | Promise<Credential | null | undefined>;
  signIn?(options?: {
    loginHint?: string;
  }): AccountInfo | null | void | Promise<AccountInfo | null | void>;
  signOut?(): void | Promise<void>;
  switchAccount?(
    accountId: string,
  ): AccountInfo | null | void | Promise<AccountInfo | null | void>;
  currentAccount?(): AccountInfo | null;
  accounts?(): AccountInfo[];
  observe?(listener: (snapshot: AuthSnapshot) => void): (() => void) | void;
}

/** Read-only `sys.auth.status` values (`STATE_SEMANTICS.md` §22). */
export type AuthStatus = 'unknown' | 'signed_out' | 'signed_in';

/** Non-secret account metadata exposed at `sys.auth.account` and `sys.auth.accounts`. */
export interface AccountInfo {
  id: string;
  displayName: string;
  email: string | null;
  avatarUrl: string | null;
}

/** Snapshot published into `sys.auth.*`. */
export interface AuthSnapshot {
  status: AuthStatus;
  account: AccountInfo | null;
  accounts: AccountInfo[];
}

/** Parameters passed to `Aether.auth._dispatch` by `COMMAND_TYPE_AUTH`. */
export interface AuthCommandDispatch {
  op: 'sign_in' | 'sign_out' | 'switch_account' | 'refresh';
  accountId?: string;
  loginHint?: string;
  trusted?: boolean;
  userActivated?: boolean;
  onSuccess?: () => unknown;
  onError?: (errCode: string) => unknown;
}

/** `{scheme, host, port}` of an absolute http(s) URL, or null. */
function originOf(url: string): string | null {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
  if (u.username || u.password || !u.hostname) return null;
  return u.origin;
}

/**
 * Which credentials a request carries (`AUTH_NONE` for none): only Aether
 * requests, only from trusted routes, only when their mode is enabled, and
 * only to a path on the app's own server, `appOrigin`, or a policy origin.
 */
export function attachment(
  policy: AuthPolicy,
  kind: AuthRequestKind,
  url: string,
  appOrigin: string,
  endpointAuth: number,
  trusted: boolean,
): number {
  let mode: number;
  switch (kind) {
    case 'server_action':
      mode = endpointAuth;
      break;
    case 'route':
    case 'layout':
    case 'lazy_view':
    case 'resource':
    case 'notifications':
      mode = policy.mode;
      break;
    default:
      return AUTH_NONE;
  }
  if (!(mode > AUTH_NONE && mode <= AUTH_SESSION) || !trusted) return AUTH_NONE;
  const trimmed = url.trim();
  if (trimmed.startsWith('/') && !trimmed.startsWith('//')) return mode;
  const origin = originOf(trimmed);
  if (origin === null) return AUTH_NONE;
  if (originOf(appOrigin) === origin) return mode;
  return policy.origins.some((o) => originOf(o) === origin) ? mode : AUTH_NONE;
}

/** Parses a page policy (`{"mode":"bearer","origins":[..]}`). */
export function parsePolicy(
  json: string | null | undefined,
): AuthPolicy | null {
  if (!json) return null;
  try {
    const raw = JSON.parse(json);
    const mode = MODE_NAMES[String(raw?.mode ?? 'none')] ?? AUTH_NONE;
    const origins = Array.isArray(raw?.origins)
      ? raw.origins.filter((o: unknown) => typeof o === 'string')
      : [];
    const loginRoute =
      typeof raw?.login_route === 'string' && raw.login_route.startsWith('/')
        ? raw.login_route
        : undefined;
    return loginRoute ? {mode, origins, loginRoute} : {mode, origins};
  } catch {
    return null;
  }
}

let policyOverride: AuthPolicy | null | undefined;
let pagePolicy: AuthPolicy | null | undefined;
let provider: CredentialProvider | null = null;
let providerObserverUnsubscribe: (() => void) | null = null;
const cache = new Map<string, Credential>();
let pendingOutgoingCache: Map<string, Credential> | null = null;
const accountChangeListeners = new Set<AccountChangeListener>();

/** Registers a listener invoked whenever the effective signed-in account changes. */
export function registerAccountChangeListener(
  listener: AccountChangeListener,
): () => void {
  accountChangeListeners.add(listener);
  return () => {
    accountChangeListeners.delete(listener);
  };
}

/** The page's policy (its `__AE_AUTH__` tag), read once; null without one. */
export function currentPolicy(): AuthPolicy | null {
  if (policyOverride !== undefined) return policyOverride;
  if (pagePolicy === undefined) {
    const el =
      typeof document !== 'undefined'
        ? document.getElementById(AE.ID_AUTH)
        : null;
    pagePolicy = parsePolicy(el?.textContent);
  }
  return pagePolicy;
}

/** The route an unauthenticated request shows (`errors.401`, else the login route). */
export function unauthenticatedRoute(): string {
  return currentPolicy()?.loginRoute ?? DEFAULT_LOGIN_ROUTE;
}

/** Whether `endpointAuth` (or the page's default auth policy) enables auth for a server action. */
export function isAuthEnabledForAction(endpointAuth = 0): boolean {
  if (endpointAuth > AUTH_NONE) return true;
  if (endpointAuth !== 0) return false;
  const p = currentPolicy();
  return Boolean(p && p.mode > AUTH_NONE && provider !== null);
}

/** Registers the app's credential provider (null to remove it). */
export function registerCredentialProvider(p: CredentialProvider | null): void {
  if (providerObserverUnsubscribe) {
    try {
      providerObserverUnsubscribe();
    } catch {}
    providerObserverUnsubscribe = null;
  }
  provider = p;
  cache.clear();
  if (p && typeof p.observe === 'function') {
    try {
      const unsub = p.observe((snap) => {
        publishAuthState(snap);
      });
      if (typeof unsub === 'function') {
        providerObserverUnsubscribe = unsub;
      }
    } catch {}
  } else if (p && typeof p.currentAccount === 'function') {
    try {
      const acct = p.currentAccount();
      const accts =
        typeof p.accounts === 'function' ? p.accounts() : acct ? [acct] : [];
      publishAuthState({
        status: acct ? 'signed_in' : 'signed_out',
        account: acct,
        accounts: accts,
      });
    } catch {}
  }
}

/** Forgets cached credentials (after an account change). */
export function clearCachedCredentials(): void {
  cache.clear();
}

/** Test seam: replaces the page policy (`undefined` reads the page again). */
export function setAuthPolicyForTest(
  policy: AuthPolicy | null | undefined,
): void {
  policyOverride = policy;
  pagePolicy = undefined;
}

function cacheKey(r: CredentialRequest): string {
  return `${r.kind} ${r.origin}`;
}

async function credentialFor(
  request: CredentialRequest,
): Promise<Credential | null> {
  const hit = cache.get(cacheKey(request));
  if (hit && (hit.expiresAt === undefined || hit.expiresAt > Date.now())) {
    return hit;
  }
  let fresh: Credential | null | undefined = null;
  try {
    fresh = await provider?.credentialFor(request);
  } catch {
    fresh = null;
  }
  if (fresh) cache.set(cacheKey(request), fresh);
  else cache.delete(cacheKey(request));
  return fresh ?? null;
}

const refreshing = new Map<Credential, Promise<Credential | null>>();

/** One refresh per rejected credential, shared by concurrent 401s. */
function refreshed(
  request: CredentialRequest,
  rejected: Credential,
): Promise<Credential | null> {
  const current = cache.get(cacheKey(request));
  if (current && current !== rejected) return Promise.resolve(current);
  let pending = refreshing.get(rejected);
  if (!pending) {
    pending = (async () => {
      let fresh: Credential | null | undefined = null;
      try {
        fresh = await provider?.refresh?.(request, rejected);
      } catch {
        fresh = null;
      }
      if (fresh) cache.set(cacheKey(request), fresh);
      else cache.delete(cacheKey(request));
      return fresh ?? null;
    })();
    refreshing.set(rejected, pending);
    pending.finally(() => refreshing.delete(rejected));
  }
  return pending;
}

function withCredential(
  init: RequestInit,
  credential: Credential,
  kind: number,
  crossOrigin: boolean,
): RequestInit {
  const headers = new Headers(init.headers ?? undefined);
  for (const [k, v] of Object.entries(credential.headers)) headers.set(k, v);
  const out: RequestInit = {...init, headers};
  if (kind === AUTH_COOKIE && crossOrigin) out.credentials = 'include';
  return out;
}

export function appLocationOrigin(): string {
  if (typeof location === 'undefined') return '';
  if (location.origin && location.origin !== 'null') return location.origin;
  try {
    if (location.href) {
      const u = new URL(location.href);
      if (u.protocol === 'http:' || u.protocol === 'https:') return u.origin;
    }
  } catch (_) {}
  return '';
}

/**
 * Resolves (and caches) the credential `url` would carry for `kind` under the
 * active policy, or `null` when none attaches.
 */
export async function resolveCredentialForUrl(
  url: string,
  kind: AuthRequestKind,
  trusted = true,
): Promise<Credential | null> {
  const policy = currentPolicy();
  if (!policy || !provider) return null;
  const appOrigin = appLocationOrigin();
  const att = attachment(policy, kind, url, appOrigin, 0, trusted);
  if (att === AUTH_NONE) return null;
  let absolute: URL;
  try {
    absolute = new URL(url, appOrigin || 'http://localhost');
  } catch {
    return null;
  }
  return credentialFor({
    origin: absolute.origin,
    kind: KIND_NAMES[att] as CredentialRequest['kind'],
  });
}

/**
 * Whether `url` requires an authenticated user for `kind: 'notifications'`
 * (`STATE_SEMANTICS.md` §24 rule 2).
 */
export function notificationEndpointAttachmentMode(url: string): number {
  const policy = currentPolicy();
  if (!policy) return AUTH_NONE;
  const appOrigin = appLocationOrigin();
  return attachment(policy, 'notifications', url, appOrigin, 0, true);
}

/**
 * Sends `input` with `send`, adding the credentials the policy allows for
 * `auth`; on a 401 to a request that carried them, refreshes once and sends
 * once more.
 */
export async function sendWithCredentials(
  send: (input: RequestInfo | URL, init: RequestInit) => Promise<Response>,
  input: RequestInfo | URL,
  init: RequestInit,
  auth: AetherAuthInit,
): Promise<Response> {
  const policy = currentPolicy();
  const url =
    typeof input === 'string'
      ? input
      : input instanceof URL
        ? input.href
        : input.url;
  const appOrigin = appLocationOrigin();
  if (!policy) return send(input, init);
  const kind = attachment(
    policy,
    auth.kind,
    url,
    appOrigin,
    auth.endpointAuth ?? 0,
    auth.trusted,
  );
  if (kind === AUTH_NONE) return send(input, init);
  if (auth.explicitCredential !== undefined) {
    if (!auth.explicitCredential) return send(input, init);
    const absolute = new URL(url, appOrigin || 'http://localhost');
    const crossOrigin = Boolean(appOrigin) && absolute.origin !== appOrigin;
    return send(
      input,
      withCredential(init, auth.explicitCredential, kind, crossOrigin),
    );
  }
  if (!provider) return send(input, init);
  const absolute = new URL(url, appOrigin || undefined);
  const request: CredentialRequest = {
    origin: absolute.origin,
    kind: KIND_NAMES[kind] as CredentialRequest['kind'],
  };
  const credential = await credentialFor(request);
  if (!credential) return send(input, init);
  const crossOrigin = absolute.origin !== appOrigin;
  const first = await send(
    input,
    withCredential(init, credential, kind, crossOrigin),
  );
  if (first.status !== 401) return first;
  const fresh = await refreshed(request, credential);
  if (!fresh) {
    markAuthSignedOut();
    return first;
  }
  const retried = await send(
    input,
    withCredential(init, fresh, kind, crossOrigin),
  );
  if (retried.status === 401) {
    markAuthSignedOut();
  }
  return retried;
}

/** Account metadata as hosts pass it: only `id` is required. */
export type AccountInput = Pick<AccountInfo, 'id'> & Partial<AccountInfo>;

function normalizeAccountInfo(a: AccountInput): AccountInfo {
  return {
    id: String(a.id ?? ''),
    displayName: String(a.displayName ?? ''),
    email: a.email ?? null,
    avatarUrl: a.avatarUrl ?? null,
  };
}

let activeAccountId: string | null = null;
let accountTrackingSeeded = false;
let activeStorageNamespace = 'default';
const namespaceStorageSnapshots = new Map<string, Record<string, unknown>>();

/**
 * `localStorage` keys that keep the other accounts' `storage.*` entries
 * (`aether_ns:<namespace>`, a JSON object) and the namespace the flat
 * `storage.*` keys belong to (`aether_ns_active`), so each account's
 * persisted state survives reloads as it does on the native clients' storage
 * providers (§22 rule 4.3).
 */
const NS_SNAPSHOT_PREFIX = 'aether_ns:';
const NS_ACTIVE_KEY = 'aether_ns_active';

function persistNamespaceSnapshot(
  ns: string,
  snap: Record<string, unknown>,
): void {
  try {
    if (typeof localStorage === 'undefined') return;
    if (Object.keys(snap).length === 0) {
      localStorage.removeItem(NS_SNAPSHOT_PREFIX + ns);
    } else {
      localStorage.setItem(NS_SNAPSHOT_PREFIX + ns, JSON.stringify(snap));
    }
  } catch (_) {}
}

function loadNamespaceSnapshot(
  ns: string,
): Record<string, unknown> | undefined {
  try {
    if (typeof localStorage === 'undefined') return undefined;
    const raw = localStorage.getItem(NS_SNAPSHOT_PREFIX + ns);
    if (raw === null) return undefined;
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : undefined;
  } catch (_) {
    return undefined;
  }
}

function persistActiveNamespace(ns: string): void {
  try {
    if (typeof localStorage === 'undefined') return;
    if (ns === 'default') localStorage.removeItem(NS_ACTIVE_KEY);
    else localStorage.setItem(NS_ACTIVE_KEY, ns);
  } catch (_) {}
}

function persistedActiveNamespace(): string {
  try {
    if (typeof localStorage === 'undefined') return 'default';
    return localStorage.getItem(NS_ACTIVE_KEY) || 'default';
  } catch (_) {
    return 'default';
  }
}

/**
 * On the first snapshot of a page, adopts the account whose namespace the
 * persisted flat `storage.*` keys belong to (`aether_ns_active`). A page load
 * by the same account is then no account change; one by another account (it
 * switched or signed out in another tab) resets and re-keys as rule 4 says.
 */
function seedAccountTracking(): void {
  if (accountTrackingSeeded) return;
  accountTrackingSeeded = true;
  activeStorageNamespace = persistedActiveNamespace();
  activeAccountId = activeStorageNamespace.startsWith('account:')
    ? activeStorageNamespace.slice('account:'.length) || null
    : null;
}

function isSessionScopedKey(k: string): boolean {
  return (
    k === 'session' ||
    k.startsWith('session.') ||
    k === 'sandbox.session' ||
    k.startsWith('sandbox.session.')
  );
}

function isResourceScopedKey(k: string): boolean {
  return (
    k === 'resource' ||
    k.startsWith('resource.') ||
    k === 'sandbox.resource' ||
    k.startsWith('sandbox.resource.')
  );
}

function isStorageScopedKey(k: string): boolean {
  return k === 'storage' || k.startsWith('storage.');
}

function resetAccountScopedState(
  prevNamespace: string,
  nextNamespace: string,
): void {
  if (typeof window === 'undefined') {
    activeStorageNamespace = nextNamespace;
    return;
  }
  const win = window as any;
  const live: Record<string, unknown> =
    win.Aether?._liveState ?? win.Aether?.state ?? {};

  // 1. Clear normalized entity store + rollback stack.
  const entityStore =
    win.AetherPlugins?.entities?.normalizedEntityStore ?? win.Aether?.entities;
  entityStore?.clear?.();

  // 1b. Discard queued offline actions: never sent under another account.
  void win.AetherPlugins?.rpc?.clearOfflineActionQueue?.();

  // 2. Clear resource cache (`resourceCache` + `lastEvaluatedUrls` + declared ResourceSpec keys).
  const clearResCache =
    win.Aether?.clearResourceCache ??
    win.AetherPlugins?.rpc?.clearResourceCache;
  clearResCache?.();

  // 3. Clear `session.*` and `resource.*` keys from liveState and sessionStorage.
  for (const k of Object.keys(live)) {
    if (isSessionScopedKey(k) || isResourceScopedKey(k)) {
      delete live[k];
    }
  }
  if (win.AetherSession && typeof win.AetherSession === 'object') {
    for (const k of Object.keys(win.AetherSession)) {
      delete win.AetherSession[k];
    }
  }
  try {
    if (typeof sessionStorage !== 'undefined') {
      const toRemove: string[] = [];
      for (let i = 0; i < sessionStorage.length; i++) {
        const k = sessionStorage.key(i);
        if (k && isSessionScopedKey(k)) toRemove.push(k);
      }
      for (const k of toRemove) sessionStorage.removeItem(k);
    }
  } catch (_) {}

  // 4. Clear route data cache (`routeCache`).
  win.Aether?.routeCache?.clear?.();
  win.AetherPlugins?.route_cache?.clear?.();

  // 5. Re-key `storage.*` between `prevNamespace` and `nextNamespace`.
  const savedPrev: Record<string, unknown> = {
    ...(namespaceStorageSnapshots.get(prevNamespace) ?? {}),
  };
  for (const k of Object.keys(live)) {
    if (isStorageScopedKey(k)) {
      savedPrev[k] = live[k];
      delete live[k];
    }
  }
  try {
    if (typeof localStorage !== 'undefined') {
      const toRemove: string[] = [];
      for (let i = 0; i < localStorage.length; i++) {
        const k = localStorage.key(i);
        if (k && isStorageScopedKey(k)) {
          if (!(k in savedPrev)) {
            const raw = localStorage.getItem(k);
            if (raw !== null) {
              try {
                savedPrev[k] = JSON.parse(raw);
              } catch {
                savedPrev[k] = raw;
              }
            }
          }
          toRemove.push(k);
        }
      }
      for (const k of toRemove) localStorage.removeItem(k);
    }
  } catch (_) {}
  namespaceStorageSnapshots.set(prevNamespace, savedPrev);
  persistNamespaceSnapshot(prevNamespace, savedPrev);

  activeStorageNamespace = nextNamespace;
  if (win.Aether) {
    win.Aether._storageNamespace = nextNamespace;
  }
  persistActiveNamespace(nextNamespace);

  const restored =
    namespaceStorageSnapshots.get(nextNamespace) ??
    loadNamespaceSnapshot(nextNamespace);
  // The active namespace lives in the flat `storage.*` keys only.
  namespaceStorageSnapshots.delete(nextNamespace);
  persistNamespaceSnapshot(nextNamespace, {});
  if (restored) {
    for (const [k, v] of Object.entries(restored)) {
      live[k] = v;
      try {
        if (
          typeof localStorage !== 'undefined' &&
          v !== undefined &&
          v !== null
        ) {
          localStorage.setItem(k, JSON.stringify(v));
        }
      } catch (_) {}
    }
  }
}

/**
 * Returns the active persistent `storage.*` namespace (`"default"` when signed
 * out, `"account:<id>"` when signed in).
 */
export function getActiveStorageNamespace(): string {
  return activeStorageNamespace;
}

/**
 * Resets internal auth account/storage tracking for unit tests.
 * `keepPersisted` keeps the `localStorage` namespace records (a page reload).
 */
export function resetAuthStateForTests(keepPersisted = false): void {
  activeAccountId = null;
  accountTrackingSeeded = false;
  activeStorageNamespace = 'default';
  namespaceStorageSnapshots.clear();
  pendingOutgoingCache = null;
  clearCachedCredentials();
  if (!keepPersisted) {
    try {
      if (typeof localStorage !== 'undefined') {
        const toRemove: string[] = [];
        for (let i = 0; i < localStorage.length; i++) {
          const k = localStorage.key(i);
          if (k && (k === NS_ACTIVE_KEY || k.startsWith(NS_SNAPSHOT_PREFIX))) {
            toRemove.push(k);
          }
        }
        for (const k of toRemove) localStorage.removeItem(k);
      }
    } catch (_) {}
  }
}

function writeSysAuthKeys(
  status: AuthStatus,
  account: AccountInfo | null,
  accounts: AccountInfo[],
): void {
  const delta: Record<string, unknown> = {
    [AE.KEY_SYS_AUTH_STATUS]: status,
    [AE.KEY_SYS_AUTH_ACCOUNT]: account,
    [AE.KEY_SYS_AUTH_ACCOUNTS]: accounts,
  };
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether._liveState = win.Aether._liveState ?? {};
  win.Aether.sys = win.Aether.sys ?? {};
  win.Aether.sys.auth = {status, account, accounts};
  win.Aether._liveState.sys = {
    ...(win.Aether._liveState.sys ?? {}),
    auth: {status, account, accounts},
  };
  if (typeof win.Aether?.applyStateDelta === 'function') {
    win.Aether.applyStateDelta(delta, {allowSysAuth: true});
    return;
  }
  Object.assign(win.Aether._liveState, delta);
}

function buildAccountChangeEvent(
  prevAccountId: string | null,
  nextAccountId: string | null,
  outgoingCredentials: ReadonlyMap<string, Credential>,
): AccountChangeEvent {
  return {
    prevAccountId,
    nextAccountId,
    outgoingCredentials,
    credentialForOutgoingOrigin(
      url: string,
      kind: AuthRequestKind,
    ): Credential | null {
      const policy = currentPolicy();
      if (!policy) return null;
      const appOrigin = appLocationOrigin();
      const att = attachment(policy, kind, url, appOrigin, 0, true);
      if (att === AUTH_NONE) return null;
      try {
        const absolute = new URL(url, appOrigin || 'http://localhost');
        return (
          outgoingCredentials.get(
            cacheKey({
              origin: absolute.origin,
              kind: KIND_NAMES[att] as CredentialRequest['kind'],
            }),
          ) ?? null
        );
      } catch {
        return null;
      }
    },
  };
}

function notifyAccountChangeListeners(event: AccountChangeEvent): void {
  for (const listener of Array.from(accountChangeListeners)) {
    try {
      listener(event);
    } catch {
      // Never let a listener failure break auth state transitions.
    }
  }
}

/**
 * Publishes `snapshot` into the read-only `sys.auth.{status, account, accounts}`
 * state keys (`STATE_SEMANTICS.md` §22). When the effective signed-in account
 * changes (sign-in, sign-out, or account switch), atomically clears
 * `session.*`, the normalized entity store, `resource.*`, optimistic rollback
 * stacks, and the route cache, re-keys `storage.*` to `account:<id>` (or
 * `"default"` when signed out), and re-requests the active route if registered.
 *
 * Returns `true` when the effective signed-in account changed.
 */
export function publishAuthState(snapshot: AuthSnapshot): boolean {
  const status: AuthStatus = snapshot.status ?? 'unknown';
  const account =
    status === 'signed_in' && snapshot.account
      ? normalizeAccountInfo(snapshot.account)
      : null;
  const accounts = Array.isArray(snapshot.accounts)
    ? snapshot.accounts.map(normalizeAccountInfo)
    : [];
  const nextAccountId =
    status === 'signed_in' && account && account.id.length > 0
      ? account.id
      : null;
  seedAccountTracking();
  // `unknown` is a hold, not a sign-out (§22 rule 4): publish it and reset
  // nothing; the next resolved snapshot is compared with the last known
  // account (`activeAccountId`).
  if (status === 'unknown') {
    writeSysAuthKeys(status, null, accounts);
    return false;
  }
  const prevAccountId = activeAccountId;
  const accountChanged = prevAccountId !== nextAccountId;
  let changeEvent: AccountChangeEvent | null = null;

  if (accountChanged) {
    const outgoing = pendingOutgoingCache ?? new Map(cache);
    pendingOutgoingCache = null;
    changeEvent = buildAccountChangeEvent(
      prevAccountId,
      nextAccountId,
      outgoing,
    );
    clearCachedCredentials();
    const prevNs = activeStorageNamespace;
    const nextNs = nextAccountId ? `account:${nextAccountId}` : 'default';
    activeAccountId = nextAccountId;
    resetAccountScopedState(prevNs, nextNs);
  }

  writeSysAuthKeys(status, account, accounts);

  if (changeEvent) {
    notifyAccountChangeListeners(changeEvent);
  }

  if (accountChanged && typeof window !== 'undefined') {
    const win = window as any;
    win.Aether?.reRequestActiveRoute?.();
  }

  return accountChanged;
}

/**
 * Marks `sys.auth.status` as `"signed_out"` and `sys.auth.account` as `null`
 * after an unrecoverable 401 refresh failure (`STATE_SEMANTICS.md` §22 Rule 3),
 * preserving `sys.auth.accounts`.
 */
export function markAuthSignedOut(): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  const live = win.Aether?._liveState ?? win.Aether?.state ?? {};
  const existingAccounts = Array.isArray(live[AE.KEY_SYS_AUTH_ACCOUNTS])
    ? (live[AE.KEY_SYS_AUTH_ACCOUNTS] as AccountInfo[])
    : Array.isArray(win.Aether?.sys?.auth?.accounts)
      ? (win.Aether.sys.auth.accounts as AccountInfo[])
      : [];
  // The session is over: the next signed-in snapshot is an account change
  // (rule 4), as in the core (`sys.auth.status` no longer names an account).
  // `storage.*` keeps its namespace until then.
  seedAccountTracking();
  const prevAccountId = activeAccountId;
  const outgoing = new Map(cache);
  clearCachedCredentials();
  activeAccountId = null;
  writeSysAuthKeys('signed_out', null, existingAccounts);
  if (prevAccountId !== null) {
    notifyAccountChangeListeners(
      buildAccountChangeEvent(prevAccountId, null, outgoing),
    );
  }
}

function isCurrentRouteTrusted(): boolean {
  if (typeof window === 'undefined') return true;
  const win = window as any;
  if (typeof win.Aether?.isCurrentRouteTrusted === 'function') {
    return Boolean(win.Aether.isCurrentRouteTrusted());
  }
  return win[AE.ID_SYSTEM]?.is_trusted === true;
}

function hasUserActivation(): boolean {
  if (typeof navigator !== 'undefined' && 'userActivation' in navigator) {
    return Boolean((navigator as any).userActivation?.isActive);
  }
  return true;
}

/**
 * Dispatches `COMMAND_TYPE_AUTH` (`sign_in`, `sign_out`, `switch_account`,
 * `refresh`). Silent no-op on untrusted routes; requires user activation for
 * `sign_in` and `switch_account`.
 */
export async function dispatchAuthCommand(
  params: AuthCommandDispatch,
): Promise<void> {
  const trusted = params.trusted ?? isCurrentRouteTrusted();
  if (!trusted) return;

  const op = params.op ?? 'sign_in';
  if (op === 'sign_in' || op === 'switch_account') {
    const activated = params.userActivated ?? hasUserActivation();
    if (!activated) {
      await params.onError?.('user_activation_required');
      return;
    }
  }

  if (!provider) {
    await params.onError?.('unavailable');
    return;
  }

  try {
    if (op === 'sign_in' || op === 'switch_account') {
      pendingOutgoingCache = new Map(cache);
      clearCachedCredentials();
      const res =
        op === 'sign_in'
          ? await provider.signIn?.(
              params.loginHint ? {loginHint: params.loginHint} : undefined,
            )
          : await provider.switchAccount?.(params.accountId ?? '');
      const acct =
        res && typeof res === 'object' && 'id' in res
          ? (res as AccountInfo)
          : (provider.currentAccount?.() ?? null);
      // A sign-in or switch that ends with no account (the user dismissed the
      // chooser) changes nothing and reports `cancelled`, on every platform.
      if (!acct) {
        pendingOutgoingCache = null;
        await params.onError?.('cancelled');
        return;
      }
      const accts = provider.accounts?.() ?? [acct];
      publishAuthState({status: 'signed_in', account: acct, accounts: accts});
    } else if (op === 'sign_out') {
      pendingOutgoingCache = new Map(cache);
      clearCachedCredentials();
      await provider.signOut?.();
      const accts = provider.accounts?.() ?? [];
      publishAuthState({status: 'signed_out', account: null, accounts: accts});
    } else if (op === 'refresh') {
      clearCachedCredentials();
    }
  } catch (err: any) {
    pendingOutgoingCache = null;
    const code = String(err?.code ?? err?.message ?? 'failed');
    await params.onError?.(code);
    return;
  } finally {
    pendingOutgoingCache = null;
  }
  await params.onSuccess?.();
}

/**
 * Built-in cookie credential provider for Web (`credentials: 'same-origin'` on
 * the app origin, `'include'` on configured `auth_origins`).
 */
export class CookieCredentialProvider implements CredentialProvider {
  private activeAccount: AccountInfo | null;
  private readonly listeners = new Set<(snapshot: AuthSnapshot) => void>();

  constructor(initialAccount: AccountInput | null = null) {
    this.activeAccount = initialAccount
      ? normalizeAccountInfo(initialAccount)
      : null;
  }

  credentialFor(request: CredentialRequest): Credential | null {
    if (request.kind !== 'cookie') return null;
    return {headers: {}};
  }

  async signOut(): Promise<void> {
    this.setActiveAccount(null);
  }

  currentAccount(): AccountInfo | null {
    return this.activeAccount;
  }

  accounts(): AccountInfo[] {
    return this.activeAccount ? [this.activeAccount] : [];
  }

  setActiveAccount(account: AccountInput | null): void {
    this.activeAccount = account ? normalizeAccountInfo(account) : null;
    const snap = this.snapshot();
    for (const cb of this.listeners) cb(snap);
  }

  observe(listener: (snapshot: AuthSnapshot) => void): () => void {
    this.listeners.add(listener);
    listener(this.snapshot());
    return () => {
      this.listeners.delete(listener);
    };
  }

  private snapshot(): AuthSnapshot {
    return {
      status: this.activeAccount ? 'signed_in' : 'signed_out',
      account: this.activeAccount,
      accounts: this.activeAccount ? [this.activeAccount] : [],
    };
  }
}

const SHA256_K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
  0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
  0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
  0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
  0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
  0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
  0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
  0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
  0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function rotr32(x: number, n: number): number {
  return (x >>> n) | (x << (32 - n));
}

/**
 * RFC 7636 §4.2 `S256` PKCE code challenge (`BASE64URL-ENCODE(SHA256(ASCII(verifier)))`).
 */
export function pkceCodeChallengeS256(codeVerifier: string): string {
  const bytes = new TextEncoder().encode(codeVerifier);
  const bitLen = bytes.length * 8;
  const padLen = (bytes.length + 9 + 63) & ~63;
  const msg = new Uint8Array(padLen);
  msg.set(bytes);
  msg[bytes.length] = 0x80;
  const view = new DataView(msg.buffer);
  view.setUint32(padLen - 8, Math.floor(bitLen / 0x100000000), false);
  view.setUint32(padLen - 4, bitLen >>> 0, false);

  let h0 = 0x6a09e667;
  let h1 = 0xbb67ae85;
  let h2 = 0x3c6ef372;
  let h3 = 0xa54ff53a;
  let h4 = 0x510e527f;
  let h5 = 0x9b05688c;
  let h6 = 0x1f83d9ab;
  let h7 = 0x5be0cd19;

  const w = new Uint32Array(64);
  for (let offset = 0; offset < padLen; offset += 64) {
    for (let i = 0; i < 16; i++) {
      w[i] = view.getUint32(offset + i * 4, false);
    }
    for (let i = 16; i < 64; i++) {
      const s0 =
        rotr32(w[i - 15], 7) ^ rotr32(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 =
        rotr32(w[i - 2], 17) ^ rotr32(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
    }
    let a = h0;
    let b = h1;
    let c = h2;
    let d = h3;
    let e = h4;
    let f = h5;
    let g = h6;
    let h = h7;
    for (let i = 0; i < 64; i++) {
      const s1 = rotr32(e, 6) ^ rotr32(e, 11) ^ rotr32(e, 25);
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + s1 + ch + SHA256_K[i] + w[i]) >>> 0;
      const s0 = rotr32(a, 2) ^ rotr32(a, 13) ^ rotr32(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (s0 + maj) >>> 0;
      h = g;
      g = f;
      f = e;
      e = (d + temp1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) >>> 0;
    }
    h0 = (h0 + a) >>> 0;
    h1 = (h1 + b) >>> 0;
    h2 = (h2 + c) >>> 0;
    h3 = (h3 + d) >>> 0;
    h4 = (h4 + e) >>> 0;
    h5 = (h5 + f) >>> 0;
    h6 = (h6 + g) >>> 0;
    h7 = (h7 + h) >>> 0;
  }

  const out = new Uint8Array(32);
  const outView = new DataView(out.buffer);
  outView.setUint32(0, h0, false);
  outView.setUint32(4, h1, false);
  outView.setUint32(8, h2, false);
  outView.setUint32(12, h3, false);
  outView.setUint32(16, h4, false);
  outView.setUint32(20, h5, false);
  outView.setUint32(24, h6, false);
  outView.setUint32(28, h7, false);

  const alphabet =
    'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
  let encoded = '';
  for (let i = 0; i < out.length; i += 3) {
    const b0 = out[i];
    const b1 = i + 1 < out.length ? out[i + 1] : 0;
    const b2 = i + 2 < out.length ? out[i + 2] : 0;
    encoded += alphabet[b0 >> 2];
    encoded += alphabet[((b0 & 0x03) << 4) | (b1 >> 4)];
    if (i + 1 < out.length) {
      encoded += alphabet[((b1 & 0x0f) << 2) | (b2 >> 6)];
    }
    if (i + 2 < out.length) {
      encoded += alphabet[b2 & 0x3f];
    }
  }
  return encoded;
}

export interface OidcProviderConfig {
  issuer: string;
  clientId: string;
  scopes?: string[];
  redirectUri?: string;
  initialAccount?: AccountInput | null;
  initialAccounts?: AccountInput[];
  getAccessToken?: () =>
    | {token: string; expiresAt?: number}
    | null
    | Promise<{token: string; expiresAt?: number} | null>;
  refreshAccessToken?: (
    rejected: Credential,
  ) =>
    | {token: string; expiresAt?: number}
    | null
    | Promise<{token: string; expiresAt?: number} | null>;
  onSignIn?: (options?: {loginHint?: string}) => Promise<AccountInfo | null>;
}

/**
 * Built-in OIDC + PKCE (`S256`) credential provider (`STATE_SEMANTICS.md` §22).
 */
export class OidcCredentialProvider implements CredentialProvider {
  readonly issuer: string;
  readonly clientId: string;
  readonly scopes: string[];
  readonly redirectUri: string;
  private activeAccount: AccountInfo | null;
  private knownAccounts: AccountInfo[];
  private readonly getAccessToken?: OidcProviderConfig['getAccessToken'];
  private readonly refreshAccessToken?: OidcProviderConfig['refreshAccessToken'];
  private readonly onSignIn?: OidcProviderConfig['onSignIn'];
  private readonly listeners = new Set<(snapshot: AuthSnapshot) => void>();

  constructor(config: OidcProviderConfig) {
    this.issuer = config.issuer;
    this.clientId = config.clientId;
    this.scopes = config.scopes ?? ['openid', 'profile', 'email'];
    this.redirectUri = config.redirectUri ?? '';
    this.activeAccount = config.initialAccount
      ? normalizeAccountInfo(config.initialAccount)
      : null;
    this.knownAccounts = Array.isArray(config.initialAccounts)
      ? config.initialAccounts.map(normalizeAccountInfo)
      : this.activeAccount
        ? [this.activeAccount]
        : [];
    this.getAccessToken = config.getAccessToken;
    this.refreshAccessToken = config.refreshAccessToken;
    this.onSignIn = config.onSignIn;
  }

  async credentialFor(request: CredentialRequest): Promise<Credential | null> {
    if (request.kind !== 'bearer' || !this.getAccessToken) return null;
    const tok = await this.getAccessToken();
    if (!tok || !tok.token) return null;
    return bearerCredential(tok.token, tok.expiresAt);
  }

  async refresh(
    request: CredentialRequest,
    rejected: Credential,
  ): Promise<Credential | null> {
    if (request.kind !== 'bearer' || !this.refreshAccessToken) return null;
    const tok = await this.refreshAccessToken(rejected);
    if (!tok || !tok.token) return null;
    return bearerCredential(tok.token, tok.expiresAt);
  }

  async signIn(options?: {loginHint?: string}): Promise<void> {
    if (!this.onSignIn) {
      throw Object.assign(new Error('unavailable'), {code: 'unavailable'});
    }
    const acct = await this.onSignIn(options);
    if (acct) this.updateAccount(acct);
  }

  async signOut(): Promise<void> {
    this.updateAccount(null);
  }

  async switchAccount(accountId: string): Promise<void> {
    const found = this.knownAccounts.find((a) => a.id === accountId);
    if (found) {
      this.updateAccount(found);
      return;
    }
    await this.signIn(accountId ? {loginHint: accountId} : undefined);
  }

  currentAccount(): AccountInfo | null {
    return this.activeAccount;
  }

  accounts(): AccountInfo[] {
    return [...this.knownAccounts];
  }

  updateAccount(account: AccountInput | null): void {
    this.activeAccount = account ? normalizeAccountInfo(account) : null;
    if (
      this.activeAccount &&
      !this.knownAccounts.some((a) => a.id === this.activeAccount!.id)
    ) {
      this.knownAccounts.push(this.activeAccount);
    }
    const snap = this.snapshot();
    for (const cb of this.listeners) cb(snap);
  }

  observe(listener: (snapshot: AuthSnapshot) => void): () => void {
    this.listeners.add(listener);
    listener(this.snapshot());
    return () => {
      this.listeners.delete(listener);
    };
  }

  buildAuthorizationUrl(
    codeVerifier: string,
    state: string,
    loginHint?: string,
  ): string {
    const challenge = pkceCodeChallengeS256(codeVerifier);
    const base = `${this.issuer.replace(/\/+$/, '')}/authorize`;
    const scopeStr =
      this.scopes.length > 0 ? this.scopes.join(' ') : 'openid profile email';
    const enc = encodeURIComponent;
    let url =
      `${base}?response_type=code&client_id=${enc(this.clientId)}` +
      `&redirect_uri=${enc(this.redirectUri)}&scope=${enc(scopeStr)}` +
      `&code_challenge=${enc(challenge)}&code_challenge_method=S256&state=${enc(state)}`;
    if (loginHint) {
      url += `&login_hint=${enc(loginHint)}`;
    }
    return url;
  }

  static pkceCodeChallengeS256(codeVerifier: string): string {
    return pkceCodeChallengeS256(codeVerifier);
  }

  private snapshot(): AuthSnapshot {
    return {
      status: this.activeAccount ? 'signed_in' : 'signed_out',
      account: this.activeAccount,
      accounts: [...this.knownAccounts],
    };
  }
}

function invokeScriptAuthOp(
  op: 'sign_in' | 'sign_out' | 'switch_account' | 'refresh',
  firstArg?: unknown,
  secondArg?: unknown,
): Promise<void> {
  let accountId: string | undefined;
  let loginHint: string | undefined;
  let opts:
    | {
        hint?: string;
        loginHint?: string;
        accountId?: string;
        onSuccess?: () => void | Promise<void>;
        onError?: (err: {
          error: string;
          message: string;
        }) => void | Promise<void>;
      }
    | undefined;
  if (typeof firstArg === 'string') {
    if (op === 'sign_in') {
      loginHint = firstArg;
    } else if (op === 'switch_account') {
      accountId = firstArg;
    }
    if (secondArg && typeof secondArg === 'object') {
      opts = secondArg as typeof opts;
    }
  } else if (firstArg && typeof firstArg === 'object') {
    opts = firstArg as typeof opts;
  }
  return new Promise<void>((resolve, reject) => {
    void dispatchAuthCommand({
      op,
      accountId: accountId ?? opts?.accountId,
      loginHint: loginHint ?? opts?.hint ?? opts?.loginHint,
      onSuccess: async () => {
        await opts?.onSuccess?.();
        resolve();
      },
      onError: async (code: string) => {
        if (opts?.onError) {
          await opts.onError({error: code, message: code});
          resolve();
        } else {
          reject(Object.assign(new Error(code), {error: code}));
        }
      },
    });
  });
}

/** Installs `Aether.auth._dispatch` and `Aether.publishAuthState` on `window`. */
export function installAetherAuth(): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.auth = win.Aether.auth ?? {};
  win.Aether.auth._dispatch = dispatchAuthCommand;
  // Runtime callers (server actions, SPA navigation) see any 401; §22 Rule 6
  // keeps `sys.auth.status` at `"unknown"` while no provider is registered.
  win.Aether.auth.markSignedOut = () => {
    if (provider) markAuthSignedOut();
  };
  win.Aether.auth.isAuthEnabledForAction = isAuthEnabledForAction;
  win.Aether.auth.hasProvider = () => provider !== null;
  win.Aether.auth.currentAccountId = () => activeAccountId;
  win.Aether.auth.onAccountChange = registerAccountChangeListener;
  win.Aether.auth.resolveCredentialForUrl = resolveCredentialForUrl;
  win.Aether.auth.notificationEndpointAttachmentMode =
    notificationEndpointAttachmentMode;
  win.Aether.auth.loginRoute = unauthenticatedRoute;
  win.Aether.auth.activeStorageNamespace = getActiveStorageNamespace;
  win.Aether.auth.signIn = (arg0?: unknown, arg1?: unknown) =>
    invokeScriptAuthOp('sign_in', arg0, arg1);
  win.Aether.auth.signOut = (arg0?: unknown) =>
    invokeScriptAuthOp('sign_out', arg0);
  win.Aether.auth.switchAccount = (arg0?: unknown, arg1?: unknown) =>
    invokeScriptAuthOp('switch_account', arg0, arg1);
  win.Aether.auth.refresh = (arg0?: unknown) =>
    invokeScriptAuthOp('refresh', arg0);
  win.Aether.registerCredentialProvider = registerCredentialProvider;
  win.Aether.publishAuthState = publishAuthState;
  win.Aether.CookieCredentialProvider = CookieCredentialProvider;
  win.Aether.OidcCredentialProvider = OidcCredentialProvider;
  win.Aether.bearerCredential = bearerCredential;
}

installAetherAuth();
