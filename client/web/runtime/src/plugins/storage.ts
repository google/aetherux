import {isForbiddenStateKey} from '../constants';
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

export function createStorageProxy(
  backend: Storage | null,
  prefix: string,
): Record<string, any> {
  const memoryFallback = new Map<string, any>();
  const toCanonicalKey = (prop: string): string =>
    prop.startsWith(prefix) ? prop : `${prefix}${prop}`;

  return new Proxy(
    {},
    {
      get(_, prop: string | symbol) {
        if (typeof prop === 'symbol') return undefined;
        const canonicalKey = toCanonicalKey(String(prop));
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
        const canonicalKey = toCanonicalKey(String(prop));
        if (val === undefined || val === null) {
          if (backend) {
            try {
              backend.removeItem(canonicalKey);
            } catch {}
          } else {
            memoryFallback.delete(canonicalKey);
          }
        } else if (backend) {
          try {
            backend.setItem(canonicalKey, JSON.stringify(val));
          } catch {}
        } else {
          memoryFallback.set(canonicalKey, val);
        }
        const win = typeof window !== 'undefined' ? (window as any) : null;
        if (win?.Aether?.state) {
          win.Aether.state[canonicalKey] = val;
        }
        return true;
      },
      deleteProperty(_, prop: string | symbol) {
        if (typeof prop === 'symbol') return false;
        const canonicalKey = toCanonicalKey(String(prop));
        if (backend) {
          try {
            backend.removeItem(canonicalKey);
          } catch {}
        } else {
          memoryFallback.delete(canonicalKey);
        }
        const win = typeof window !== 'undefined' ? (window as any) : null;
        if (win?.Aether?.state) {
          delete win.Aether.state[canonicalKey];
        }
        return true;
      },
      has(_, prop: string | symbol) {
        if (typeof prop === 'symbol') return false;
        const canonicalKey = toCanonicalKey(String(prop));
        if (backend) {
          return backend.getItem(canonicalKey) !== null;
        }
        return memoryFallback.has(canonicalKey);
      },
      ownKeys() {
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
  return extractStorageDeltas(
    typeof sessionStorage !== 'undefined' ? sessionStorage : undefined,
    'session.',
  );
}

export function getStorageDelta(
  root: Element | Document = document,
): Record<string, any> {
  const sessionDeltas = applySessionState(root);
  const storageDeltas = extractStorageDeltas(
    typeof localStorage !== 'undefined' ? localStorage : undefined,
    'storage.',
  );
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

export function clearStorage(): void {
  const clear = (st: Storage | undefined) => {
    if (!st) return;
    try {
      Object.keys(st)
        .filter((k) => k.startsWith('storage.'))
        .forEach((k) => st.removeItem(k));
    } catch (_) {}
  };
  clear(typeof localStorage !== 'undefined' ? localStorage : undefined);
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (win?.Aether?.state) {
    for (const k of Object.keys(win.Aether.state)) {
      if (k.startsWith('storage.')) {
        delete win.Aether.state[k];
      }
    }
  }
}

export function clearSession(): void {
  const clear = (st: Storage | undefined) => {
    if (!st) return;
    try {
      Object.keys(st)
        .filter((k) => k.startsWith('session.'))
        .forEach((k) => st.removeItem(k));
    } catch (_) {}
  };
  clear(typeof sessionStorage !== 'undefined' ? sessionStorage : undefined);
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (win?.Aether?.state) {
    for (const k of Object.keys(win.Aether.state)) {
      if (k.startsWith('session.')) {
        delete win.Aether.state[k];
      }
    }
  }
}

export function initStorage(): void {
  if (typeof window !== 'undefined') {
    const win = window as any;
    win.Aether = win.Aether ?? {};
    win.Aether.storage = createStorageProxy(
      typeof localStorage !== 'undefined' ? localStorage : null,
      'storage.',
    );
    win.Aether.session = createStorageProxy(
      typeof sessionStorage !== 'undefined' ? sessionStorage : null,
      'session.',
    );
    // `storage.*` / `session.*` keys read and write these stores first.
    const storeFor = (key: string): Record<string, any> | undefined =>
      key.startsWith('session.')
        ? win.Aether.session
        : key.startsWith('storage.')
          ? win.Aether.storage
          : undefined;
    const PREFIX_LEN = 'storage.'.length; // = 'session.'.length
    const read = win.Aether.read;
    const write = win.Aether.write;
    if (read && !read.__aeStorage) {
      win.Aether.read = Object.assign(
        (rawKey: string): any => {
          const key = String(rawKey);
          const stored = storeFor(key)?.[key.slice(PREFIX_LEN)];
          return stored !== undefined ? stored : read(key);
        },
        {__aeStorage: true},
      );
    }
    if (write && !write.__aeStorage) {
      win.Aether.write = Object.assign(
        (rawKey: string, value: any): any => {
          const key = String(rawKey);
          const store = storeFor(key);
          if (!store || isForbiddenStateKey(key)) return write(key, value);
          const next =
            typeof value === 'function' ? value(win.Aether.read(key)) : value;
          store[key.slice(PREFIX_LEN)] = next;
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
      if (typeof localStorage === 'undefined') return undefined;
      try {
        const raw = localStorage.getItem(`${RES_STORAGE_PREFIX}${key}`);
        if (raw === null || raw === undefined) return undefined;
        return JSON.parse(raw);
      } catch {
        return undefined;
      }
    },
    async setItem(key: string, val: any): Promise<void> {
      if (typeof localStorage === 'undefined') return;
      try {
        localStorage.setItem(
          `${RES_STORAGE_PREFIX}${key}`,
          JSON.stringify(val),
        );
      } catch {}
    },
    async removeItem(key: string): Promise<void> {
      if (typeof localStorage === 'undefined') return;
      try {
        localStorage.removeItem(`${RES_STORAGE_PREFIX}${key}`);
      } catch {}
    },
  };
}

function createIndexedDbAdapter(): ResourceStorageAdapter {
  const fallback = createLocalStorageAdapter();
  const dbName = 'aether_ux';
  const storeName = 'resources';
  const openDb = (): Promise<IDBDatabase | null> => {
    if (typeof indexedDB === 'undefined') return Promise.resolve(null);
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
