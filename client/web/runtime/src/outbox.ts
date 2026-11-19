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
 * The web offline action queue's storage (STATE_SEMANTICS.md §6a).
 *
 * A server action whose path the app lists in `offline.queue`
 * (`__AE_OFFLINE_CONFIG__`) is kept here, as the exact request it would have
 * sent, when the device is offline; plugins/rpc.ts sends the queue in order
 * when the connection returns. This module only owns the list: which actions
 * qualify, and reading and writing it durably (the storage plugin's IndexedDB
 * adapter, which falls back to localStorage) under a lock shared by the tabs
 * of the app (Web Locks), so concurrent tabs never lose an entry.
 */

import {AE} from './constants';

/** Storage key of the queue (one JSON list). */
export const OUTBOX_STORAGE_KEY = '__aether_offline_actions__';
/** Where earlier runtimes queued every failed action, without the request's trust. */
const LEGACY_QUEUE_KEY = 'ae_pending_actions';
/** Most queued actions; one more is refused (the action fails as offline). */
export const MAX_OUTBOX_ENTRIES = 200;

/** A pending optimistic entity edit (`NormalizedEntityStore.pendingEdit`). */
export interface OutboxEntityEdit {
  entities?: Record<string, unknown>;
  sets?: Record<string, unknown>;
}

/** One queued server action: the request exactly as it would have been sent. */
export interface OutboxEntry {
  /** Unique; sent as `Idempotency-Key` on every attempt. */
  id: string;
  url: string;
  method: string;
  headers: Record<string, string>;
  body?: string;
  /** `ServerActionParams.auth`. */
  endpointAuth: number;
  /** Whether the route that dispatched it was trusted: replays keep its credentials rule. */
  trusted: boolean;
  /** The route's path, to apply the reply's state only on that route. */
  route: string;
  /** The rollback frame of its optimistic entity edit, unique to this entry. */
  rollbackId?: string;
  /** That edit, re-applied after a reload. */
  edit?: OutboxEntityEdit | null;
  invalidateTags?: string[];
  createdAt: number;
  /** Replies that asked to retry (5xx, 408, 425, 429, 401). */
  attempts: number;
}

interface StorageAdapterLike {
  getItem(key: string): Promise<unknown>;
  setItem(key: string, value: unknown): Promise<void>;
  removeItem(key: string): Promise<void>;
}

interface OutboxWindow {
  AetherPlugins?: {
    storage?: {
      getStorageAdapter?: (mode: number) => StorageAdapterLike | null;
    };
  };
}

let cachedPatterns: string[] | null = null;

/** The `offline.queue` path patterns of the page's app (`__AE_OFFLINE_CONFIG__`). */
export function offlineQueuePatterns(): string[] {
  if (cachedPatterns) return cachedPatterns;
  let patterns: string[] = [];
  try {
    const text =
      typeof document !== 'undefined'
        ? document.getElementById(AE.ID_OFFLINE_CONFIG)?.textContent
        : null;
    const cfg = text ? JSON.parse(text) : null;
    if (cfg && Array.isArray(cfg.queue)) {
      patterns = cfg.queue.filter(
        (p: unknown): p is string =>
          typeof p === 'string' && p.startsWith('/') && !p.startsWith('//'),
      );
    }
  } catch (_) {}
  cachedPatterns = patterns;
  return patterns;
}

/** Forgets the patterns read from the page (a new document, or a test). */
export function resetOfflineQueuePatterns(): void {
  cachedPatterns = null;
}

/**
 * Whether an action to `url` is queued while offline: a same-origin path
 * matching an `offline.queue` entry exactly, or under one ending in `*`.
 */
export function isQueueableActionUrl(url: string): boolean {
  const patterns = offlineQueuePatterns();
  if (!patterns.length || !url || typeof window === 'undefined') return false;
  let path: string;
  try {
    const parsed = new URL(url, window.location.href);
    const locOrigin =
      window.location.origin && window.location.origin !== 'null'
        ? window.location.origin
        : new URL(window.location.href).origin;
    if (parsed.origin !== locOrigin) return false;
    path = parsed.pathname;
  } catch (_) {
    return false;
  }
  return patterns.some((p) =>
    p.endsWith('*') ? path.startsWith(p.slice(0, -1)) : path === p,
  );
}

/** A fresh idempotency key. */
export function newOutboxId(): string {
  const c = (globalThis as {crypto?: {randomUUID?: () => string}}).crypto;
  if (c && typeof c.randomUUID === 'function') return c.randomUUID();
  let id = '';
  for (let i = 0; i < 32; i++) {
    id += Math.floor(Math.random() * 16).toString(16);
  }
  return id;
}

function storageAdapter(): StorageAdapterLike | null {
  if (typeof window === 'undefined') return null;
  const get = (window as unknown as OutboxWindow).AetherPlugins?.storage
    ?.getStorageAdapter;
  // PersistStorageMode 3: IndexedDB (localStorage where unavailable).
  return typeof get === 'function' ? get(3) : null;
}

interface LockManagerLike {
  request<T>(
    name: string,
    options: {ifAvailable?: boolean},
    callback: (lock: unknown) => Promise<T>,
  ): Promise<T>;
}

function lockManager(): LockManagerLike | null {
  const nav =
    typeof navigator !== 'undefined'
      ? (navigator as {locks?: LockManagerLike})
      : null;
  return nav?.locks && typeof nav.locks.request === 'function'
    ? nav.locks
    : null;
}

/** In-page lock chains by name, where Web Locks are unavailable. */
const localChains = new Map<string, Promise<unknown>>();
/** Names held in this page, for `ifAvailable` without Web Locks. */
const localHeld = new Set<string>();

/**
 * Runs `fn` holding the app-wide lock `name` (Web Locks; an in-page chain
 * per name where unavailable). With `ifAvailable`, resolves to null without
 * running `fn` when another holder has it. Locks of different names nest.
 */
export async function withOutboxLock<T>(
  name: string,
  fn: () => Promise<T>,
  ifAvailable = false,
): Promise<T | null> {
  const locks = lockManager();
  if (locks) {
    return locks.request(name, {ifAvailable}, async (lock) =>
      lock === null ? null : fn(),
    );
  }
  if (ifAvailable && localHeld.has(name)) return null;
  const task = async () => {
    localHeld.add(name);
    try {
      return await fn();
    } finally {
      localHeld.delete(name);
    }
  };
  const run = (localChains.get(name) ?? Promise.resolve()).then(task, task);
  localChains.set(
    name,
    run.catch(() => {}),
  );
  return run;
}

function parseEntries(raw: unknown): OutboxEntry[] {
  let value = raw;
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value);
    } catch (_) {
      return [];
    }
  }
  if (!Array.isArray(value)) return [];
  return value.filter(
    (e): e is OutboxEntry =>
      !!e &&
      typeof e === 'object' &&
      typeof (e as OutboxEntry).id === 'string' &&
      typeof (e as OutboxEntry).url === 'string' &&
      typeof (e as OutboxEntry).method === 'string',
  );
}

/** The queue, oldest first. */
export async function readOutbox(): Promise<OutboxEntry[]> {
  const adapter = storageAdapter();
  if (!adapter) return [];
  try {
    return parseEntries(await adapter.getItem(OUTBOX_STORAGE_KEY));
  } catch (_) {
    return [];
  }
}

async function writeOutbox(entries: OutboxEntry[]): Promise<void> {
  const adapter = storageAdapter();
  if (!adapter) return;
  if (entries.length) {
    await adapter.setItem(OUTBOX_STORAGE_KEY, entries);
  } else {
    await adapter.removeItem(OUTBOX_STORAGE_KEY);
  }
}

const MUTATE_LOCK = 'aether-offline-actions';

/** Rewrites the queue under the lock; returns the new list. */
export async function updateOutbox(
  mutate: (entries: OutboxEntry[]) => OutboxEntry[],
): Promise<OutboxEntry[]> {
  const result = await withOutboxLock(MUTATE_LOCK, async () => {
    const next = mutate(await readOutbox());
    await writeOutbox(next);
    return next;
  });
  return result ?? [];
}

/** Appends `entry`; false (nothing stored) when storage or room is missing. */
export async function appendOutbox(entry: OutboxEntry): Promise<boolean> {
  if (!storageAdapter()) return false;
  let added = false;
  try {
    await updateOutbox((entries) => {
      if (entries.length >= MAX_OUTBOX_ENTRIES) return entries;
      added = true;
      return [...entries, entry];
    });
  } catch (_) {
    return false;
  }
  return added;
}

/** Empties the queue, and drops the unsafe queue earlier runtimes kept. */
export async function clearOutbox(): Promise<void> {
  await updateOutbox(() => []).catch(() => {});
  dropLegacyQueue();
}

/**
 * Earlier runtimes queued every failed action in localStorage without the
 * dispatching route's trust, so a replay could carry credentials the action
 * never had. Those entries are dropped, never sent.
 */
export function dropLegacyQueue(): void {
  try {
    if (typeof localStorage === 'undefined') return;
    if (localStorage.getItem(LEGACY_QUEUE_KEY) !== null) {
      localStorage.removeItem(LEGACY_QUEUE_KEY);
      console.debug(
        '⚡ [Aether RPC] Dropped actions queued by an earlier runtime (no trust recorded).',
      );
    }
  } catch (_) {}
}
