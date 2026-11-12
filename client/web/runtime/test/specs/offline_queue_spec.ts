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

// The web offline action queue (STATE_SEMANTICS.md §6a): which actions are
// queued, what is stored, and how the queue replays (src/outbox.ts,
// plugins/rpc.ts), against a fake page, network and storage.

import {
  OUTBOX_STORAGE_KEY,
  OutboxEntry,
  isQueueableActionUrl,
  resetOfflineQueuePatterns,
} from '../../src/outbox';
import {NormalizedEntityStore} from '../../src/plugins/entities';
import {
  clearOfflineActionQueue,
  dispatchAction,
  flushOfflineActionQueue,
} from '../../src/plugins/rpc';

interface FakeRequest {
  url: string;
  init: {
    method?: string;
    headers?: Record<string, string>;
    body?: string;
    credentials?: string;
    aetherAuth?: {trusted?: boolean};
  };
}

interface FakePage {
  win: Record<string, unknown>;
  state: Record<string, unknown>;
  store: NormalizedEntityStore;
  stored: Map<string, unknown>;
  requests: FakeRequest[];
  events: Array<{type: string; detail: unknown}>;
  respond: (url: string, init: FakeRequest['init']) => Promise<Response>;
  online: boolean;
  trusted: boolean;
}

const ORIGIN = 'https://app.example';

function installFakePage(queue: string[]): FakePage {
  const g = globalThis as Record<string, unknown>;
  const state: Record<string, unknown> = {};
  const store = new NormalizedEntityStore();
  const stored = new Map<string, unknown>();
  const page: FakePage = {
    win: {},
    state,
    store,
    stored,
    requests: [],
    events: [],
    respond: async () => new Response('{}', {status: 200}),
    online: true,
    trusted: true,
  };
  const applyStateDelta = (delta: Record<string, unknown>) => {
    if (Array.isArray(delta?.['operations'])) {
      store.setInitialEntities(delta);
    } else {
      Object.assign(state, delta);
    }
  };
  page.win = {
    location: new URL(`${ORIGIN}/todos`),
    Aether: {
      state,
      applyStateDelta,
      isCurrentRouteTrusted: () => page.trusted,
      allowedRpc: ['/api/notes/2'],
      fetch: async (url: string, init: FakeRequest['init']) => {
        page.requests.push({url, init});
        if (!page.online) throw new TypeError('Failed to fetch');
        return page.respond(url, init);
      },
      entities: store,
    },
    AetherPlugins: {
      entities: {store, normalizedEntityStore: store},
      storage: {
        getStorageAdapter: (mode: number) =>
          mode === 3
            ? {
                getItem: async (k: string) => stored.get(k),
                setItem: async (k: string, v: unknown) => {
                  stored.set(k, JSON.parse(JSON.stringify(v)));
                },
                removeItem: async (k: string) => void stored.delete(k),
              }
            : null,
      },
    },
    dispatchEvent: (ev: {type: string; detail?: unknown}) => {
      page.events.push({type: ev.type, detail: ev.detail});
      return true;
    },
  };
  const tags: Record<string, string> = {
    __AE_OFFLINE_CONFIG__: JSON.stringify({
      service_worker: false,
      pwa: false,
      queue,
    }),
  };
  g['window'] = page.win;
  g['document'] = {
    getElementById: (id: string) =>
      id in tags ? {textContent: tags[id]} : null,
  };
  Object.defineProperty(g, 'navigator', {
    configurable: true,
    get: () => ({onLine: page.online}),
  });
  resetOfflineQueuePatterns();
  return page;
}

function queued(page: FakePage): OutboxEntry[] {
  return (page.stored.get(OUTBOX_STORAGE_KEY) as OutboxEntry[]) ?? [];
}

/** An optimistic edit of `todo:1` under `rollbackId`, as an action's would be. */
function editTodo(page: FakePage, rollbackId: string, done: boolean): void {
  page.store.applyOptimisticMutation(rollbackId, {
    operations: [
      {
        op: 'replace',
        entity_type: 'todo',
        entity_id: '1',
        entity_properties: {title: 'Buy milk', done},
      },
    ],
  });
}

describe('offline action queue', () => {
  let saved: Record<string, unknown>;

  beforeEach(() => {
    const g = globalThis as Record<string, unknown>;
    saved = {
      window: g['window'],
      document: g['document'],
      navigator: Object.getOwnPropertyDescriptor(g, 'navigator'),
    };
  });

  afterEach(() => {
    const g = globalThis as Record<string, unknown>;
    g['window'] = saved['window'];
    g['document'] = saved['document'];
    const nav = saved['navigator'] as PropertyDescriptor | undefined;
    if (nav) {
      Object.defineProperty(g, 'navigator', nav);
    } else {
      delete g['navigator'];
    }
    resetOfflineQueuePatterns();
  });

  it('queues only same-origin paths the app lists', () => {
    installFakePage(['/api/todos/*', '/api/notes/2']);
    expect(isQueueableActionUrl('/api/todos/1')).toBe(true);
    expect(isQueueableActionUrl(`${ORIGIN}/api/todos/1?x=1`)).toBe(true);
    expect(isQueueableActionUrl('/api/notes/2')).toBe(true);
    expect(isQueueableActionUrl('/api/notes/3')).toBe(false);
    expect(isQueueableActionUrl('/api/todosx')).toBe(false);
    expect(isQueueableActionUrl('https://api.example/api/todos/1')).toBe(false);
    installFakePage([]);
    expect(isQueueableActionUrl('/api/todos/1')).toBe(false);
  });

  it('keeps a listed action offline with its optimistic edit, and fails any other', async () => {
    const page = installFakePage(['/api/todos/*']);
    page.store.setEntity('todo', '1', {title: 'Buy milk', done: false});
    page.online = false;
    editTodo(page, 'rb_toggle', true);
    let errored = false;
    await dispatchAction(
      {url: '/api/todos/1', params: {done: true}, rollbackId: 'rb_toggle'},
      undefined,
      undefined,
      undefined,
      {
        method: 'PATCH',
        rollbackOnError: true,
        errorStateKey: 'err',
        onError: () => {
          errored = true;
        },
      },
    );
    expect(page.requests.length).withContext('not sent offline').toBe(0);
    expect(errored).toBe(false);
    expect(page.store.getEntityByKey('todo:1')?.fields['done']).toBe(true);
    const entries = queued(page);
    expect(entries.length).toBe(1);
    expect(entries[0].method).toBe('PATCH');
    expect(entries[0].url).toBe('/api/todos/1');
    expect(entries[0].body).toBe('{"done":true}');
    expect(entries[0].trusted).toBe(true);
    expect(entries[0].headers['X-Aether-Rollback-Id']).toBe('rb_toggle');
    expect(entries[0].rollbackId).toBe(`rb_toggle#${entries[0].id}`);
    expect(
      (entries[0].edit?.entities?.['todo:1'] as {fields: {done: boolean}})
        .fields.done,
    ).toBe(true);
    expect(page.state['sys.offline.pending']).toBe(1);

    // Not listed: sent, fails as offline, rolls back (§6).
    await dispatchAction(
      {url: '/api/profile', params: {}, errorStateKey: 'profile_err'},
      undefined,
      undefined,
      undefined,
      {method: 'POST', rollbackOnError: true},
    );
    expect(queued(page).length).toBe(1);
    expect(String(page.state['profile_err'])).toContain('Network error');
  });

  it('queues a listed action whose request failed on the network, never one that got a reply', async () => {
    const page = installFakePage(['/api/todos/*']);
    page.online = true;
    page.respond = async () => {
      throw new TypeError('Failed to fetch');
    };
    await dispatchAction(
      {url: '/api/todos/2', params: {a: 1}},
      undefined,
      undefined,
      undefined,
      {
        method: 'POST',
      },
    );
    expect(queued(page).length).toBe(1);

    page.respond = async () => new Response('nope', {status: 500});
    await dispatchAction(
      {url: '/api/todos/3', params: {}},
      undefined,
      undefined,
      undefined,
      {
        method: 'POST',
        errorStateKey: 'e',
      },
    );
    expect(queued(page).length).withContext('an HTTP 500 is an answer').toBe(1);
  });

  it('replays in order with idempotency keys, keeps trust, commits, rejects and stops at a retry', async () => {
    const page = installFakePage(['/api/todos/*', '/api/notes/2']);
    page.store.setEntity('todo', '1', {title: 'Buy milk', done: false});
    page.online = false;
    editTodo(page, 'rb_a', true);
    await dispatchAction(
      {url: '/api/todos/1', params: {done: true}, rollbackId: 'rb_a'},
      undefined,
      undefined,
      undefined,
      {method: 'PATCH'},
    );
    page.trusted = false;
    await dispatchAction(
      {url: '/api/notes/2', params: {n: 1}},
      undefined,
      undefined,
      undefined,
      {method: 'POST'},
    );
    page.trusted = true;
    await dispatchAction(
      {url: '/api/todos/9', params: {}},
      undefined,
      undefined,
      undefined,
      {method: 'DELETE'},
    );
    expect(queued(page).length).toBe(3);

    page.online = true;
    page.respond = async (url) =>
      url === '/api/notes/2'
        ? new Response('{}', {status: 409})
        : url === '/api/todos/9'
          ? new Response('', {status: 503})
          : new Response('{}', {status: 200});
    await flushOfflineActionQueue();

    expect(page.requests.map((r) => r.url)).toEqual([
      '/api/todos/1',
      '/api/notes/2',
      '/api/todos/9',
    ]);
    const [first, second] = page.requests;
    expect(first.init.headers?.['Idempotency-Key']).toMatch(/\S{8,}/);
    expect(first.init.aetherAuth?.trusted).toBe(true);
    expect(first.init.credentials).toBeUndefined();
    expect(second.init.aetherAuth?.trusted)
      .withContext('untrusted at dispatch')
      .toBe(false);
    expect(second.init.credentials).toBe('omit');
    // Sent: the edit is committed and kept.
    expect(page.store.getEntityByKey('todo:1')?.fields['done']).toBe(true);
    expect(page.store.rollbackStackSize()).toBe(0);
    // Rejected: reported and dropped.
    expect(page.state['sys.offline.rejected']).toEqual({
      url: '/api/notes/2',
      status: 409,
    });
    expect(page.events.map((e) => e.type)).toContain(
      'aether:offline_action_rejected',
    );
    // 503: kept for later, attempt counted.
    const left = queued(page);
    expect(left.length).toBe(1);
    expect(left[0].url).toBe('/api/todos/9');
    expect(left[0].attempts).toBe(1);
    expect(page.state['sys.offline.pending']).toBe(1);

    // The same idempotency key on the retry.
    const key = page.requests[2].init.headers?.['Idempotency-Key'];
    page.respond = async () => new Response(null, {status: 204});
    await flushOfflineActionQueue();
    expect(page.requests[3].init.headers?.['Idempotency-Key']).toBe(key);
    expect(queued(page).length).toBe(0);
    expect(page.state['sys.offline.pending']).toBe(0);
  });

  it('rolls back a queued edit the server rejects', async () => {
    const page = installFakePage(['/api/todos/*']);
    page.store.setEntity('todo', '1', {title: 'Buy milk', done: false});
    page.online = false;
    editTodo(page, 'rb_b', true);
    await dispatchAction(
      {url: '/api/todos/1', params: {done: true}, rollbackId: 'rb_b'},
      undefined,
      undefined,
      undefined,
      {method: 'PATCH'},
    );
    page.online = true;
    page.respond = async () => new Response('{}', {status: 412});
    await flushOfflineActionQueue();
    expect(page.store.getEntityByKey('todo:1')?.fields['done']).toBe(false);
    expect(queued(page).length).toBe(0);
  });

  it('re-applies a queued edit after a reload over the fresh server value', () => {
    const page = installFakePage(['/api/todos/*']);
    // A new document: the server rendered the record again.
    page.store.setEntity('todo', '1', {title: 'Buy oat milk', done: false});
    page.store.restorePendingEdit('rb#1', {
      entities: {
        'todo:1': {
          id: '1',
          entity_type: 'todo',
          fields: {title: 'Buy milk', done: true},
          version: 3,
        },
      },
    });
    expect(page.store.getEntityByKey('todo:1')?.fields['done']).toBe(true);
    page.store.rollbackMutation('rb#1');
    expect(page.store.getEntityByKey('todo:1')?.fields).toEqual({
      title: 'Buy oat milk',
      done: false,
    });
  });

  it('discards the queue and its edits on clear', async () => {
    const page = installFakePage(['/api/todos/*']);
    page.store.setEntity('todo', '1', {title: 'Buy milk', done: false});
    page.online = false;
    editTodo(page, 'rb_c', true);
    await dispatchAction(
      {url: '/api/todos/1', params: {done: true}, rollbackId: 'rb_c'},
      undefined,
      undefined,
      undefined,
      {method: 'PATCH'},
    );
    await clearOfflineActionQueue();
    expect(queued(page).length).toBe(0);
    expect(page.store.getEntityByKey('todo:1')?.fields['done']).toBe(false);
    expect(page.state['sys.offline.pending']).toBe(0);
  });
});
