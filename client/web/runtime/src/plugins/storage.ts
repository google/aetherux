import {isForbiddenStateKey, stripStatePrefix} from '../constants';
import {isRuntimeRouteTrusted} from './common';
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

// client/web/runtime/src/plugins/storage.ts
// Platform-agnostic storage adapter for Aether resources & state via Reactive Proxies

function isOpaqueOrigin(): boolean {
  if (typeof window === 'undefined') return false;
  try {
    return (
      window.origin === 'null' ||
      Boolean(window.location && window.location.origin === 'null')
    );
  } catch {
    return true;
  }
}

const WINDOW_NAME_PREFIX = '__ae_storage__:';
let fallbackLocalStore: Storage | undefined;
let fallbackSessionStore: Storage | undefined;

function createWindowNameStorage(bucket: 'local' | 'session'): Storage {
  const mem = new Map<string, string>();
  const loadFromWindowName = () => {
    if (typeof window === 'undefined') return;
    try {
      const raw = window.name || '';
      if (!raw.startsWith(WINDOW_NAME_PREFIX)) return;
      const parsed = JSON.parse(raw.slice(WINDOW_NAME_PREFIX.length));
      const obj = parsed?.[bucket];
      if (obj && typeof obj === 'object') {
        for (const [k, v] of Object.entries(obj)) {
          if (typeof v === 'string') mem.set(k, v);
        }
      }
    } catch {}
  };
  const flushToWindowName = () => {
    if (typeof window === 'undefined') return;
    try {
      let root: Record<string, Record<string, string>> = {
        local: {},
        session: {},
      };
      const raw = window.name || '';
      if (raw.startsWith(WINDOW_NAME_PREFIX)) {
        try {
          const parsed = JSON.parse(raw.slice(WINDOW_NAME_PREFIX.length));
          if (parsed && typeof parsed === 'object') root = parsed;
        } catch {}
      }
      const nextBucket: Record<string, string> = {};
      mem.forEach((v, k) => {
        nextBucket[k] = v;
      });
      root[bucket] = nextBucket;
      window.name = WINDOW_NAME_PREFIX + JSON.stringify(root);
    } catch {}
  };
  loadFromWindowName();

  const target: Storage = {
    get length(): number {
      return mem.size;
    },
    clear(): void {
      mem.clear();
      flushToWindowName();
    },
    getItem(key: string): string | null {
      const k = String(key);
      return mem.has(k) ? (mem.get(k) ?? null) : null;
    },
    key(index: number): string | null {
      return Array.from(mem.keys())[index] ?? null;
    },
    removeItem(key: string): void {
      mem.delete(String(key));
      flushToWindowName();
    },
    setItem(key: string, value: string): void {
      mem.set(String(key), String(value));
      flushToWindowName();
    },
  };

  return new Proxy(target, {
    get(t, prop: string | symbol) {
      const rec = t as unknown as Record<PropertyKey, unknown>;
      if (typeof prop === 'symbol') return rec[prop];
      if (prop in t) {
        const val = rec[prop];
        return typeof val === 'function'
          ? (val as (...args: unknown[]) => unknown).bind(t)
          : val;
      }
      return mem.get(String(prop));
    },
    ownKeys() {
      return Array.from(mem.keys());
    },
    getOwnPropertyDescriptor(_, prop) {
      if (typeof prop === 'string' && mem.has(prop)) {
        return {
          enumerable: true,
          configurable: true,
          value: mem.get(prop),
        };
      }
      return undefined;
    },
  });
}

function getFallbackStorage(bucket: 'local' | 'session'): Storage {
  if (bucket === 'local') {
    if (!fallbackLocalStore) {
      fallbackLocalStore = createWindowNameStorage('local');
    }
    return fallbackLocalStore;
  }
  if (!fallbackSessionStore) {
    fallbackSessionStore = createWindowNameStorage('session');
  }
  return fallbackSessionStore;
}

/**
 * Returns `window.localStorage` when accessible, or a `window.name`-backed
 * fallback storage adapter on opaque origins or when storage access throws.
 */
export function safeLocalStorage(): Storage | undefined {
  if (typeof window === 'undefined') return undefined;
  if (isOpaqueOrigin()) return getFallbackStorage('local');
  try {
    if (typeof localStorage !== 'undefined' && localStorage) {
      return localStorage;
    }
  } catch {
    return getFallbackStorage('local');
  }
  return undefined;
}

/**
 * Returns `window.sessionStorage` when accessible, or a `window.name`-backed
 * fallback storage adapter on opaque origins or when storage access throws.
 */
export function safeSessionStorage(): Storage | undefined {
  if (typeof window === 'undefined') return undefined;
  if (isOpaqueOrigin()) return getFallbackStorage('session');
  try {
    if (typeof sessionStorage !== 'undefined' && sessionStorage) {
      return sessionStorage;
    }
  } catch {
    return getFallbackStorage('session');
  }
  return undefined;
}

export function createStorageProxy(
  backend: Storage | null,
  prefix: string,
): Record<string, any> {
  const memoryFallback = new Map<string, any>();
  const toCanonicalKey = (prop: string): string =>
    prop.startsWith(prefix) ? prop : `${prefix}${prop}`;

  const isTrusted = (): boolean => isRuntimeRouteTrusted();
  const winRef = (): any =>
    typeof window !== 'undefined' ? (window as any) : null;
  const untrustedLive = () => winRef()?.Aether?._liveState;

  return new Proxy(
    {},
    {
      get(_, prop: string | symbol) {
        if (typeof prop === 'symbol') return undefined;
        const canonicalKey = toCanonicalKey(String(prop));
        if (!isTrusted()) {
          const sk = `sandbox.${canonicalKey}`;
          const live = untrustedLive();
          return live ? live[sk] : memoryFallback.get(sk);
        }
        if (backend) {
          try {
            const raw = backend.getItem(canonicalKey);
            if (raw === null || raw === undefined || raw === 'undefined') {
              if (raw === 'undefined') {
                backend.removeItem(canonicalKey);
              }
              return undefined;
            }
            return JSON.parse(raw);
          } catch {
            try {
              backend.removeItem(canonicalKey);
            } catch {}
            return undefined;
          }
        }
        return memoryFallback.get(canonicalKey);
      },
      set(_, prop: string | symbol, val: any) {
        if (typeof prop === 'symbol') return false;
        const propStr = String(prop);
        const canonicalKey = toCanonicalKey(propStr);
        if (
          isForbiddenStateKey(propStr) ||
          isForbiddenStateKey(canonicalKey)
        ) {
          return false;
        }
        const trusted = isTrusted();
        const del = val === undefined || val === null;
        const stateKey = trusted ? canonicalKey : `sandbox.${canonicalKey}`;
        const st = trusted ? backend : null;
        if (st) {
          try {
            if (del) st.removeItem(canonicalKey);
            else st.setItem(canonicalKey, JSON.stringify(val));
          } catch {}
        } else {
          if (del) memoryFallback.delete(stateKey);
          else memoryFallback.set(stateKey, val);
        }
        const state = winRef()?.Aether?.state;
        if (state) {
          if (del && !trusted) delete state[stateKey];
          else state[stateKey] = val;
        }
        return true;
      },
      deleteProperty(_, prop: string | symbol) {
        if (typeof prop === 'symbol') return false;
        const canonicalKey = toCanonicalKey(String(prop));
        const trusted = isTrusted();
        const stateKey = trusted ? canonicalKey : `sandbox.${canonicalKey}`;
        if (trusted && backend) {
          try {
            backend.removeItem(canonicalKey);
          } catch {}
        } else {
          memoryFallback.delete(stateKey);
        }
        const state = winRef()?.Aether?.state;
        if (state) {
          delete state[stateKey];
        }
        return true;
      },
      has(_, prop: string | symbol) {
        if (typeof prop === 'symbol') return false;
        const canonicalKey = toCanonicalKey(String(prop));
        if (!isTrusted()) {
          const sk = `sandbox.${canonicalKey}`;
          const live = untrustedLive();
          return live
            ? sk in live && live[sk] !== undefined
            : memoryFallback.has(sk);
        }
        if (backend) {
          return backend.getItem(canonicalKey) !== null;
        }
        return memoryFallback.has(canonicalKey);
      },
      ownKeys() {
        if (!isTrusted()) {
          const sandboxPrefix = `sandbox.${prefix}`;
          const live = untrustedLive();
          if (live) {
            return Object.keys(live)
              .filter(
                (k) => k.startsWith(sandboxPrefix) && live[k] !== undefined,
              )
              .map((k) => k.slice('sandbox.'.length));
          }
          return Array.from(memoryFallback.keys())
            .filter((k) => k.startsWith(sandboxPrefix))
            .map((k) => k.slice('sandbox.'.length));
        }
        if (backend) {
          const keys: string[] = [];
          for (let i = 0; i < backend.length; i++) {
            const k = backend.key(i);
            if (k?.startsWith(prefix)) {
              keys.push(k);
            }
          }
          return keys;
        }
        return Array.from(memoryFallback.keys());
      },
      getOwnPropertyDescriptor(_, prop) {
        return {
          enumerable: true,
          configurable: true,
        };
      },
    },
  );
}

function extractStorageDeltas(
  storage: Storage | undefined,
  prefix: string,
): Record<string, any> {
  const deltas: Record<string, any> = {};
  if (!storage) return deltas;
  try {
    const keys: string[] = [];
    for (let i = 0; i < storage.length; i++) {
      const rawKey = storage.key(i);
      if (rawKey?.startsWith(prefix)) {
        keys.push(rawKey);
      }
    }
    for (const rawKey of keys) {
      const raw = storage.getItem(rawKey);
      if (raw === 'undefined') {
        storage.removeItem(rawKey);
        continue;
      }
      if (raw !== null && raw !== undefined) {
        try {
          deltas[rawKey] = JSON.parse(raw);
        } catch {
          storage.removeItem(rawKey);
        }
      }
    }
  } catch (_) {}
  return deltas;
}

export function applySessionState(
  root: Element | Document = document,
): Record<string, any> {
  if (!isRuntimeRouteTrusted()) return {};
  return extractStorageDeltas(safeSessionStorage(), 'session.');
}

export function getStorageDelta(
  root: Element | Document = document,
): Record<string, any> {
  if (!isRuntimeRouteTrusted()) return {};
  const sessionDeltas = applySessionState(root);
  const storageDeltas = extractStorageDeltas(safeLocalStorage(), 'storage.');
  return {...storageDeltas, ...sessionDeltas};
}

export function applyStorageState(
  root: Element | Document = document,
): Record<string, any> {
  if (typeof window === 'undefined') return {};
  const win = window as any;
  const allDeltas = getStorageDelta(root);

  if (Object.keys(allDeltas).length > 0) {
    if (win.Aether?.state) {
      Object.assign(win.Aether.state, allDeltas);
    }
  }
  return allDeltas;
}

function clearPrefixBucket(
  prefix: string,
  st: Storage | undefined,
  force = false,
): void {
  const trusted = force || isRuntimeRouteTrusted();
  if (trusted && st) {
    try {
      Object.keys(st)
        .filter((k) => k.startsWith(prefix))
        .forEach((k) => st.removeItem(k));
    } catch (_) {}
  }
  const statePrefix = trusted ? prefix : `sandbox.${prefix}`;
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (win?.Aether?.state) {
    for (const k of Object.keys(win.Aether.state)) {
      if (k.startsWith(statePrefix)) {
        delete win.Aether.state[k];
      }
    }
  }
}

export function clearStorage(): void {
  clearPrefixBucket('storage.', safeLocalStorage());
}

export function clearSession(): void {
  clearPrefixBucket('session.', safeSessionStorage());
}

export function initStorage(): void {
  if (typeof window !== 'undefined') {
    const win = window as any;
    win.Aether = win.Aether ?? {};
    const localBackend = safeLocalStorage() ?? null;
    const sessionBackend = safeSessionStorage() ?? null;
    win.Aether._localStorage = localBackend;
    win.Aether._sessionStorage = sessionBackend;
    win.Aether.storage = createStorageProxy(localBackend, 'storage.');
    win.Aether.session = createStorageProxy(sessionBackend, 'session.');
    // `storage.*` / `session.*` keys read and write these stores first.
    const storeFor = (key: string): Record<string, any> | undefined => {
      const k = stripStatePrefix(key);
      return k.startsWith('session.')
        ? win.Aether.session
        : k.startsWith('storage.')
          ? win.Aether.storage
          : undefined;
    };
    const PREFIX_LEN = 'storage.'.length; // = 'session.'.length
    const read = win.Aether.read;
    const write = win.Aether.write;
    if (read && !read.__aeStorage) {
      win.Aether.read = Object.assign(
        (rawKey: string): any => {
          const key = String(rawKey);
          const clean = stripStatePrefix(key);
          const store = storeFor(clean);
          if (!isRuntimeRouteTrusted() && store) {
            return store[clean.slice(PREFIX_LEN)];
          }
          const stored = store?.[clean.slice(PREFIX_LEN)];
          return stored !== undefined ? stored : read(key);
        },
        {__aeStorage: true},
      );
    }
    if (write && !write.__aeStorage) {
      win.Aether.write = Object.assign(
        (rawKey: string, value: any): any => {
          const key = String(rawKey);
          const clean = stripStatePrefix(key);
          const store = storeFor(clean);
          if (!store || isForbiddenStateKey(key)) return write(key, value);
          const next =
            typeof value === 'function' ? value(win.Aether.read(key)) : value;
          store[clean.slice(PREFIX_LEN)] = next;
          return next;
        },
        {__aeStorage: true},
      );
    }
    win.Aether.clearStorage = clearStorage;
    win.Aether.clearSession = clearSession;
    win.Aether.getStorageDelta = getStorageDelta;
    win.Aether.applyStorageState = applyStorageState;
    win.Aether.applySessionState = applySessionState;
    if (typeof document !== 'undefined' && document.body) {
      applyStorageState(document);
    }
    // On opaque origins (`window.origin === "null"`), `window.name` storage is
    // isolated per browsing context, so a static Studio parent frame cannot
    // clear this iframe's persisted keys directly. Accept an explicit
    // `storageResetEpoch` increment strictly from `window.parent` when opaque.
    if (
      isOpaqueOrigin() &&
      win.parent &&
      win.parent !== win &&
      !win.__aeOpaqueResetBound &&
      typeof win.addEventListener === 'function'
    ) {
      win.__aeOpaqueResetBound = true;
      let lastResetEpoch: number | null = null;
      win.addEventListener('message', (event: MessageEvent) => {
        if (!isOpaqueOrigin() || win.__AE_HOST_BRIDGE_ACTIVE__) return;
        if (!win.parent || win.parent === win || event.source !== win.parent) {
          return;
        }
        const data = event.data as
          | {type?: unknown; params?: Record<string, unknown>}
          | null
          | undefined;
        if (
          !data ||
          typeof data !== 'object' ||
          data.type !== 'aether:params' ||
          !data.params ||
          typeof data.params !== 'object'
        ) {
          return;
        }
        const rawEpoch = data.params['storageResetEpoch'];
        if (typeof rawEpoch !== 'number' || !Number.isFinite(rawEpoch)) return;
        if (lastResetEpoch === null) {
          lastResetEpoch = rawEpoch;
          return;
        }
        if (rawEpoch > lastResetEpoch) {
          lastResetEpoch = rawEpoch;
          clearPrefixBucket('storage.', safeLocalStorage(), true);
          clearPrefixBucket('session.', safeSessionStorage(), true);
          try {
            win.location?.reload?.();
          } catch (_) {}
        }
      });
    }
  }
}

export interface ResourceStorageAdapter {
  getItem(key: string): Promise<any>;
  setItem(key: string, val: any): Promise<void>;
  removeItem(key: string): Promise<void>;
}

const RES_STORAGE_PREFIX = 'aether_res:';

function createLocalStorageAdapter(): ResourceStorageAdapter {
  return {
    async getItem(key: string): Promise<any> {
      const st = safeLocalStorage();
      if (!st) return undefined;
      try {
        const raw = st.getItem(`${RES_STORAGE_PREFIX}${key}`);
        if (raw === null || raw === undefined) return undefined;
        return JSON.parse(raw);
      } catch {
        return undefined;
      }
    },
    async setItem(key: string, val: any): Promise<void> {
      const st = safeLocalStorage();
      if (!st) return;
      try {
        st.setItem(`${RES_STORAGE_PREFIX}${key}`, JSON.stringify(val));
      } catch {}
    },
    async removeItem(key: string): Promise<void> {
      const st = safeLocalStorage();
      if (!st) return;
      try {
        st.removeItem(`${RES_STORAGE_PREFIX}${key}`);
      } catch {}
    },
  };
}

function createIndexedDbAdapter(): ResourceStorageAdapter {
  const fallback = createLocalStorageAdapter();
  const dbName = 'aether_ux';
  const storeName = 'resources';
  const openDb = (): Promise<IDBDatabase | null> => {
    try {
      if (typeof indexedDB === 'undefined' || !indexedDB) {
        return Promise.resolve(null);
      }
    } catch {
      return Promise.resolve(null);
    }
    return new Promise((resolve) => {
      try {
        const req = indexedDB.open(dbName, 1);
        req.onupgradeneeded = () => {
          const db = req.result;
          if (!db.objectStoreNames.contains(storeName)) {
            db.createObjectStore(storeName);
          }
        };
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => resolve(null);
      } catch {
        resolve(null);
      }
    });
  };

  return {
    async getItem(key: string): Promise<any> {
      const db = await openDb();
      if (!db) return fallback.getItem(key);
      return new Promise((resolve) => {
        try {
          const tx = db.transaction(storeName, 'readonly');
          const req = tx.objectStore(storeName).get(key);
          req.onsuccess = () => resolve(req.result);
          req.onerror = () => resolve(undefined);
        } catch {
          resolve(fallback.getItem(key));
        }
      });
    },
    async setItem(key: string, val: any): Promise<void> {
      const db = await openDb();
      if (!db) return fallback.setItem(key, val);
      return new Promise((resolve) => {
        try {
          const tx = db.transaction(storeName, 'readwrite');
          tx.objectStore(storeName).put(val, key);
          tx.oncomplete = () => resolve();
          tx.onerror = () => resolve();
        } catch {
          fallback.setItem(key, val).then(() => resolve());
        }
      });
    },
    async removeItem(key: string): Promise<void> {
      const db = await openDb();
      if (!db) return fallback.removeItem(key);
      return new Promise((resolve) => {
        try {
          const tx = db.transaction(storeName, 'readwrite');
          tx.objectStore(storeName).delete(key);
          tx.oncomplete = () => resolve();
          tx.onerror = () => resolve();
        } catch {
          fallback.removeItem(key).then(() => resolve());
        }
      });
    },
  };
}

/**
 * The storage a resource's body persists to, by its `persistMode`: the
 * `PersistStorageMode` number the SSR emits (layout.proto: 0 none, 1 memory,
 * 2 key-value, 3 database) or the JSX spelling (`"localStorage"`,
 * `"indexedDB"`, ...). None and memory persist nothing across reloads.
 */
export function getStorageAdapter(
  persistMode: number | string | null | undefined,
): ResourceStorageAdapter | null {
  switch (persistMode) {
    case 2:
    case 'local':
    case 'localStorage':
    case 'keyValue':
    case 'kv':
    case 'storage':
      return createLocalStorageAdapter();
    case 3:
    case 'database':
    case 'db':
    case 'indexedDB':
    case 'idb':
      return createIndexedDbAdapter();
    default:
      return null;
  }
}

const storagePlugin = {
  name: 'storage',
  init: initStorage,
  // Hydration hook: the persisted `storage.*` / `session.*` values, merged
  // into the page's state before any plugin initialises.
  seedState: getStorageDelta,
  createStorageProxy,
  clearStorage,
  clearSession,
  getStorageDelta,
  applyStorageState,
  applySessionState,
  getStorageAdapter,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.storage = storagePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('storage', storagePlugin);
  }
  initStorage();
}
