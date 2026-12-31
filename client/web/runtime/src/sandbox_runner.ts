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

// @ts-nocheck -- this is the frame's code, kept as close as possible to the
// text it replaced (the former inline `runnerHtml` template in
// plugins/sandbox.ts); it has no typed callers.

// client/web/runtime/src/sandbox_runner.ts
//
// The sandbox frame's runner. `IframeSandbox` (plugins/sandbox.ts) creates a
// `sandbox="allow-scripts"` frame (opaque origin) whose document is a fixed
// shell with one `<script src>` pointing here; there is no inline script in
// the frame. The frame inherits the page's Content-Security-Policy, which
// allows only 'self' plus the hashes of the page's own inline scripts, so the
// runner has to be a static same-origin file rather than inline text whose
// hash the page could not know.
//
// Built on its own as a classic IIFE script (esbuild --format=iife); nothing
// here is exported. It reads only compile-time constants: everything that
// used to be interpolated into the template is imported below, and nothing
// per-session was interpolated (per-request values -- state, sys info, route
// script URLs -- already arrive by postMessage).
//
// The same file plays one of three roles, chosen when it starts:
//
// 1. Relay (the frame's window, normal case). The frame starts a dedicated
//    Worker from a blob that does nothing but `importScripts` this file, and
//    from then on only forwards messages between the page and the worker.
//    No guest code ever runs in the frame's window.
// 2. Runner, in the worker. Route scripts, handlers and canvas draw
//    functions run here, on their own thread. A guest that never yields
//    (`while (true) {}`) therefore no longer stalls the page's event loop --
//    which a same-tab srcdoc frame shares -- so the page's watchdogs still
//    fire, and tearing the frame down kills the worker with it. The worker's
//    origin is the frame's (opaque), and it inherits the frame's CSP.
// 3. Runner, in the frame's window (fallback). Used when no worker can be
//    started: no Worker/Blob, no module-worker support (which shipped with
//    `import()` in workers, needed for route scripts), a CSP without
//    `worker-src blob:`, or a worker that fails or does not report ready in
//    time. This is the pre-worker behaviour.
//
// The page treats both the same; IPC_SANDBOX_READY's `worker` flag says
// which one answered.

import {
  CanvasStateGate,
  estimateTextMetrics,
  frameFormat,
  resolveCanvasDrawFn,
  runCanvasTick,
} from './canvas2d_codec';
import {AE, SANDBOX_NODE_METHODS} from './constants';
import {
  formatDateTime,
  formatList,
  formatMessage,
  formatNumber,
  formatRelativeTime,
  isValidBcp47Tag,
  localeToDirection,
  messageExists,
  toFixed,
} from './i18n_format';
import {MAX_LOCATION_STATE_BYTES, stableSerialize} from './stable_json';
import {TT_POLICY_NAME} from './trusted_types';

// The runner's global object: the frame's window, or the worker's scope.
const G: any = globalThis;

declare const WorkerGlobalScope: any;
const IN_WORKER =
  typeof WorkerGlobalScope !== 'undefined' && G instanceof WorkerGlobalScope;

/**
 * Sends a message to the page: `window.parent.postMessage` in the frame, the
 * worker's own `postMessage` (which the relay forwards) in a worker. Set by
 * `startRunner` before any guest code runs, so a guest that replaces
 * `postMessage` does not reroute the runner's replies.
 */
let postToPage: (
  message: unknown,
  transfer?: Transferable[],
) => void = () => {};

const pendingFetches = new Map();
const pendingHostCalls = new Map();
const IPC_HOST_INVOKE_RESPONSE = '__AE_HOST_INVOKE_RESPONSE__';
const MAX_HOST_FN_ID_BYTES = 256;
const MAX_PENDING_HOST_CALLS = 32;
const hostHasOwn = Object.prototype.hasOwnProperty;
const hostTextEncoder =
  typeof TextEncoder === 'function' ? new TextEncoder() : null;
let hostRpcSeq = 0;
// One context for the life of the frame. The route's module runs here once
// and registers its helpers on Aether.helpers; every later handler, and every
// helper closure the module created, must see the same Aether and the same
// state object. Each request refreshes the store in place rather than
// replacing it.
const stateStore = {};
const warnedGuest = {};
let currentSys = Object.freeze({
  platform: 'Web',
  theme: 'light',
  colorScheme: 'light',
  viewportWidth: 1024,
  viewportHeight: 768,
  fontScale: 1,
});
let guestCtx = null;
let resetSandboxLocationForRoute = null;

/** How many timeouts, and how many intervals, a guest may have running. */
const MAX_GUEST_TIMEOUTS = 3;
const MAX_GUEST_INTERVALS = 8;
/** How many of a guest's fetches may be unanswered; the page enforces it too. */
const MAX_PENDING_FETCHES = 32;

/**
 * Clamps guest timers: a delay of at least `SECURITY_MIN_DELAY_MS_UNTRUSTED`,
 * and a bounded number at once. Past the bound a timer is refused (id 0).
 */
function installTimerClamp() {
  const start = {
    setTimeout: G.setTimeout.bind(G),
    setInterval: G.setInterval?.bind(G),
  };
  const stop = {
    clearTimeout: G.clearTimeout?.bind(G),
    clearInterval: G.clearInterval?.bind(G),
  };
  const timeouts = new Set();
  const intervals = new Set();
  const clamp = (delayMs) =>
    Math.max(AE.SECURITY_MIN_DELAY_MS_UNTRUSTED, Number(delayMs) || 0);
  const run = (callback, args) => {
    if (typeof callback === 'function') callback.apply(null, args);
  };
  const refuse = (what, limit) => {
    console.warn(
      `[Aether Sandbox] ${what} refused: at most ${limit} may run at once.`,
    );
    return 0;
  };
  G.setTimeout = (callback, delayMs, ...args) => {
    if (timeouts.size >= MAX_GUEST_TIMEOUTS) {
      return refuse('setTimeout', MAX_GUEST_TIMEOUTS);
    }
    const id = start.setTimeout(() => {
      // First, so that a callback can start the next one in its place.
      timeouts.delete(id);
      run(callback, args);
    }, clamp(delayMs));
    timeouts.add(id);
    return id;
  };
  G.setInterval = (callback, delayMs, ...args) => {
    if (!start.setInterval || intervals.size >= MAX_GUEST_INTERVALS) {
      return refuse('setInterval', MAX_GUEST_INTERVALS);
    }
    const id = start.setInterval(() => run(callback, args), clamp(delayMs));
    intervals.add(id);
    return id;
  };
  // Either call ends either kind of timer, and an id may be a string, as in
  // browsers.
  const forget = (ids, id) => ids.delete(id) || ids.delete(Number(id));
  G.clearTimeout = G.clearInterval = (id) => {
    if (forget(timeouts, id)) stop.clearTimeout?.(id);
    else if (forget(intervals, id)) stop.clearInterval?.(id);
  };
}

/**
 * Takes away the platform's own ways to reach the network or start a thread.
 * The frame's CSP is what stops requests (`sandboxPolicy` in
 * plugins/sandbox.ts); this lets guest code that checks for one see that it is
 * not there, keeps the timer clamp from being escaped through a worker of its
 * own, and covers `RTCPeerConnection`, which no CSP directive does.
 */
function removeGuestEgress() {
  for (const name of [
    'XMLHttpRequest',
    'WebSocket',
    'WebSocketStream',
    'WebTransport',
    'EventSource',
    'RTCPeerConnection',
    'webkitRTCPeerConnection',
    'Worker',
    'SharedWorker',
    'importScripts',
  ]) {
    if (!(name in G)) continue;
    try {
      Object.defineProperty(G, name, {
        value: undefined,
        writable: false,
        configurable: false,
      });
    } catch (_) {}
  }
}

function computeStateDelta(original, current) {
  const delta = {};
  if (!original || !current || typeof current !== 'object') return delta;
  for (const key of Object.keys(current)) {
    if (key === '__proto__' || key === 'constructor' || key === 'prototype') {
      continue;
    }
    if (JSON.stringify(original[key]) !== JSON.stringify(current[key])) {
      delta[key] = current[key];
    }
  }
  return delta;
}

function makeSandboxHeaders(raw) {
  const map = Object.create(null);
  if (raw && typeof raw === 'object') {
    for (const k of Object.keys(raw)) {
      const lower = String(k).trim().toLowerCase();
      if (!lower || lower === 'set-cookie' || lower === 'set-cookie2') continue;
      map[lower] = String(raw[k]);
    }
  }
  return Object.freeze({
    get: (name) => {
      const k = String(name == null ? '' : name)
        .trim()
        .toLowerCase();
      return Object.prototype.hasOwnProperty.call(map, k) ? map[k] : null;
    },
    has: (name) => {
      const k = String(name == null ? '' : name)
        .trim()
        .toLowerCase();
      return Object.prototype.hasOwnProperty.call(map, k);
    },
  });
}

function makeSandboxAbortError(reason) {
  if (reason !== undefined) return reason;
  const err = new Error('The operation was aborted.');
  err.name = 'AbortError';
  return err;
}

function sandboxedFetch(url, options) {
  let opts;
  let signal;
  let wireOpts;
  try {
    opts = options && typeof options === 'object' ? options : {};
    signal = opts.signal;
    if (signal && signal.aborted) {
      return Promise.reject(makeSandboxAbortError(signal.reason));
    }
    wireOpts = {};
    if (opts.method !== undefined) wireOpts.method = opts.method;
    if (opts.headers !== undefined) {
      if (typeof Headers === 'function' && opts.headers instanceof Headers) {
        const plain = {};
        opts.headers.forEach((v, k) => {
          plain[k] = v;
        });
        wireOpts.headers = plain;
      } else {
        wireOpts.headers = opts.headers;
      }
    }
    if (opts.body !== undefined) wireOpts.body = opts.body;
    if (opts.timeoutMs !== undefined) wireOpts.timeoutMs = opts.timeoutMs;
    if (opts.maxBytes !== undefined) wireOpts.maxBytes = opts.maxBytes;
    if (opts.cache !== undefined) wireOpts.cache = opts.cache;
    if (
      opts.secretHeaders !== undefined &&
      opts.secretHeaders !== null &&
      !(Array.isArray(opts.secretHeaders) && opts.secretHeaders.length === 0)
    ) {
      const err = new Error('SecurityError: secretHeaders are only allowed on trusted routes');
      err.name = 'SecurityError';
      return Promise.reject(err);
    }
    const isBlobField = (v) =>
      v !== undefined &&
      v !== null &&
      v !== '' &&
      !(Array.isArray(v) && v.length === 0) &&
      !(typeof v === 'object' && !Array.isArray(v) && Object.keys(v).length === 0);
    if (
      (typeof opts.responseType === 'string' &&
        opts.responseType.trim().toLowerCase() === 'blob') ||
      isBlobField(opts.bodyBlobId) ||
      isBlobField(opts.bodyMultipart) ||
      isBlobField(opts.bodyBlobSubstitutions)
    ) {
      const err = new Error('SecurityError: blob fetch options are only available on trusted routes');
      err.name = 'SecurityError';
      return Promise.reject(err);
    }
  } catch (err) {
    return Promise.reject(err);
  }
  return new Promise((resolve, reject) => {
    const rpcId =
      'fetch_' + Math.random().toString(36).slice(2) + '_' + Date.now();
    let onAbort = null;
    const cleanup = () => {
      if (signal && onAbort && typeof signal.removeEventListener === 'function') {
        try {
          signal.removeEventListener('abort', onAbort);
        } catch {}
      }
      onAbort = null;
    };
    if (signal && typeof signal.addEventListener === 'function') {
      onAbort = () => {
        if (!pendingFetches.delete(rpcId)) return;
        cleanup();
        postToPage({
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH_ABORT',
          rpcId,
          payload: {},
        });
        reject(makeSandboxAbortError(signal.reason));
      };
      signal.addEventListener('abort', onAbort, {once: true});
    }
    if (pendingFetches.size >= MAX_PENDING_FETCHES) {
      cleanup();
      reject(
        new Error(
          `fetch: at most ${MAX_PENDING_FETCHES} requests may be in flight`,
        ),
      );
      return;
    }
    pendingFetches.set(rpcId, {resolve, reject, cleanup});
    try {
      postToPage({
        type: AE.IPC_HOST_RPC,
        actionType: 'FETCH',
        rpcId,
        payload: {url: String(url || ''), options: wireOpts},
      });
    } catch (err) {
      pendingFetches.delete(rpcId);
      cleanup();
      reject(err);
    }
  });
}

function createSandboxStorageProxy(area, stateTarget, postRpc) {
  const prefix = area === 'session' ? 'sandbox.session.' : 'sandbox.storage.';
  return new Proxy(
    {},
    {
      get(_, k) {
        const s = String(k);
        if (s === 'getItem') {
          return (key) => stateTarget[prefix + key];
        }
        if (s === 'setItem') {
          return (key, val) => {
            stateTarget[prefix + key] = val;
            postRpc('STORAGE_MUTATE', {
              area,
              key: String(key),
              value: val,
              op: 'set',
            });
          };
        }
        if (s === 'removeItem') {
          return (key) => {
            delete stateTarget[prefix + key];
            postRpc('STORAGE_MUTATE', {
              area,
              key: String(key),
              op: 'remove',
            });
          };
        }
        if (s === 'clear') {
          return () => {
            for (const p of Object.keys(stateTarget)) {
              if (p.startsWith(prefix)) delete stateTarget[p];
            }
            postRpc('STORAGE_CLEAR', {area});
          };
        }
        return stateTarget[prefix + s];
      },
      set(_, k, v) {
        const s = String(k);
        stateTarget[prefix + s] = v;
        postRpc('STORAGE_MUTATE', {area, key: s, value: v, op: 'set'});
        return true;
      },
      deleteProperty(_, k) {
        const s = String(k);
        delete stateTarget[prefix + s];
        postRpc('STORAGE_MUTATE', {area, key: s, op: 'remove'});
        return true;
      },
      has(_, k) {
        return prefix + String(k) in stateTarget;
      },
      ownKeys(_) {
        const keys = [];
        for (const p of Object.keys(stateTarget)) {
          if (p.startsWith(prefix)) keys.push(p.slice(prefix.length));
        }
        return keys;
      },
      getOwnPropertyDescriptor() {
        return {enumerable: true, configurable: true};
      },
    },
  );
}

function sandboxedHostInvoke(functionId, args) {
  if (functionId == null || functionId === '') {
    return Promise.reject(new Error('Aether.host: functionId must not be empty'));
  }
  if (typeof functionId !== 'string') {
    return Promise.reject(new Error('Aether.host: functionId must be a string'));
  }
  const id = functionId;
  if (
    id.length > MAX_HOST_FN_ID_BYTES ||
    (hostTextEncoder
      ? hostTextEncoder.encode(id).byteLength
      : id.length * 3) > MAX_HOST_FN_ID_BYTES
  ) {
    return Promise.reject(
      new Error(
        'Aether.host: functionId exceeds maximum length of ' +
          MAX_HOST_FN_ID_BYTES +
          ' bytes',
      ),
    );
  }
  if (id.startsWith('aether.')) {
    const err = new Error(
      "SecurityError: reserved host function '" +
        id +
        "' is blocked on untrusted routes",
    );
    err.name = 'SecurityError';
    return Promise.reject(err);
  }
  if (pendingHostCalls.size >= MAX_PENDING_HOST_CALLS) {
    return Promise.reject(new Error('Aether.host: too many concurrent calls'));
  }
  const wireArgs =
    args && typeof args === 'object' && !Array.isArray(args) ? args : undefined;
  return new Promise((resolve, reject) => {
    const rpcId = 'host_' + ++hostRpcSeq + '_' + Date.now();
    pendingHostCalls.set(rpcId, {resolve, reject});
    try {
      postToPage({
        type: AE.IPC_HOST_RPC,
        actionType: 'HOST_INVOKE',
        rpcId,
        payload:
          wireArgs !== undefined ? {functionId: id, args: wireArgs} : {functionId: id},
      });
    } catch (err) {
      pendingHostCalls.delete(rpcId);
      reject(err);
    }
  });
}

const frozenSandboxedHost = Object.freeze(sandboxedHostInvoke);

function buildSandboxAetherContext(stateSnapshot) {
  const postHostRpc = (actionType, payload, rpcId) => {
    const id = rpcId || 'rpc_' + Math.random().toString(36).slice(2);
    postToPage({type: AE.IPC_HOST_RPC, rpcId: id, actionType, payload});
    return id;
  };
  const locEncoder = typeof TextEncoder === 'function' ? new TextEncoder() : null;
  const locParseRoute = (raw) => {
    const str = typeof raw === 'string' ? raw : '';
    const hIdx = str.indexOf('#');
    const hash = hIdx >= 0 && hIdx + 1 < str.length ? str.slice(hIdx) : '';
    const beforeHash = hIdx >= 0 ? str.slice(0, hIdx) : str;
    const qIdx = beforeHash.indexOf('?');
    const search = qIdx >= 0 && qIdx + 1 < beforeHash.length ? beforeHash.slice(qIdx) : '';
    const pathname = qIdx >= 0 ? beforeHash.slice(0, qIdx) : beforeHash;
    return {pathname, search, hash};
  };
  const locMakeBase = (raw) => Object.assign(locParseRoute(raw), {stateJson: 'null', hasTitle: false, title: ''});
  let locSeedRoute = typeof stateSnapshot['sys.active_route'] === 'string'
    ? stateSnapshot['sys.active_route']
    : (currentSys && typeof currentSys.route === 'string' ? currentSys.route : '');
  const locStack = [locMakeBase(locSeedRoute)];
  let locIdx = 0;
  const locListeners = [];
  const locPublic = (e) => {
    let st = null;
    if (e.stateJson !== 'null') { try { st = JSON.parse(e.stateJson); } catch (_) { st = null; } }
    const out = {pathname: e.pathname, search: e.search, hash: e.hash, state: st};
    if (e.hasTitle) out.title = e.title;
    return out;
  };
  const locEmit = (source, e) => {
    for (const item of locListeners.slice()) {
      if (!item.active) continue;
      try { item.fn(locPublic(e), {source}); } catch (_) {}
    }
  };
  const locBytes = (s) => (locEncoder ? locEncoder.encode(s).byteLength : s.length * 3);
  const locUpdate = (opts, replace) => {
    const o = opts && typeof opts === 'object' ? opts : {};
    if (o.pathname !== undefined) throw new TypeError('SecurityError: same-route location update cannot change pathname');
    const base = locStack[locIdx];
    let search = base.search;
    if (o.query && typeof o.query === 'object') {
      const p = new URLSearchParams(search.startsWith('?') ? search.slice(1) : search);
      for (const k of Object.keys(o.query)) {
        const v = o.query[k];
        if (v === undefined) continue;
        if (v === null) p.delete(k); else p.set(k, String(v));
      }
      const s = p.toString();
      search = s ? '?' + s : '';
    }
    let hash = base.hash;
    if (o.hash !== undefined) {
      if (o.hash === null || o.hash === '') hash = '';
      else { const hs = String(o.hash); hash = hs === '#' ? '' : (hs.startsWith('#') ? hs : '#' + hs); }
    }
    let stateJson = o.state === undefined ? (replace ? base.stateJson : 'null') : (o.state === null ? 'null' : stableSerialize(o.state, MAX_LOCATION_STATE_BYTES, 'Location payload exceeds maximum size'));
    if (stateJson === undefined) throw new TypeError('Location state must be JSON-serializable');
    const hasTitle = o.title !== undefined && o.title !== null;
    const title = hasTitle ? String(o.title) : '';
    if (locBytes(search) > 65536 || locBytes(hash) > 65536 || locBytes(stateJson) > 262144 || (hasTitle && locBytes(title) > 4096)) {
      throw new RangeError('Location payload exceeds maximum size');
    }
    if (!replace && search === base.search && hash === base.hash && stateJson === base.stateJson) return;
    const next = {pathname: base.pathname, search, hash, stateJson, hasTitle: hasTitle ? true : (replace ? base.hasTitle : false), title: hasTitle ? title : (replace ? base.title : '')};
    if (replace) locStack[locIdx] = next;
    else {
      if (locIdx < locStack.length - 1) locStack.length = locIdx + 1;
      locStack.push(next);
      if (locStack.length > 200) locStack.shift();
      locIdx = locStack.length - 1;
    }
    locEmit(replace ? 'replace' : 'push', next);
  };
  resetSandboxLocationForRoute = (nextRoute) => {
    const r = typeof nextRoute === 'string' ? nextRoute : '';
    if (r === locSeedRoute) return;
    locSeedRoute = r;
    for (const item of locListeners) item.active = false;
    locListeners.length = 0;
    locStack.length = 0;
    locStack.push(locMakeBase(r));
    locIdx = 0;
  };
  const routerShim = {
    push: (target, options) => postHostRpc('NAVIGATE', {target, options}),
    replace: (target, options) =>
      postHostRpc('NAVIGATE', {
        target,
        options: Object.assign({}, options || {}, {replace: true}),
      }),
    back: () => {
      if (locIdx > 0) { locIdx--; locEmit('pop', locStack[locIdx]); return; }
      postHostRpc('NAVIGATE', {target: -1});
    },
    pop: () => routerShim.back(),
    forward: () => {
      if (locIdx < locStack.length - 1) { locIdx++; locEmit('pop', locStack[locIdx]); return; }
      postHostRpc('NAVIGATE', {target: 1});
    },
    // No-op in untrusted sandbox (host reload is not exposed to untrusted routes).
    reload: () => {},
    location: () => locPublic(locStack[locIdx]),
    pushLocation: (opts) => locUpdate(opts, false),
    replaceLocation: (opts) => locUpdate(opts, true),
    onLocationChange: (cb) => {
      if (typeof cb !== 'function' || locListeners.length >= 64) return () => {};
      const item = {fn: cb, active: true};
      locListeners.push(item);
      return () => { item.active = false; const i = locListeners.indexOf(item); if (i >= 0) locListeners.splice(i, 1); };
    },
  };
  const stripStatePrefix = (p) => (p.startsWith('state.') ? p.slice(6) : p);
  const isStorageKey = (p) =>
    typeof p === 'string' && /^(?:state\.)?(?:storage|session)(?:\.|$)/.test(p);
  const scopedStorageKey = (p) =>
    isStorageKey(p) ? 'sandbox.' + stripStatePrefix(p) : p;
  const stateProxy = new Proxy(stateSnapshot, {
    get(t, p) {
      return t[scopedStorageKey(p)];
    },
    has(t, p) {
      return scopedStorageKey(p) in t;
    },
    ownKeys(t) {
      return Reflect.ownKeys(t).filter((p) => !isStorageKey(p));
    },
    getOwnPropertyDescriptor(t, p) {
      return Reflect.getOwnPropertyDescriptor(t, scopedStorageKey(p));
    },
    set(t, p, v) {
      if (typeof p === 'string') {
        const tk = scopedStorageKey(p);
        t[tk] = v;
        postHostRpc('STATE_MUTATE', {key: tk, value: v});
        return true;
      }
      t[p] = v;
      return true;
    },
  });
  const nodeMethods = SANDBOX_NODE_METHODS;
  const readKey = (k) => {
    const key = String(k);
    const v = stateProxy[key];
    if (v === undefined && key.startsWith('sys.')) {
      const s = currentSys || {};
      return s[key.slice(4)];
    }
    return v;
  };
  const writeKey = (k, value) => {
    const key = String(k);
    const next = typeof value === 'function' ? value(readKey(key)) : value;
    stateProxy[key] = next;
    return next;
  };
  const nodeCall = (id, method, args) => {
    let safe = [];
    try {
      safe = JSON.parse(JSON.stringify(args.slice(0, 1)));
    } catch (_) {
      safe = [];
    }
    postHostRpc('NODE_CALL', {id, method, args: safe});
  };
  const refHandle = (id) => {
    const target = String(id);
    const h = {id: target};
    for (const m of nodeMethods) {
      h[m] = (...args) => {
        nodeCall(target, m, args);
      };
    }
    return h;
  };
  return {
    state: stateProxy,
    read: readKey,
    write: writeKey,
    ref(id) {
      return {current: refHandle(id)};
    },
    focus(id) {
      nodeCall(String(id), 'focus', []);
    },
    storage: createSandboxStorageProxy('storage', stateSnapshot, postHostRpc),
    session: createSandboxStorageProxy('session', stateSnapshot, postHostRpc),
    http: {
      get(url) {
        return sandboxedFetch(url).then((r) => r.text());
      },
      post(url, body) {
        return sandboxedFetch(url, {
          method: 'POST',
          body:
            typeof body === 'object'
              ? JSON.stringify(body)
              : String(body || ''),
        }).then((r) => r.text());
      },
      fetch: sandboxedFetch,
    },
    fetch: sandboxedFetch,
    navigate: (target, options) => postHostRpc('NAVIGATE', {target, options}),
    openUrl: (url) => postHostRpc('OPEN_URL', {target: String(url ?? '')}),
    router: routerShim,
    host: frozenSandboxedHost,
    secureStorage: Object.freeze({
      set: () => {
        const err = new Error('SecurityError: Aether.secureStorage is only available on trusted routes');
        err.name = 'SecurityError';
        return Promise.reject(err);
      },
      has: () => {
        const err = new Error('SecurityError: Aether.secureStorage is only available on trusted routes');
        err.name = 'SecurityError';
        return Promise.reject(err);
      },
      remove: () => {
        const err = new Error('SecurityError: Aether.secureStorage is only available on trusted routes');
        err.name = 'SecurityError';
        return Promise.reject(err);
      },
    }),
    // Host events are for the app's own routes.
    onHostEvent: () => () => {},
    haptics: (type) => postHostRpc('HAPTIC', {type: type || 'impact'}),
    clipboard: {
      writeText: (text) => {
        postHostRpc('CLIPBOARD_WRITE', {text: String(text || '')});
        return Promise.resolve();
      },
      readText: () =>
        Promise.reject(
          new Error(
            'SecurityError: Clipboard read access is denied in sandboxed layouts.',
          ),
        ),
    },
    share: (opts) => {
      postHostRpc('SHARE', opts || {});
      return Promise.resolve();
    },
    camera: {
      scanQrCode: () =>
        Promise.reject(
          new Error(
            'SecurityError: Direct camera access is denied in sandboxed layouts.',
          ),
        ),
      capturePhoto: () =>
        Promise.reject(
          new Error(
            'SecurityError: Direct camera access is denied in sandboxed layouts.',
          ),
        ),
    },
    dialog: {
      show: (title, message) => postHostRpc('DIALOG_SHOW', {title, message}),
      alert: (title, message) => {
        postHostRpc('DIALOG_SHOW', {title, message});
        return Promise.resolve();
      },
      confirm: () =>
        Promise.reject(
          new Error(
            'Synchronous modal dialogs are not permitted in sandboxed scripts.',
          ),
        ),
    },
    helpers: {},
    sys: currentSys,
    i18n: {
      get language() {
        return (
          readKey(AE.KEY_SYS_LOCALE) ||
          (currentSys && currentSys.locale) ||
          'en'
        );
      },
      get resolvedLanguage() {
        return (
          readKey(AE.KEY_SYS_LOCALE) ||
          (currentSys && currentSys.locale) ||
          'en'
        );
      },
      dir(lng) {
        if (typeof lng === 'string' && lng.trim()) {
          return localeToDirection(lng);
        }
        const d = readKey(AE.KEY_SYS_DIR) || (currentSys && currentSys.dir);
        return d === 'rtl' ? 'rtl' : 'ltr';
      },
      t(key, options) {
        return formatMessage(key, options);
      },
      exists(key, options) {
        const raw = typeof key === 'string' ? key.trim() : '';
        if (!raw) return false;
        const effectiveKey =
          options &&
          typeof options === 'object' &&
          typeof options.ns === 'string' &&
          options.ns.trim() &&
          !raw.includes(':')
            ? options.ns.trim() + ':' + raw
            : raw;
        return messageExists(effectiveKey);
      },
      changeLanguage(lng) {
        if (
          lng === undefined ||
          lng === null ||
          (typeof lng === 'string' && lng.trim() === '')
        ) {
          postHostRpc('SET_LOCALE', {locale: ''});
          return Promise.resolve();
        }
        if (typeof lng === 'string') {
          const tag = lng.trim().replace(/_/g, '-');
          if (isValidBcp47Tag(tag)) {
            postHostRpc('SET_LOCALE', {locale: tag});
          }
        }
        return Promise.resolve();
      },
    },
    now: () => Date.now(),
    formatDateTime,
    formatMessage,
    formatNumber,
    formatRelativeTime,
    formatList,
    toFixed,
    slice: (val, start, end) =>
      val != null && (typeof val === 'string' || Array.isArray(val))
        ? val.slice(start, end)
        : val,
  };
}

function installSandboxGlobals(ctx) {
  // Compiled `.sandbox.js` modules already include `prelude_head.js` (which
  // binds `StyleSheet`, `Platform`, `Dimensions`, `Alert`, `Haptics`,
  // `Clipboard`, `useRouter`, etc. against `Aether`), and hooks are lowered
  // at compile time to `Aether.read` / `Aether.write` / `Aether.ref`.
  G.Aether = ctx;
  G.__ae_state = ctx.state;
  G.fetch = ctx.fetch;
  G.formatDateTime = ctx.formatDateTime;
  G.formatMessage = ctx.formatMessage;
  G.formatNumber = ctx.formatNumber;
  G.formatRelativeTime = ctx.formatRelativeTime;
  G.formatList = ctx.formatList;
  G.toFixed = ctx.toFixed;
  G.i18n = ctx.i18n;
  G.useTranslation = (ns, options) => {
    const nsPrefix =
      typeof ns === 'string' && ns.trim()
        ? ns.trim()
        : Array.isArray(ns) && typeof ns[0] === 'string' && ns[0].trim()
          ? ns[0].trim()
          : '';
    const keyPrefix =
      options &&
      typeof options === 'object' &&
      typeof options.keyPrefix === 'string' &&
      options.keyPrefix.trim()
        ? options.keyPrefix.trim()
        : '';
    return {
      t(key, opts) {
        let k = String(key ?? '');
        if (keyPrefix && !k.includes(':')) {
          k = keyPrefix + '.' + k;
        }
        if (nsPrefix && !k.includes(':')) {
          k = nsPrefix + ':' + k;
        }
        return ctx.i18n.t(k, opts);
      },
      i18n: ctx.i18n,
      ready: true,
    };
  };
  try {
    Object.defineProperty(G, 'localStorage', {
      configurable: true,
      enumerable: true,
      get() {
        return ctx.storage;
      },
    });
    Object.defineProperty(G, 'sessionStorage', {
      configurable: true,
      enumerable: true,
      get() {
        return ctx.session;
      },
    });
  } catch (_) {}
}

// Each route's `__ae_derive` (the compiler's derived state), by route
// script URL, and the route the page shows now. A route module publishes its
// derive function on the shared `Aether.helpers`, where the next route's
// would replace it -- or, on a route with none, the last one would linger
// and keep writing that route's derived keys. So it is taken off the helpers
// once the module has run, and only the active route's runs.
const routeDerives = new Map();
const routeHelpers = new Map();
let activeRoute = null;

/** Replaces `guestCtx.helpers` entries in place with `src`'s saved helpers. */
function activateGuestHelpers(src) {
  if (!guestCtx || !guestCtx.helpers) return;
  for (const k of Object.keys(guestCtx.helpers)) delete guestCtx.helpers[k];
  const saved = src === null ? undefined : routeHelpers.get(src);
  if (saved) Object.assign(guestCtx.helpers, saved);
}

/** The active route's derive function, if its module defines one. */
function activeDerive() {
  const fn = activeRoute === null ? undefined : routeDerives.get(activeRoute);
  return typeof fn === 'function' ? fn : null;
}

/**
 * Runs the active route's `__ae_derive` after a handler or a page state
 * change, as the page's kernel does on a trusted route. A throwing
 * derivation is logged and leaves the last derived values.
 */
function runGuestDerive() {
  const fn = activeDerive();
  if (!fn) return;
  try {
    fn();
  } catch (err) {
    console.debug('[Aether Sandbox] Derived state failed:', err);
  }
}

function warnGuestOnce(key, message) {
  if (warnedGuest[key]) return;
  warnedGuest[key] = true;
  console.warn('[Aether Sandbox] ' + message);
}

function makeGuestEvent(snapshot, flags) {
  if (!snapshot) return undefined;
  const f = flags || {};
  const base = Object.assign({}, snapshot, {
    preventDefault() {
      if (!f.prevent) {
        warnGuestOnce(
          'preventDefault',
          'preventDefault() in a sandboxed handler had no effect: the page only applies it when the call is written in the handler itself.',
        );
      }
    },
    stopPropagation() {
      if (!f.stop) {
        warnGuestOnce(
          'stopPropagation',
          'stopPropagation() in a sandboxed handler had no effect: the page only applies it when the call is written in the handler itself.',
        );
      }
    },
    stopImmediatePropagation() {
      warnGuestOnce(
        'stopImmediatePropagation',
        'stopImmediatePropagation() has no effect in a sandboxed handler.',
      );
    },
  });
  return new Proxy(base, {
    get(t, p) {
      if (
        typeof p === 'string' &&
        !(p in t) &&
        p !== 'then' &&
        p !== 'toJSON'
      ) {
        warnGuestOnce(
          'read:' + p,
          'event.' + p + ' is not available to a sandboxed handler.',
        );
      }
      return t[p];
    },
  });
}

function refreshContext(state, sysInfo) {
  // A canvas tick carries no state (IPC_CANVAS_STATE sends it once per
  // change); without it the store keeps the last copy.
  if (state) {
    for (const k of Object.keys(stateStore)) delete stateStore[k];
    Object.assign(stateStore, JSON.parse(JSON.stringify(state)));
  }
  if (sysInfo) {
    const resolvedTheme = sysInfo.theme || sysInfo.colorScheme || 'light';
    currentSys = Object.freeze(
      Object.assign({}, sysInfo, {
        theme: resolvedTheme,
        colorScheme: sysInfo.colorScheme || resolvedTheme,
      }),
    );
  }
  if (!guestCtx) {
    guestCtx = buildSandboxAetherContext(stateStore);
    installSandboxGlobals(guestCtx);
  } else {
    const nextRoute = typeof stateStore['sys.active_route'] === 'string'
      ? stateStore['sys.active_route']
      : (currentSys && typeof currentSys.route === 'string' ? currentSys.route : undefined);
    if (nextRoute !== undefined && typeof resetSandboxLocationForRoute === 'function') {
      resetSandboxLocationForRoute(nextRoute);
    }
  }
  guestCtx.sys = currentSys;
  if (currentSys && currentSys.messages) {
    guestCtx._messages = currentSys.messages;
  }
  return guestCtx;
}

function cloneableResult(v) {
  try {
    return v === undefined ? undefined : JSON.parse(JSON.stringify(v));
  } catch (_) {
    return undefined;
  }
}

const routeHandlers = {};
const loadedRoutes = new Set();
let routeLoads = Promise.resolve();
let pendingRegistration = null;

function loadRouteScript(src) {
  pendingRegistration = null;
  return import(src).then(() => {
    const reg = pendingRegistration;
    pendingRegistration = null;
    if (!reg) throw new Error('Route script did not register: ' + src);
    Object.assign(routeHandlers, reg.handlers || {});
    return typeof reg.module === 'function' ? reg.module : null;
  });
}

// Draw functions a route registered as handlers, then (in the resolver)
// same-named helpers and globals. Per-canvas scratch lives for the frame.
const canvasScratch = new Map();
// The page's state as of IPC_CANVAS_STATE `version`; a tick names the
// version it was drawn against, and a mismatch asks the page to resend.
let canvasStateVersion = -1;
// A snapshot that arrives while a handler runs waits until it finishes, so
// it can neither wipe the handler's writes nor leak into its state delta.
const canvasStateGate = new CanvasStateGate<{
  state?: object;
  sysInfo?: object;
}>();
function applyHeldCanvasState() {
  const held = canvasStateGate.end();
  if (held) refreshContext(held.state || {}, held.sysInfo);
}

// Host state changes (IPC_STATE_SYNC) that arrive while a handler or route
// load runs, merged, for the same reason the canvas gate holds snapshots:
// applied mid-request they would mix into the request's state delta.
let requestsInFlight = 0;
let heldSync = null;

/** A handler or route load starts. */
function beginRequest() {
  canvasStateGate.begin();
  requestsInFlight++;
}

/** A handler or route load finished, its reply already sent. */
function endRequest() {
  applyHeldCanvasState();
  requestsInFlight = Math.max(0, requestsInFlight - 1);
  if (requestsInFlight === 0 && heldSync) {
    const held = heldSync;
    heldSync = null;
    applyStateSync(held.delta, held.sysInfo);
  }
}

/**
 * Merges the page's state changes into the store -- the raw store, so the
 * merge itself writes nothing back to the page -- and re-runs the route's
 * derived state. Derived writes go through `Aether.write` and reach the page
 * as STATE_MUTATE host RPCs. A key whose value is `undefined` was deleted.
 */
function applyStateSync(delta, sysInfo) {
  // No route script has run yet: nothing derives, and LOAD_ROUTE brings the
  // page's whole state with it.
  if (!guestCtx) return;
  refreshContext(undefined, sysInfo);
  for (const [k, v] of Object.entries(delta || {})) {
    if (k === '__proto__' || k === 'constructor' || k === 'prototype') continue;
    if (v === undefined) delete stateStore[k];
    else stateStore[k] = JSON.parse(JSON.stringify(v));
  }
  runGuestDerive();
}

/** Holds `delta` back while a request runs; applies it now otherwise. */
function offerStateSync(delta, sysInfo) {
  if (requestsInFlight === 0) {
    applyStateSync(delta, sysInfo);
    return;
  }
  heldSync = {
    delta: Object.assign(heldSync ? heldSync.delta : {}, delta || {}),
    sysInfo: sysInfo || (heldSync && heldSync.sysInfo),
  };
}

function canvasRegistry() {
  const m = new Map();
  for (const k of Object.keys(routeHandlers)) {
    if (typeof routeHandlers[k] === 'function') m.set(k, routeHandlers[k]);
  }
  return m;
}
let measureCtx;
function measureText(font, text) {
  if (measureCtx === undefined) {
    measureCtx = null;
    try {
      if (typeof OffscreenCanvas === 'function') {
        measureCtx = new OffscreenCanvas(1, 1).getContext('2d');
      }
    } catch (_) {}
  }
  if (!measureCtx) return estimateTextMetrics(font, text);
  measureCtx.font = font;
  const m = measureCtx.measureText(text);
  return {
    width: m.width,
    actualBoundingBoxAscent: m.actualBoundingBoxAscent || 0,
    actualBoundingBoxDescent: m.actualBoundingBoxDescent || 0,
  };
}

function reply(message, transfer?) {
  postToPage(message, transfer);
}

// One tick of every sandboxed canvas on the page (runCanvasTick in
// canvas2d_codec.ts, where the specs drive it): each draw function records
// into the same facade the page uses, and its frame goes back as an AE2W
// buffer, transferred rather than copied. Nothing here touches a real canvas.
// The same formatters the frame's handlers get (i18n_format.ts).
const canvasFormat = frameFormat({
  number: formatNumber,
  dateTime: formatDateTime,
  toFixed,
});
// The top-level keys the last IPC_CANVAS_STATE carried (null: all of them).
let canvasStateKeys = null;
const warnedCanvasMessages = new Set();
function warnCanvasOnce(message) {
  if (warnedCanvasMessages.has(message)) return;
  warnedCanvasMessages.add(message);
  console.warn('[Aether Canvas2D] ' + message);
}
function drawCanvasTick(data) {
  const actx = refreshContext(undefined, data.sysInfo);
  const registry = canvasRegistry();
  const {message, transfer} = runCanvasTick(data, {
    stateVersion: canvasStateVersion,
    resolve: (name) =>
      resolveCanvasDrawFn(name, registry, guestCtx && guestCtx.helpers, G),
    state: actx.state,
    scratch: canvasScratch,
    measure: measureText,
    now: () => performance.now(),
    format: canvasFormat,
    stateKeys: canvasStateKeys,
    warn: warnCanvasOnce,
  });
  reply(message, transfer);
}

/**
 * One message from the page. The transport (`startInFrame` / `startInWorker`)
 * has already checked that it came from the page.
 */
async function onPageMessage(data) {
  if (!data) return;
  if (data.type === AE.IPC_FETCH_RESPONSE) {
    const pending = pendingFetches.get(data.rpcId);
    if (pending) {
      pendingFetches.delete(data.rpcId);
      if (typeof pending.cleanup === 'function') pending.cleanup();
      if (data.error || !data.success) {
        const msg = String(data.error || 'Network error');
        const err = new Error(msg);
        if (msg.startsWith('SecurityError:')) err.name = 'SecurityError';
        else if (msg.startsWith('TimeoutError:')) err.name = 'TimeoutError';
        else if (msg.startsWith('AbortError:')) err.name = 'AbortError';
        pending.reject(err);
      } else {
        const bt = data.body || '';
        pending.resolve({
          ok: data.status >= 200 && data.status < 300,
          status: data.status,
          statusText: data.status === 200 ? 'OK' : String(data.status),
          headers: makeSandboxHeaders(data.headers),
          text: () => Promise.resolve(bt),
          json: () => Promise.resolve(JSON.parse(bt)),
        });
      }
    }
    return;
  }
  if (data.type === IPC_HOST_INVOKE_RESPONSE) {
    const rpcId = hostHasOwn.call(data, 'rpcId') ? data.rpcId : undefined;
    const pending =
      typeof rpcId === 'string' ? pendingHostCalls.get(rpcId) : undefined;
    if (pending) {
      pendingHostCalls.delete(rpcId);
      const errVal = hostHasOwn.call(data, 'error') ? data.error : undefined;
      const ok = hostHasOwn.call(data, 'success') ? data.success : false;
      if (errVal || !ok) {
        const msg = String(errVal || 'Host function failed');
        const err = new Error(msg);
        const errName = hostHasOwn.call(data, 'errorName')
          ? data.errorName
          : undefined;
        if (errName === 'SecurityError' || msg.startsWith('SecurityError:')) {
          err.name = 'SecurityError';
        }
        pending.reject(err);
      } else {
        const val = hostHasOwn.call(data, 'result') ? data.result : undefined;
        pending.resolve(val === null ? undefined : val);
      }
    }
    return;
  }
  if (data.type === AE.IPC_CANVAS_STATE) {
    canvasStateVersion = Number(data.version);
    canvasStateKeys = Array.isArray(data.keys) ? data.keys.map(String) : null;
    if (canvasStateGate.offer(data)) {
      refreshContext(data.state || {}, data.sysInfo);
    }
    return;
  }
  if (data.type === AE.IPC_CANVAS_TICK) {
    await routeLoads;
    drawCanvasTick(data);
    return;
  }
  if (data.type === AE.IPC_STATE_SYNC) {
    // A route load queued before this message has to finish first: its
    // module is what defines `__ae_derive`.
    await routeLoads;
    if (data.delta && typeof data.delta === 'object') {
      offerStateSync(data.delta, data.sysInfo);
    }
    return;
  }
  if (!data.reqId) return;
  const {reqId, type, state, sysInfo, guestEvent, props, flags, src, id} = data;
  // LOAD_ROUTE: whether `src` is the route the page shows (a reload after a
  // teardown registers the other routes without activating them).
  const activate = data.activate !== false;
  if (type === 'LOAD_ROUTE') {
    const job = routeLoads.then(async () => {
      if (loadedRoutes.has(src)) {
        // A revisit: the module already ran, so make its helpers and derive
        // function the active ones and bring its derived state up to the
        // page's current state instead of answering with nothing.
        refreshContext(state, sysInfo);
        if (activate) {
          activeRoute = src;
          activateGuestHelpers(src);
          runGuestDerive();
        }
        return;
      }
      const mod = await loadRouteScript(src);
      loadedRoutes.add(src);
      const actx = refreshContext(state, sysInfo);
      // Clear whatever helpers and derive function a previous route left.
      for (const k of Object.keys(actx.helpers)) delete actx.helpers[k];
      if (activate) activeRoute = src;
      try {
        if (mod) await mod.call(G, actx.state, actx.state, actx, undefined);
      } finally {
        routeDerives.set(src, actx.helpers.__ae_derive);
        delete actx.helpers.__ae_derive;
        routeHelpers.set(src, Object.assign({}, actx.helpers));
        if (!activate) activateGuestHelpers(activeRoute);
      }
    });
    beginRequest();
    routeLoads = job.then(
      () => {},
      () => {},
    );
    try {
      await job;
      reply({
        reqId,
        success: true,
        stateDelta: computeStateDelta(state, stateStore),
        // Whether the page should forward its state changes (IPC_STATE_SYNC).
        hasDerive: typeof routeDerives.get(src) === 'function',
      });
    } catch (err) {
      reply({reqId, error: String((err && err.stack) || err)});
    } finally {
      endRequest();
    }
    return;
  }
  if (type === 'CALL_HANDLER') {
    await routeLoads;
    const fn = routeHandlers[id];
    if (typeof fn !== 'function') {
      reply({
        reqId,
        error: 'Handler ' + id + ' is not loaded in the sandbox',
      });
      return;
    }
    beginRequest();
    const actx = refreshContext(state, sysInfo);
    const p = props
      ? Object.assign(Object.create(actx.state), props)
      : actx.state;
    try {
      const res = await fn.call(
        G,
        actx.state,
        p,
        actx,
        makeGuestEvent(guestEvent, flags),
      );
      runGuestDerive();
      const delta = computeStateDelta(state, stateStore);
      reply({
        reqId,
        result: cloneableResult(res),
        stateDelta: delta,
      });
    } catch (err) {
      reply({reqId, error: String((err && err.stack) || err)});
    } finally {
      endRequest();
    }
  }
}

// ── Start-up ───────────────────────────────────────────────────────────────

/**
 * Starts the runner role: `post` sends to the page, `listen` delivers the
 * page's messages. Runs before any guest code.
 */
function startRunner(post, listen, inWorker) {
  postToPage = post;
  installTimerClamp();
  removeGuestEgress();
  G[AE.SANDBOX_REGISTER_GLOBAL] = (reg) => {
    pendingRegistration = reg || {};
  };
  listen((data) => {
    void onPageMessage(data);
  });
  post({type: AE.IPC_SANDBOX_READY, worker: inWorker});
}

/**
 * The worker's runner. Its only peer is the relay that created it; a
 * synthetic event a guest dispatches on the worker scope is not trusted and
 * is dropped (so a guest cannot forge, e.g., a FETCH_RESPONSE).
 */
function startInWorker() {
  const workerPost = G.postMessage.bind(G);
  startRunner(
    (message, transfer) => workerPost(message, transfer || []),
    (on) =>
      G.addEventListener('message', (event) => {
        if (event.isTrusted) on(event.data);
      }),
    true,
  );
}

/**
 * The buffers to transfer (not copy) along with a relayed message: the AE2W
 * frames of an IPC_CANVAS_FRAME reply. Nothing else the page and runner
 * exchange carries a buffer.
 */
function transferablesOf(data) {
  const frames = data && typeof data === 'object' ? data.frames : undefined;
  if (!Array.isArray(frames)) return undefined;
  const out = [];
  for (const f of frames) {
    const buf = f && typeof f === 'object' ? f.buf : undefined;
    if (buf instanceof ArrayBuffer && !out.includes(buf)) out.push(buf);
  }
  return out.length ? out : undefined;
}

/**
 * The worker's bootstrap: load this runner, and nothing else. The worker
 * inherits the frame's CSP, so under `require-trusted-types-for 'script'` the
 * `importScripts` URL must be a TrustedScriptURL; the policy created here is
 * the worker realm's only `aether` policy and accepts exactly this URL.
 */
function workerBootstrap(runnerUrl) {
  return (
    '(function(){"use strict";var u=' +
    JSON.stringify(runnerUrl) +
    ';var s=u,tt=self.trustedTypes;' +
    'if(tt&&typeof tt.createPolicy==="function"){try{s=tt.createPolicy("' +
    TT_POLICY_NAME +
    '",{createScriptURL:function(x){if(x!==u)throw new TypeError(' +
    '"[Aether] the sandbox worker loads only its runner");return x;}})' +
    '.createScriptURL(u);}catch(e){}}importScripts(s);})();'
  );
}

/**
 * `blobUrl` as the frame realm's TrustedScriptURL (or itself without Trusted
 * Types). The frame never otherwise needs a policy: no guest code runs in
 * it, and `import()` is not a sink. The policy accepts exactly `blobUrl`.
 */
function workerScriptURL(blobUrl) {
  const tt = G.trustedTypes;
  if (!tt || typeof tt.createPolicy !== 'function') return blobUrl;
  try {
    return tt
      .createPolicy(TT_POLICY_NAME, {
        createScriptURL: (x) => {
          if (x !== blobUrl) {
            throw new TypeError(
              '[Aether] the sandbox frame starts only its worker',
            );
          }
          return x;
        },
      })
      .createScriptURL(blobUrl);
  } catch (_) {
    return blobUrl;
  }
}

/**
 * Starts the worker, or returns null when this browser or page cannot. A
 * browser that reads `type` from the options knows module workers, and so
 * `import()` in workers, which route scripts are loaded with; one that does
 * not is treated as unable. The worker itself is a classic one (its runner
 * is an IIFE served without CORS headers).
 */
function spawnWorker(runnerUrl) {
  if (
    typeof Worker !== 'function' ||
    typeof Blob !== 'function' ||
    typeof URL === 'undefined' ||
    typeof URL.createObjectURL !== 'function'
  ) {
    return null;
  }
  let blobUrl = '';
  try {
    blobUrl = URL.createObjectURL(
      new Blob([workerBootstrap(runnerUrl)], {type: 'text/javascript'}),
    );
    let knowsModuleWorkers = false;
    const options = {
      name: 'aether-sandbox',
      get type() {
        knowsModuleWorkers = true;
        return 'classic';
      },
    };
    const worker = new Worker(workerScriptURL(blobUrl), options);
    if (!knowsModuleWorkers) {
      worker.terminate();
      URL.revokeObjectURL(blobUrl);
      return null;
    }
    return {worker, blobUrl};
  } catch (_) {
    if (blobUrl) URL.revokeObjectURL(blobUrl);
    return null;
  }
}

/** This script's own URL, read while it is first evaluated. */
function ownScriptUrl() {
  const s = typeof document !== 'undefined' ? document.currentScript : null;
  return s && typeof s.src === 'string' ? s.src : '';
}

/**
 * The frame's window: relay to a worker, or run here if none starts. Only
 * the page that created this frame may drive it. In the fallback, guest code
 * runs in this window too, so it could post to itself; it gets nothing it
 * could not already do, but forged replies (e.g. a fake FETCH_RESPONSE) are
 * dropped by the source check.
 */
function startInFrame() {
  const parent = window.parent;
  const toPage = (message, transfer?) =>
    parent.postMessage(message, '*', transfer);
  const runHere = () =>
    startRunner(
      toPage,
      (on) =>
        window.addEventListener('message', (event) => {
          if (event.source === parent) on(event.data);
        }),
      false,
    );

  const runnerUrl = ownScriptUrl();
  const spawned = runnerUrl ? spawnWorker(runnerUrl) : null;
  if (!spawned) {
    runHere();
    return;
  }
  const {worker, blobUrl} = spawned;
  // starting -> relaying (the worker said ready) | fallen back (it did not).
  let phase = 'starting';
  const fromPage = (event) => {
    if (event.source !== parent || phase === 'fallen back') return;
    worker.postMessage(event.data, transferablesOf(event.data) || []);
  };
  const fallBack = () => {
    if (phase !== 'starting') return;
    phase = 'fallen back';
    clearTimeout(timer);
    window.removeEventListener('message', fromPage);
    try {
      worker.terminate();
    } catch (_) {}
    URL.revokeObjectURL(blobUrl);
    runHere();
  };
  const timer = setTimeout(fallBack, AE.SANDBOX_WORKER_START_MS);
  worker.addEventListener('error', (event) => {
    // Before ready: the blob was refused (CSP), or the runner failed to
    // load. After ready, an uncaught guest error is only reported.
    if (phase === 'starting') {
      event.preventDefault();
      fallBack();
    }
  });
  worker.addEventListener('message', (event) => {
    if (phase === 'fallen back') return;
    const data = event.data;
    if (phase === 'starting') {
      if (!data || data.type !== AE.IPC_SANDBOX_READY) return;
      phase = 'relaying';
      clearTimeout(timer);
      URL.revokeObjectURL(blobUrl);
    }
    toPage(data, transferablesOf(data));
  });
  window.addEventListener('message', fromPage);
}

if (IN_WORKER) {
  startInWorker();
} else {
  startInFrame();
}
