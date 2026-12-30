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

// Same-route `Aether.router.{location,pushLocation,replaceLocation,onLocationChange}`.
// Shared by the `hooks` plugin so single-route apps (`"spa": false`) get
// query/hash/state/title history without bundling multi-route SPA fetching.

export interface RouterLocation {
  pathname: string;
  search: string;
  hash: string;
  state: Record<string, unknown> | null;
  title?: string;
}

export interface RouterLocationChangeInfo {
  source: 'pop' | 'push' | 'replace';
}

export interface UpdateLocationOptions {
  query?: Record<string, string | null | undefined>;
  hash?: string | null;
  state?: Record<string, unknown> | null;
  title?: string | null;
}

interface InternalEntry {
  pathname: string;
  search: string;
  hash: string;
  stateJson: string;
  hasTitle: boolean;
  title: string;
}

interface LocMeta {
  r: number;
  s: number;
  stateJson: string;
  hasTitle: boolean;
  title: string;
}

const MAX_SEARCH_BYTES = 64 * 1024;
const MAX_HASH_BYTES = 64 * 1024;
const MAX_STATE_BYTES = 256 * 1024;
const MAX_TITLE_BYTES = 4 * 1024;
const MAX_STACK_DEPTH = 200;

let nextRouteId = 1;
const encoder = typeof TextEncoder === 'function' ? new TextEncoder() : null;

function utf8Len(s: string): number {
  if (encoder) return encoder.encode(s).byteLength;
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      const c2 = s.charCodeAt(i + 1);
      if (c2 >= 0xdc00 && c2 <= 0xdfff) {
        n += 4;
        i++;
      } else {
        n += 3;
      }
    } else {
      n += 3;
    }
  }
  return n;
}

function stableSerialize(val: unknown, seen: unknown[]): string | undefined {
  if (val === null) return 'null';
  const t = typeof val;
  if (t === 'boolean') return val ? 'true' : 'false';
  if (t === 'number') return Number.isFinite(val as number) ? String(val) : 'null';
  if (t === 'string') return JSON.stringify(val);
  if (t === 'bigint') throw new TypeError('Do not know how to serialize a BigInt');
  if (t !== 'object') return undefined;
  const obj = val as Record<string, unknown>;
  if (seen.indexOf(val) >= 0) {
    throw new TypeError('Converting circular structure to JSON');
  }
  seen.push(val);
  try {
    if (typeof obj.toJSON === 'function') {
      return stableSerialize((obj.toJSON as () => unknown)(), seen);
    }
    if (Array.isArray(val)) {
      return (
        '[' +
        val.map((item) => {
          const s = stableSerialize(item, seen);
          return s === undefined ? 'null' : s;
        }).join(',') +
        ']'
      );
    }
    const keys = Object.keys(obj).sort();
    const parts: string[] = [];
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      const s = stableSerialize(obj[k], seen);
      if (s !== undefined) parts.push(JSON.stringify(k) + ':' + s);
    }
    return '{' + parts.join(',') + '}';
  } finally {
    seen.pop();
  }
}

function isPlainRecord(v: unknown): v is Record<string, unknown> {
  return !!v && typeof v === 'object' && !Array.isArray(v);
}

function isMcpGuestWindow(win: any): boolean {
  if (!win) return false;
  if (win.AetherPlugins?.mcp_app_guest != null) return true;
  if (!win.parent) return false;
  if (win.parent === win && win.__AE_MCP_NATIVE_HOST__ !== true) return false;
  if (win.__AE_MCP_APP__ === true) return true;
  try {
    return new URLSearchParams(win.location?.search || '').get('aether_mcp_app') === '1';
  } catch (_) {
    return false;
  }
}

function parseState(stateJson: string): Record<string, unknown> | null {
  if (!stateJson || stateJson === 'null') return null;
  try {
    return JSON.parse(stateJson);
  } catch (_) {
    return null;
  }
}

function toPublic(entry: InternalEntry): RouterLocation {
  const loc: RouterLocation = {
    pathname: entry.pathname,
    search: entry.search,
    hash: entry.hash,
    state: parseState(entry.stateJson),
  };
  if (entry.hasTitle) loc.title = entry.title;
  return loc;
}

function readWindowLocation(win: any): {pathname: string; search: string; hash: string; href: string} {
  const loc = win?.location;
  const pathname = typeof loc?.pathname === 'string' ? loc.pathname : '';
  const rawSearch = typeof loc?.search === 'string' ? loc.search : '';
  const rawHash = typeof loc?.hash === 'string' ? loc.hash : '';
  const search = rawSearch === '?' ? '' : rawSearch;
  const hash = rawHash === '#' ? '' : rawHash;
  const href = typeof loc?.href === 'string' ? loc.href : pathname + search + hash;
  return {pathname, search, hash, href};
}

function mergeSearch(currentSearch: string, query: Record<string, string | null | undefined>): string {
  const params = new URLSearchParams(currentSearch.startsWith('?') ? currentSearch.slice(1) : currentSearch);
  for (const k of Object.keys(query)) {
    const v = query[k];
    if (v === undefined) continue;
    if (v === null) params.delete(k);
    else params.set(k, String(v));
  }
  const s = params.toString();
  return s ? '?' + s : '';
}

function buildSameRouteUrl(win: any, pathname: string, search: string, hash: string): string {
  try {
    const u = new URL(win.location.href);
    u.pathname = pathname;
    u.search = search;
    u.hash = hash;
    return u.toString();
  } catch (_) {
    return pathname + search + hash;
  }
}

function wrapHistoryState(
  prev: unknown,
  meta: LocMeta,
  parsedState: Record<string, unknown> | null,
): Record<string, unknown> {
  const prevRec = isPlainRecord(prev) ? prev : null;
  const wasOurs = Boolean(prevRec?.__aetherLoc);
  const base: Record<string, unknown> = prevRec ? {...prevRec} : {};
  base.__aetherLoc = true;
  base.__aeLoc = meta;
  if (!prevRec || wasOurs || !('state' in prevRec)) base.state = parsedState;
  if (meta.hasTitle && (!prevRec || wasOurs || !('title' in prevRec))) {
    base.title = meta.title;
  }
  return base;
}

/**
 * Installs `location`, `pushLocation`, `replaceLocation`, and `onLocationChange`
 * onto `router` and returns a teardown callback that removes window listeners.
 */
export function installRouterLocation(win: any, router: any): () => void {
  if (typeof win.__ae_loc_dispose === 'function') {
    win.__ae_loc_dispose();
  }

  let routeId = nextRouteId++;
  let seq = 0;
  let forceInMemory = false;
  let baseTagged = false;
  let bound = false;
  let disposed = false;
  let baseTitle: string | null = null;
  let baseSearch = '';
  let baseHash = '';
  let cur: InternalEntry | null = null;
  let memStack: InternalEntry[] = [];
  let memIndex = -1;
  const listeners: Array<{
    fn: (loc: RouterLocation, info: RouterLocationChangeInfo) => void;
    active: boolean;
  }> = [];

  const canUseBrowserHistory = (): boolean => {
    if (forceInMemory || !win) return false;
    if (win.Aether?.isCurrentRouteTrusted?.() !== true) return false;
    if (isMcpGuestWindow(win)) return false;
    const origin = win.location?.origin;
    if (!origin || origin === 'null') return false;
    if (
      !win.history ||
      typeof win.history.pushState !== 'function' ||
      typeof win.history.replaceState !== 'function'
    ) {
      return false;
    }
    return true;
  };

  const seed = (overrideRoute?: string, forceNewRouteId = false): InternalEntry => {
    const wl = readWindowLocation(win);
    let pathname = wl.pathname;
    let search = wl.search;
    let hash = wl.hash;
    if (typeof overrideRoute === 'string' && overrideRoute.length > 0) {
      try {
        const u = new URL(overrideRoute, win.location?.href || 'http://localhost');
        pathname = u.pathname;
        search = u.search === '?' ? '' : u.search;
        hash = u.hash === '#' ? '' : u.hash;
      } catch (_) {}
    }
    const meta = !forceNewRouteId && win?.history?.state?.__aetherLoc
      ? (win.history.state.__aeLoc as LocMeta | undefined)
      : undefined;
    const docTitle = typeof win?.document?.title === 'string' ? win.document.title : '';
    baseTitle = docTitle;
    baseSearch = search;
    baseHash = hash;
    baseTagged = Boolean(meta && typeof meta.r === 'number');
    routeId = baseTagged && meta ? meta.r : nextRouteId++;
    if (routeId >= nextRouteId) nextRouteId = routeId + 1;
    seq = baseTagged && meta && typeof meta.s === 'number' ? meta.s : 0;
    const entry: InternalEntry = {
      pathname,
      search,
      hash,
      stateJson: meta && typeof meta.stateJson === 'string' ? meta.stateJson : 'null',
      hasTitle: meta ? meta.hasTitle === true : true,
      title: meta && meta.hasTitle ? String(meta.title ?? '') : docTitle,
    };
    cur = entry;
    memStack = [entry];
    memIndex = 0;
    return entry;
  };

  const onSpaNav = (e?: any): void => {
    if (disposed) return;
    const wl = readWindowLocation(win);
    const hs = win?.history?.state as any;
    if (e?.detail?.isPopState) {
      // On cross-route `popstate`, keep the restored `win.location` (including `base_path`,
      // `search`, `hash`) and `__aeLoc` `routeId`/`stateJson` instead of overwriting with
      // `detail.route`.
      if (
        cur &&
        wl.pathname === cur.pathname &&
        wl.search === cur.search &&
        wl.hash === cur.hash &&
        (!hs?.__aetherLoc || hs.__aeLoc?.r === routeId)
      ) {
        return;
      }
      seed(undefined, false);
      return;
    }
    // If an `aether:navigation-complete` listener already called `pushLocation`/`replaceLocation`
    // for this freshly-seeded route, don't wipe it on the follow-up `__ae_loc_sync()`.
    if (!e && hs?.__aetherLoc && hs.__aeLoc?.r === routeId && baseTagged) {
      return;
    }
    const detailRoute = e?.detail && typeof e.detail.route === 'string' ? e.detail.route : undefined;
    const useDetail = Boolean(
      detailRoute && cur && wl.pathname === cur.pathname && wl.search === cur.search && wl.hash === cur.hash,
    );
    seed(useDetail ? detailRoute : undefined, true);
  };

  const ensureCurrent = (): InternalEntry => {
    if (canUseBrowserHistory()) bind();
    const wl = readWindowLocation(win);
    if (!cur || wl.pathname !== cur.pathname) {
      return seed();
    }
    return cur;
  };

  const emit = (source: 'pop' | 'push' | 'replace', entry: InternalEntry): void => {
    if (listeners.length === 0) return;
    const snap = listeners.slice();
    for (let i = 0; i < snap.length; i++) {
      if (!snap[i].active) continue;
      try {
        snap[i].fn(toPublic(entry), {source});
      } catch (e) {
        console.error(e);
      }
    }
  };

  const applyDocTitle = (title: string): void => {
    if (canUseBrowserHistory() && win.document) {
      try {
        win.document.title = title;
      } catch (_) {}
    }
  };

  const isSameRoutePop = (e: PopStateEvent | any): boolean => {
    if (disposed || !cur) return false;
    const wl = readWindowLocation(win);
    if (wl.pathname !== cur.pathname) return false;
    const st = e?.state;
    if (st && st.__aetherLoc && st.__aeLoc && st.__aeLoc.r === routeId) {
      return true;
    }
    if (st == null && wl.search === cur.search && wl.hash !== cur.hash) {
      return true;
    }
    return false;
  };

  const onPopState = (e: PopStateEvent): void => {
    if (disposed) return;
    const wl = readWindowLocation(win);
    if (!cur || wl.pathname !== cur.pathname) {
      seed();
      return;
    }
    const st = e?.state as any;
    if (st && st.inPageRoute && !st.__aetherLoc) {
      return;
    }
    if (st && st.__aetherLoc && st.__aeLoc && st.__aeLoc.r === routeId) {
      const meta = st.__aeLoc as LocMeta;
      const prevSeq = seq;
      seq = typeof meta.s === 'number' ? meta.s : seq;
      const prevTitle = cur.title;
      const next: InternalEntry = {
        pathname: wl.pathname,
        search: wl.search,
        hash: wl.hash,
        stateJson: typeof meta.stateJson === 'string' ? meta.stateJson : 'null',
        hasTitle: meta.hasTitle === true,
        title: meta.hasTitle ? String(meta.title ?? '') : '',
      };
      const unchanged =
        next.search === cur.search &&
        next.hash === cur.hash &&
        next.stateJson === cur.stateJson &&
        meta.s === prevSeq;
      cur = next;
      if (next.hasTitle && next.title !== prevTitle) applyDocTitle(next.title);
      if (!unchanged) emit('pop', next);
      return;
    }
    if (wl.search !== cur.search || wl.hash !== cur.hash) {
      const returningToBase = wl.search === baseSearch && wl.hash === baseHash;
      const prevTitle = cur.title;
      const restoredTitle = returningToBase && baseTitle !== null ? baseTitle : cur.title;
      const next: InternalEntry = {
        pathname: wl.pathname,
        search: wl.search,
        hash: wl.hash,
        stateJson: 'null',
        hasTitle: returningToBase ? baseTitle !== null : cur.hasTitle,
        title: restoredTitle,
      };
      cur = next;
      if (returningToBase && baseTitle !== null && baseTitle !== prevTitle) applyDocTitle(baseTitle);
      emit('pop', next);
    }
  };

  const onHashChange = (): void => {
    if (disposed) return;
    const wl = readWindowLocation(win);
    if (!cur || wl.pathname !== cur.pathname) return;
    if (wl.search === cur.search && wl.hash === cur.hash) return;
    const next: InternalEntry = {
      pathname: wl.pathname,
      search: wl.search,
      hash: wl.hash,
      stateJson: 'null',
      hasTitle: cur.hasTitle,
      title: cur.title,
    };
    cur = next;
    emit('pop', next);
  };

  const bind = (): void => {
    if (bound || disposed || typeof win?.addEventListener !== 'function') return;
    bound = true;
    win.addEventListener('popstate', onPopState);
    win.addEventListener('hashchange', onHashChange);
    win.addEventListener('aether:navigation-complete', onSpaNav);
    win.__ae_loc_is_same_route = isSameRoutePop;
    win.__ae_loc_sync = onSpaNav;
  };

  const pushOrReplaceMemory = (entry: InternalEntry, replace: boolean): void => {
    if (memStack.length === 0) {
      memStack = [entry];
      memIndex = 0;
      return;
    }
    if (replace) {
      memStack[memIndex] = entry;
    } else {
      if (memIndex < memStack.length - 1) {
        memStack.length = memIndex + 1;
      }
      memStack.push(entry);
      if (memStack.length > MAX_STACK_DEPTH) {
        memStack.shift();
      }
      memIndex = memStack.length - 1;
    }
  };

  const update = (opts: UpdateLocationOptions | undefined, replace: boolean): void => {
    const o = (opts && typeof opts === 'object' ? opts : {}) as Record<string, unknown>;
    if (o.pathname !== undefined) {
      throw new TypeError('SecurityError: same-route location update cannot change pathname');
    }
    const base = ensureCurrent();
    const nextSearch =
      o.query !== undefined && o.query !== null && typeof o.query === 'object'
        ? mergeSearch(base.search, o.query as Record<string, string | null | undefined>)
        : base.search;
    let nextHash = base.hash;
    if (o.hash !== undefined) {
      if (o.hash === null || o.hash === '') {
        nextHash = '';
      } else {
        const hs = String(o.hash);
        nextHash = hs === '#' ? '' : hs.startsWith('#') ? hs : '#' + hs;
      }
    }
    let nextStateJson: string;
    if (o.state === undefined) {
      nextStateJson = replace ? base.stateJson : 'null';
    } else if (o.state === null) {
      nextStateJson = 'null';
    } else {
      const s = stableSerialize(o.state, []);
      if (s === undefined) {
        throw new TypeError('Location state must be JSON-serializable');
      }
      nextStateJson = s;
    }
    const hasTitle = o.title !== undefined && o.title !== null;
    const nextTitle = hasTitle ? String(o.title) : '';

    if (utf8Len(nextSearch) > MAX_SEARCH_BYTES) {
      throw new RangeError(`Location search exceeds ${MAX_SEARCH_BYTES} bytes`);
    }
    if (utf8Len(nextHash) > MAX_HASH_BYTES) {
      throw new RangeError(`Location hash exceeds ${MAX_HASH_BYTES} bytes`);
    }
    if (utf8Len(nextStateJson) > MAX_STATE_BYTES) {
      throw new RangeError(`Location state exceeds ${MAX_STATE_BYTES} bytes`);
    }
    if (hasTitle && utf8Len(nextTitle) > MAX_TITLE_BYTES) {
      throw new RangeError(`Location title exceeds ${MAX_TITLE_BYTES} bytes`);
    }

    if (
      !replace &&
      nextSearch === base.search &&
      nextHash === base.hash &&
      nextStateJson === base.stateJson
    ) {
      return;
    }

    const mutableBrowser = canUseBrowserHistory();
    const next: InternalEntry = {
      pathname: base.pathname,
      search: nextSearch,
      hash: nextHash,
      stateJson: nextStateJson,
      hasTitle: mutableBrowser ? (hasTitle ? true : base.hasTitle) : false,
      title: mutableBrowser ? (hasTitle ? nextTitle : base.title) : '',
    };

    if (mutableBrowser) {
      bind();
      try {
        if (!replace && !baseTagged) {
          const initTitle = base.hasTitle
            ? base.title
            : (baseTitle ?? (typeof win.document?.title === 'string' ? win.document.title : ''));
          const baseMeta: LocMeta = {
            r: routeId,
            s: seq,
            stateJson: base.stateJson,
            hasTitle: true,
            title: initTitle,
          };
          win.history.replaceState(
            wrapHistoryState(win.history.state, baseMeta, parseState(base.stateJson)),
            '',
            win.location.href,
          );
          baseTagged = true;
          baseTitle = initTitle;
        }
        const nextSeq = replace ? seq : seq + 1;
        const nextMeta: LocMeta = {
          r: routeId,
          s: nextSeq,
          stateJson: next.stateJson,
          hasTitle: next.hasTitle,
          title: next.title,
        };
        const prevHist = win.history.state;
        const wrapped = wrapHistoryState(
          replace ? prevHist : undefined,
          nextMeta,
          parseState(next.stateJson),
        );
        // Preserve SPA `route` and in-page `<Router historyMode="browser">` metadata on push.
        if (!replace && isPlainRecord(prevHist)) {
          if (typeof prevHist.route === 'string') wrapped.route = prevHist.route;
          if (prevHist.inPageRoute) wrapped.inPageRoute = prevHist.inPageRoute;
          if (typeof prevHist.subroute === 'string') wrapped.subroute = prevHist.subroute;
        }
        const nextUrl = buildSameRouteUrl(win, next.pathname, next.search, next.hash);
        if (replace) {
          win.history.replaceState(wrapped, '', nextUrl);
          baseTagged = true;
          if (seq === 0) {
            baseTitle = next.hasTitle ? next.title : baseTitle;
            baseSearch = next.search;
            baseHash = next.hash;
          }
        } else {
          win.history.pushState(wrapped, '', nextUrl);
          seq = nextSeq;
        }
        cur = next;
        pushOrReplaceMemory(next, replace);
        if (hasTitle && win.document) {
          try {
            win.document.title = nextTitle;
          } catch (_) {}
        }
        emit(replace ? 'replace' : 'push', next);
        return;
      } catch (err: any) {
        if (err?.name === 'SecurityError' || err?.code === 18) {
          forceInMemory = true;
        } else {
          throw err;
        }
      }
    }

    // In-memory-only fallback (untrusted routes, MCP App guests, opaque origins).
    cur = next;
    pushOrReplaceMemory(next, replace);
    emit(replace ? 'replace' : 'push', next);
  };

  const origBack = typeof router.back === 'function' ? router.back.bind(router) : null;
  const origForward = typeof router.forward === 'function' ? router.forward.bind(router) : null;

  router.back = () => {
    if (!canUseBrowserHistory() && memIndex > 0) {
      memIndex--;
      cur = memStack[memIndex];
      emit('pop', cur);
      return;
    }
    origBack?.();
  };
  router.forward = () => {
    if (!canUseBrowserHistory() && memIndex >= 0 && memIndex < memStack.length - 1) {
      memIndex++;
      cur = memStack[memIndex];
      emit('pop', cur);
      return;
    }
    origForward?.();
  };
  router.location = (): RouterLocation => toPublic(ensureCurrent());
  router.pushLocation = (opts?: UpdateLocationOptions): void => update(opts, false);
  router.replaceLocation = (opts?: UpdateLocationOptions): void => update(opts, true);
  router.onLocationChange = (
    cb: (loc: RouterLocation, info: RouterLocationChangeInfo) => void,
  ): (() => void) => {
    if (typeof cb !== 'function') return () => {};
    ensureCurrent();
    if (canUseBrowserHistory()) bind();
    const entry = {fn: cb, active: true};
    listeners.push(entry);
    return () => {
      if (!entry.active) return;
      entry.active = false;
      const idx = listeners.indexOf(entry);
      if (idx >= 0) listeners.splice(idx, 1);
    };
  };

  const dispose = (): void => {
    if (disposed) return;
    disposed = true;
    listeners.length = 0;
    if (bound && typeof win?.removeEventListener === 'function') {
      win.removeEventListener('popstate', onPopState);
      win.removeEventListener('hashchange', onHashChange);
      win.removeEventListener('aether:navigation-complete', onSpaNav);
      bound = false;
    }
    if (win.__ae_loc_is_same_route === isSameRoutePop) {
      delete win.__ae_loc_is_same_route;
    }
    if (win.__ae_loc_sync === onSpaNav) {
      delete win.__ae_loc_sync;
    }
    if (win.__ae_loc_dispose === dispose) {
      delete win.__ae_loc_dispose;
    }
  };
  win.__ae_loc_dispose = dispose;
  return dispose;
}
