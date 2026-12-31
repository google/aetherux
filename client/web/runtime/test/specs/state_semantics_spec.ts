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

// DOM tier: the web runtime's state semantics (conformance/STATE_SEMANTICS.md).
//
// 1. The shared corpus (conformance/testdata/state_semantics_corpus.json),
//    which every client runs. Each case boots a real SSR page with the real
//    runtime bundle, replaces the page's state with the case's
//    `initial_state`, and drives the public entry points a page uses:
//    `Aether.applyStateDelta({operations})` for a `delta` step and
//    `Aether.fetchResource(spec)` -- with `Aether.fetch` answering from the
//    step -- for a `resource` step.
// 2. Focused specs for the paths the corpus reaches only indirectly: the
//    `stateDelta` action, `Aether.applyStateDelta` after every plugin's
//    `init` (the rpc plugin used to replace it with a forwarder that called
//    itself), the resource cache and its storage adapter, and entity -> set
//    republishing.

import {StateWriteSource} from '../../src/constants';
import {
  BootedPage,
  bootGoldenPage,
  describeDom,
  readConformanceJson,
} from '../harness';

interface CorpusResourceSpec {
  id: string;
  append_key?: string;
  cursor_key?: string;
}

interface CorpusStep {
  kind: 'delta' | 'resource';
  operations?: Array<{op: string; path: string; value?: unknown}>;
  spec?: CorpusResourceSpec;
  url?: string;
  status?: number;
  body?: unknown;
}

interface CorpusCase {
  id: string;
  is_trusted: boolean;
  initial_state: Record<string, unknown>;
  steps: CorpusStep[];
  expected_state: Record<string, unknown>;
  expected_absent?: string[];
}

/** A JSON copy in this realm (the page's arrays and objects come from jsdom's). */
function clone<T>(v: T): T {
  return v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T);
}

function bootPage(trusted = true): BootedPage {
  return bootGoldenPage('blank/index', {
    // The chunks a page with transitions, styled runs and `sys.*` keys loads.
    plugins: ['transitions', 'rich_text', 'system'],
    beforeBoot(window: any) {
      if (!trusted) {
        window.document
          .getElementById('ae-root')
          .setAttribute('ae-trusted', 'false');
      }
    },
  });
}

/** Replaces the page's state (everything but the `sys.*` namespace) with `initial`. */
function resetState(page: BootedPage, initial: Record<string, unknown>): void {
  const live = page.Aether._liveState;
  for (const k of Object.keys(live)) {
    if (!k.startsWith('sys.')) delete live[k];
  }
  Object.assign(live, clone(initial));
}

/** The page's state without the `sys.*` namespace, as plain JSON. */
function stateSnapshot(page: BootedPage): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(
    page.Aether._liveState as Record<string, unknown>,
  )) {
    if (!k.startsWith('sys.')) out[k] = v;
  }
  return clone(out);
}

interface Recorded {
  url: string;
  ifNoneMatch: string | null;
}

/**
 * Stands in for the network behind `Aether.fetch`: each request is answered by
 * the next queued response and recorded with its `If-None-Match`.
 */
class FakeServer {
  readonly requests: Recorded[] = [];
  private readonly queue: Array<{status: number; body?: unknown}> = [];
  private served = 0;

  constructor(page: BootedPage) {
    page.window.Aether.fetch = async (
      url: string,
      opts?: {headers?: Record<string, string>},
    ) => {
      const headers = opts?.headers ?? {};
      const inm = Object.entries(headers).find(
        ([k]) => k.toLowerCase() === 'if-none-match',
      );
      this.requests.push({url, ifNoneMatch: inm ? String(inm[1]) : null});
      const next = this.queue.shift();
      if (!next) throw new Error(`FakeServer: unexpected request for ${url}`);
      const etag = next.status === 200 ? `"${url}#${++this.served}"` : null;
      const body = clone(next.body);
      return {
        status: next.status,
        ok: next.status >= 200 && next.status < 300,
        statusText: String(next.status),
        headers: {
          get: (name: string) => (name.toLowerCase() === 'etag' ? etag : null),
        },
        json: async () => body,
        text: async () => JSON.stringify(body),
      };
    };
  }

  respond(status: number, body?: unknown): void {
    this.queue.push({status, body});
  }
}

function resourceSpec(
  spec: CorpusResourceSpec,
  url: string,
  extra: Record<string, unknown> = {},
): any {
  const out: any = {id: spec.id, fetchUrl: url, ...extra};
  if (spec.append_key) out.appendKey = spec.append_key;
  if (spec.cursor_key) out.cursorKey = spec.cursor_key;
  return out;
}

async function runStep(
  page: BootedPage,
  server: FakeServer,
  step: CorpusStep,
): Promise<void> {
  if (step.kind === 'delta') {
    page.Aether.applyStateDelta({operations: clone(step.operations)});
  } else {
    server.respond(step.status!, step.body);
    await page.Aether.fetchResource(resourceSpec(step.spec!, step.url!));
  }
  await page.settle();
}

describeDom(
  'state semantics corpus (conformance/testdata/state_semantics_corpus.json)',
  () => {
    const corpus = readConformanceJson<{cases: CorpusCase[]}>(
      'state_semantics_corpus.json',
    );

    it('has cases', () => {
      expect(corpus.cases.length).toBeGreaterThan(0);
    });

    for (const c of corpus.cases) {
      it(c.id, async () => {
        const page = bootPage(c.is_trusted);
        try {
          expect(page.Aether.isCurrentRouteTrusted()).toBe(c.is_trusted);
          const server = new FakeServer(page);
          resetState(page, c.initial_state);
          for (const step of c.steps) {
            await runStep(page, server, step);
          }
          expect(stateSnapshot(page))
            .withContext(c.id)
            .toEqual(c.expected_state);
          for (const key of c.expected_absent ?? []) {
            expect(key in page.Aether._liveState)
              .withContext(`${c.id}: ${key} must be absent`)
              .toBe(false);
          }
        } finally {
          page.close();
        }
      });
    }
  },
);

describeDom('Aether.applyStateDelta after boot', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootPage();
  });

  afterEach(() => {
    page.close();
  });

  // Every plugin's `init` runs at boot in plugin order; `rpc` comes after
  // `state` and used to assign `Aether.applyStateDelta` a forwarder that
  // called `Aether.applyStateDelta` -- itself.
  it('applies a delta instead of recursing through the rpc plugin', () => {
    expect(() => page.Aether.applyStateDelta({specKey: 1})).not.toThrow();
    expect(page.Aether._liveState.specKey).toBe(1);
    expect(() =>
      page.Aether.applyStateDelta({
        operations: [{op: 'replace', path: 'specKey', value: 2}],
      }),
    ).not.toThrow();
    expect(page.Aether._liveState.specKey).toBe(2);
  });

  it('still applies deltas after the SPA re-runs the rpc plugin init', () => {
    page.window.AetherPlugins.rpc.init();
    expect(() => page.Aether.applyStateDelta({specKey: 3})).not.toThrow();
    expect(page.Aether._liveState.specKey).toBe(3);
  });

  it('a server-action state_delta reaches the state plugin', async () => {
    page.window.Aether.fetch = async () => ({
      ok: true,
      status: 200,
      text: async () =>
        JSON.stringify({
          state_delta: {
            operations: [{op: 'add', path: 'log', value: ['a', 'b']}],
          },
        }),
    });
    resetState(page, {log: ['x']});
    await page.window.AetherPlugins.rpc.dispatchAction('/api/spec_action', {});
    expect(clone(page.Aether._liveState.log)).toEqual(['x', 'a', 'b']);
  });

  // STATE_SEMANTICS §20: a target no longer swallows the server's patch.
  it('a targeted server action applies the envelope and binds its result', async () => {
    const respond = (body: unknown) => {
      page.window.Aether.fetch = async () => ({
        ok: true,
        status: 200,
        text: async () => JSON.stringify(body),
      });
    };
    resetState(page, {});
    respond({state_delta: {saved: true, out: 'from delta'}, result: {id: 7}});
    const value = await page.window.AetherPlugins.rpc.dispatchAction(
      '/api/spec_action',
      {},
      undefined,
      undefined,
      {targetStateKey: 'out', targetBinding: 'bound'},
    );
    expect(clone(value)).toEqual({id: 7});
    expect(page.Aether._liveState.saved).toBeTrue();
    expect(clone(page.Aether._liveState.out)).toEqual({id: 7});
    expect(clone(page.Aether._liveState.bound)).toEqual({id: 7});

    // Without `result` the whole body is the value; a plain body with a
    // target is only the target's value.
    const envelope = {stateDelta: {n: 2}};
    respond(envelope);
    expect(
      clone(
        await page.window.AetherPlugins.rpc.dispatchAction(
          '/api/spec_action',
          {},
          undefined,
          undefined,
          {targetStateKey: 'out'},
        ),
      ),
    ).toEqual(envelope);
    expect(page.Aether._liveState.n).toBe(2);
    respond({name: 'Ada'});
    await page.window.AetherPlugins.rpc.dispatchAction(
      '/api/spec_action',
      {},
      undefined,
      undefined,
      {targetStateKey: 'out'},
    );
    expect('name' in page.Aether._liveState).toBeFalse();
    expect(clone(page.Aether._liveState.out)).toEqual({name: 'Ada'});
  });

  it('the SSR handler and the script path share applyServerActionBody', () => {
    resetState(page, {});
    const apply = page.window.Aether.applyServerActionBody;
    expect(apply({state_delta: {a: 1}, result: 'r'}, true)).toBe('r');
    expect(page.Aether._liveState.a).toBe(1);
    // No target: a plain body merges; an envelope's `result` is not state.
    expect(clone(apply({b: 2}, false))).toEqual({b: 2});
    expect(page.Aether._liveState.b).toBe(2);
    apply({state_delta: {c: 3}, result: 'r'}, false);
    expect(page.Aether._liveState.c).toBe(3);
    expect('result' in page.Aether._liveState).toBeFalse();
    expect(apply('text', true)).toBe('text');
  });
});

describeDom('a route state replaces the live state', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootPage();
  });

  afterEach(() => {
    page.close();
  });

  it('deletes route keys the new state does not carry and keeps client-owned keys', () => {
    resetState(page, {
      title: 'Old',
      old_only: 'gone',
      count: 0,
      'storage.theme': 'dark',
      'session.cart': 2,
      'sys.experiments.beta': 'on',
    });
    page.Aether.replaceRouteState({title: 'New', count: 3, news: []});
    const live = page.Aether._liveState;
    expect(live.title).toBe('New');
    expect(live.count).toBe(3);
    expect(clone(live.news)).toEqual([]);
    // Not in the new state: removed, never left at a stale value.
    expect('old_only' in live).toBeFalse();
    // Experiment flags come with each route, so a route without one drops it.
    expect('sys.experiments.beta' in live).toBeFalse();
    // Client-owned keys survive.
    expect(live['storage.theme']).toBe('dark');
    expect(live['session.cart']).toBe(2);
  });

  it('accepts the state as JSON text, as a page payload carries it', () => {
    resetState(page, {a: 1, b: 2});
    page.Aether.replaceRouteState(JSON.stringify({b: 5}));
    expect('a' in page.Aether._liveState).toBeFalse();
    expect(page.Aether._liveState.b).toBe(5);
  });

  it('honors {isTrusted: false} to isolate storage.*/session.* and drop privileged keys', () => {
    resetState(page, {
      'storage.theme': 'host',
      'session.token': 'host-secret',
      'sys.theme': 'light',
      '_aether_orig': 'kept',
    });
    page.Aether.replaceRouteState(
      {
        title: 'Untrusted',
        'storage.theme': 'evil',
        'session.token': 'hijacked',
        'sys.theme': 'dark',
        '_aether_evil': true,
      },
      {isTrusted: false},
    );
    const live = page.Aether._liveState;
    expect(live.title).toBe('Untrusted');
    expect(live['storage.theme']).toBe('host');
    expect(live['session.token']).toBe('host-secret');
    expect(live['sandbox.storage.theme']).toBe('evil');
    expect(live['sandbox.session.token']).toBe('hijacked');
    expect(live['sys.theme']).toBe('light');
    expect(live['_aether_orig']).toBe('kept');
    expect('_aether_evil' in live).toBeFalse();
  });
});

describeDom('state patch operations (STATE_SEMANTICS.md §2)', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootPage();
  });

  afterEach(() => {
    page.close();
  });

  it('add spreads a list value and pushes anything else, starting from [] when the target is not a list', () => {
    resetState(page, {items: [1], notList: 'x'});
    page.Aether.applyStateDelta({
      operations: [
        {op: 'add', path: 'items', value: [2, [3]]},
        {op: 'add', path: 'items', value: {id: 'o'}},
        {op: 'add', path: 'notList', value: 7},
      ],
    });
    // Ops in one delta see each other's results.
    expect(clone(page.Aether._liveState.items)).toEqual([1, 2, [3], {id: 'o'}]);
    expect(clone(page.Aether._liveState.notList)).toEqual([7]);
  });

  it('remove with a value drops every deep-equal element and nothing else', () => {
    resetState(page, {
      items: [
        {id: 'a', tags: ['x']},
        {id: 'a', tags: ['y']},
        {tags: ['x'], id: 'a'},
        'a',
        null,
      ],
    });
    page.Aether.applyStateDelta({
      operations: [
        {op: 'remove', path: 'items', value: {id: 'a', tags: ['x']}},
      ],
    });
    expect(clone(page.Aether._liveState.items)).toEqual([
      {id: 'a', tags: ['y']},
      'a',
      null,
    ]);
  });

  it('remove without a value deletes the key and notifies watchers and bound slots', async () => {
    resetState(page, {userName: 'Ada'});
    page.Aether.applyStateDelta({userName: 'Ada'});
    await page.settle();
    const seen: unknown[] = [];
    page.Aether.watch('userName', (v: unknown) =>
      seen.push(v === undefined ? '<undefined>' : v),
    );
    const before = page.document.getElementById('ae-root').textContent;
    expect(before).toContain('Ada');

    page.Aether.applyStateDelta({
      operations: [{op: 'remove', path: 'userName'}],
    });
    await page.settle();

    expect('userName' in page.Aether._liveState).toBe(false);
    expect(seen).toEqual(['<undefined>']);
    expect(page.document.getElementById('ae-root').textContent).not.toContain(
      'Ada',
    );
  });

  it('remove with a value on a list is observable', async () => {
    resetState(page, {items: ['a', 'b']});
    const seen: unknown[] = [];
    page.Aether.watch('items', (v: unknown) => seen.push(clone(v)));
    page.Aether.applyStateDelta({
      operations: [{op: 'remove', path: 'items', value: 'a'}],
    });
    await page.settle();
    expect(seen).toEqual([['b']]);
  });
});

describeDom('the stateDelta / mutateResource action', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootPage();
  });

  afterEach(() => {
    page.close();
  });

  async function run(cmd: Record<string, unknown>): Promise<void> {
    // The JSON command tier of the public dispatcher (actions.ts).
    expect(
      page.Aether.executeAction(
        JSON.stringify({__action_type: 'stateDelta', ...cmd}),
      ),
    ).toBe(true);
    await page.settle();
  }

  it('translates {op, targetKey, id, value} to patch operations and writes no literal op keys', async () => {
    resetState(page, {
      items: [
        {id: 'a', n: 1},
        {id: 'b', n: 2},
      ],
    });
    await run({op: 'append', targetKey: 'items', value: {id: 'c', n: 3}});
    await run({op: 'prepend', targetKey: 'items', value: {id: 'z', n: 0}});
    await run({op: 'update', targetKey: 'items', id: 'b', value: {n: 20}});
    await run({
      op: 'replace',
      targetKey: 'items',
      id: 'a',
      value: {id: 'a', n: 10},
    });
    await run({op: 'remove', targetKey: 'items', id: 'c'});
    expect(stateSnapshot(page)).toEqual({
      items: [
        {id: 'z', n: 0},
        {id: 'a', n: 10},
        {id: 'b', n: 20},
      ],
    });
    await run({op: 'append', key: 'items', value: [{id: 'd'}, {id: 'e'}]});
    await run({op: 'remove', targetKey: 'items', value: {id: 'd'}});
    await run({op: 'replace', targetKey: 'title', value: 'T'});
    await run({op: 'remove', targetKey: 'title'});
    expect(stateSnapshot(page)).toEqual({
      items: [{id: 'z', n: 0}, {id: 'a', n: 10}, {id: 'b', n: 20}, {id: 'e'}],
    });
  });
});

describeDom('resources (STATE_SEMANTICS.md §3)', () => {
  let page: BootedPage;
  let server: FakeServer;

  beforeEach(() => {
    page = bootPage();
    server = new FakeServer(page);
    resetState(page, {});
  });

  afterEach(() => {
    page.close();
  });

  it('pages an append resource into its append key without writing op/targetKey/value keys', async () => {
    const spec = {
      id: 'feed',
      fetchUrl: '/api/feed',
      appendKey: 'items',
      cursorKey: 'cursor',
      pageSize: 2,
    };
    server.respond(200, {items: [{id: 'a'}, {id: 'b'}], nextCursor: 'c1'});
    await page.Aether.fetchResource(spec);
    server.respond(200, {data: [{id: 'c'}], cursor: 'c2'});
    await page.Aether.fetchResource({...spec, fetchUrl: '/api/feed?cursor=c1'});
    expect(stateSnapshot(page)).toEqual({
      items: [{id: 'a'}, {id: 'b'}, {id: 'c'}],
      cursor: 'c2',
    });
    expect(server.requests.map((r) => r.url)).toEqual([
      '/api/feed?pageSize=2',
      '/api/feed?cursor=c1&pageSize=2',
    ]);
    expect(server.requests.every((r) => r.ifNoneMatch === null)).toBe(true);
  });

  it('normalizes only an entity-set resource, under its declared type', async () => {
    const store = page.window.AetherPlugins.entities.store;
    server.respond(200, [{id: 'p1', price: 1}]);
    await page.Aether.fetchResource({id: 'plain', fetchUrl: '/api/plain'});
    expect(store.getEntityByKey('product:p1')).toBeUndefined();
    expect(store.getEntityByKey('p1')).toBeUndefined();
    expect(store.getSet('plain')).toBeUndefined();

    server.respond(200, [{id: 'p1', price: 1}]);
    await page.Aether.fetchResource({
      id: 'catalog',
      fetchUrl: '/api/catalog',
      entityType: 'product',
    });
    expect(clone(store.getEntityByKey('product:p1').fields)).toEqual({
      id: 'p1',
      price: 1,
    });
    expect(store.getEntityByKey('p1'))
      .withContext('no bare-id alias')
      .toBeUndefined();
    expect(clone(store.getSet('catalog').item_ids)).toEqual(['product:p1']);
  });

  it('reads the cursor from body[cursor_key] only when nextCursor and cursor are absent', async () => {
    server.respond(200, {results: [1], page_token: 'p2'});
    await page.Aether.fetchResource({
      id: 'r',
      fetchUrl: '/api/r',
      appendKey: 'rows',
      cursorKey: 'page_token',
    });
    expect(stateSnapshot(page)).toEqual({rows: [1], page_token: 'p2'});
  });

  it('keys the validator cache by URL: If-None-Match and a 304 replay only for the same URL', async () => {
    const spec = {id: 'profile'};
    server.respond(200, {v: 1});
    await page.Aether.fetchResource({...spec, fetchUrl: '/api/profile?u=1'});
    server.respond(200, {v: 2});
    await page.Aether.fetchResource({...spec, fetchUrl: '/api/profile?u=2'});
    expect(clone(page.Aether._liveState.profile)).toEqual({v: 2});

    server.respond(304);
    await page.Aether.fetchResource({...spec, fetchUrl: '/api/profile?u=1'});
    expect(clone(page.Aether._liveState.profile)).toEqual({v: 1});

    server.respond(304);
    await page.Aether.fetchResource({...spec, fetchUrl: '/api/profile?u=3'});
    expect(clone(page.Aether._liveState.profile)).toEqual({v: 1});

    expect(server.requests).toEqual([
      {url: '/api/profile?u=1', ifNoneMatch: null},
      {url: '/api/profile?u=2', ifNoneMatch: null},
      {url: '/api/profile?u=1', ifNoneMatch: '"/api/profile?u=1#1"'},
      {url: '/api/profile?u=3', ifNoneMatch: null},
    ]);
  });

  it('keys the storage adapter by URL and never persists an append resource', async () => {
    const storage = page.window.localStorage;
    server.respond(200, {v: 1});
    await page.Aether.fetchResource({
      id: 'profile',
      fetchUrl: '/api/profile?u=1',
      persistMode: 2,
    });
    server.respond(200, {items: [1]});
    await page.Aether.fetchResource({
      id: 'feed',
      fetchUrl: '/api/feed',
      appendKey: 'items',
      persistMode: 2,
    });
    const keys: string[] = [];
    for (let i = 0; i < storage.length; i++) keys.push(storage.key(i));
    expect(keys.some((k) => k.includes('feed')))
      .withContext(keys.join(', '))
      .toBe(false);
    expect(
      keys.some((k) => k.includes('profile') && k.includes('/api/profile?u=1')),
    )
      .withContext(keys.join(', '))
      .toBe(true);

    // A cold paint from storage only replays the same URL's body.
    resetState(page, {});
    server.respond(304);
    await page.Aether.fetchResource({
      id: 'profile',
      fetchUrl: '/api/profile?u=2',
      persistMode: 2,
    });
    expect('profile' in page.Aether._liveState).toBe(false);
    expect(server.requests[server.requests.length - 1]).toEqual({
      url: '/api/profile?u=2',
      ifNoneMatch: null,
    });
  });

  it('evaluates fetchUrlExpr against live state, treats empty URL as disabled, refetches on state change, and honors staleTimeMs', async () => {
    const win = page.window as any;
    win.__ae_expr_manifest = win.__ae_expr_manifest || {};
    win.__ae_expr_manifest['e_dyn001'] = (s: any) =>
      s.category ? `/api/items/${s.category}` : '';

    // 1. Empty evaluated URL -> disabled (no fetch, no loading/error flip).
    resetState(page, {category: '', items_loading: false, items_error: null});
    const spec = {
      id: 'items',
      fetchUrl: '',
      fetchUrlExpr: 'e_dyn001',
      loadingKey: 'items_loading',
      errorKey: 'items_error',
      staleTimeMs: 60000,
    };
    const disabledRes = await page.Aether.fetchResource(spec);
    expect(disabledRes).toBeUndefined();
    expect(server.requests.length).toBe(0);
    expect(page.Aether._liveState.items_loading).toBe(false);

    // 2. Reactive state change to 'books' -> triggers fetch of '/api/items/books'.
    server.respond(200, [{id: 'b1'}]);
    page.Aether.state.category = 'books';
    await new Promise((r) => setTimeout(r, 10));
    expect(server.requests.map((r) => r.url)).toEqual(['/api/items/books']);
    expect(clone(page.Aether._liveState.items)).toEqual([{id: 'b1'}]);

    // 3. Reactive state change to 'movies' -> triggers fetch of '/api/items/movies'.
    server.respond(200, [{id: 'm1'}]);
    page.Aether.state.category = 'movies';
    await new Promise((r) => setTimeout(r, 10));
    expect(server.requests.map((r) => r.url)).toEqual([
      '/api/items/books',
      '/api/items/movies',
    ]);
    expect(clone(page.Aether._liveState.items)).toEqual([{id: 'm1'}]);

    // 4. Switching back to 'books' within staleTimeMs replays cached payload without network request.
    page.Aether.state.category = 'books';
    await new Promise((r) => setTimeout(r, 10));
    expect(server.requests.length).toBe(2);
    expect(clone(page.Aether._liveState.items)).toEqual([{id: 'b1'}]);
  });
});

describeDom(
  'entity updates republish the sets that contain them (STATE_SEMANTICS.md §4)',
  () => {
    let page: BootedPage;

    beforeEach(() => {
      page = bootPage();
    });

    afterEach(() => {
      page.close();
    });

    it('writes the hydrated set to state and notifies its watchers on setEntity and updateEntity', async () => {
      const store = page.window.AetherPlugins.entities.store;
      store.setEntity('product', 'p1', {id: 'p1', price: 1});
      store.setEntity('product', 'p2', {id: 'p2', price: 2});
      store.setSet('cart', {item_ids: ['product:p1', 'product:p2']});
      expect(clone(page.Aether._liveState.cart)).toEqual([
        {id: 'p1', price: 1},
        {id: 'p2', price: 2},
      ]);

      const seen: unknown[] = [];
      page.Aether.watch('cart', (v: unknown) => seen.push(clone(v)));
      store.setEntity('product', 'p2', {price: 20});
      store.updateEntity('product:p1', (d: any) => {
        d.price = 10;
      });
      await page.settle();
      expect(clone(page.Aether._liveState.cart)).toEqual([
        {id: 'p1', price: 10},
        {id: 'p2', price: 20},
      ]);
      expect(seen).toEqual([
        [
          {id: 'p1', price: 1},
          {id: 'p2', price: 20},
        ],
        [
          {id: 'p1', price: 10},
          {id: 'p2', price: 20},
        ],
      ]);
    });

    it('an entity patch operation in a delta updates the entity and republishes its sets', () => {
      const store = page.window.AetherPlugins.entities.store;
      store.setEntity('product', 'p1', {id: 'p1', price: 1});
      store.setSet('cart', {item_ids: ['product:p1']});
      page.Aether.applyStateDelta({
        operations: [
          {
            op: 'replace',
            entity_type: 'product',
            entity_id: 'p1',
            entity_properties: {id: 'p1', price: 5},
          },
        ],
      });
      expect(clone(store.getEntity('product', 'p1').fields)).toEqual({
        id: 'p1',
        price: 5,
      });
      expect(clone(page.Aether._liveState.cart)).toEqual([
        {id: 'p1', price: 5},
      ]);
    });

    it('rejects an entity op without an explicit type or with a typed id, inferring nothing', () => {
      const store = page.window.AetherPlugins.entities.store;
      page.Aether.applyStateDelta({
        operations: [
          {op: 'replace', entity_id: 'p1', entity_properties: {price: 1}},
          {
            op: 'replace',
            entity_type: 'product',
            entity_id: 'product:p1',
            entity_properties: {price: 2},
          },
          {
            op: 'replace',
            entity_type: 'product',
            entity_properties: {price: 3},
          },
        ],
      });
      expect(store.getEntityByKey('entity:p1')).toBeUndefined();
      expect(store.getEntityByKey('product:p1')).toBeUndefined();
      expect(store.getEntityByKey('product:product:p1')).toBeUndefined();
      expect(store.getEntityByKey('p1')).toBeUndefined();
    });

    it('keeps a pending optimistic edit across a server write and rolls back to the current server data', () => {
      const store = page.window.AetherPlugins.entities.store;
      store.setEntity('product', 'p1', {
        id: 'p1',
        price: '$79.99',
        status: 'In Stock',
      });
      expect(
        store.applyPatches([
          {
            kind: 'merge',
            entityType: 'product',
            id: 'p1',
            fields: {price: '$89.99'},
            rollbackId: 'rb_price',
          },
        ]),
      ).toBe(1);

      // A refetch lands while the edit is in flight: the edited field keeps the
      // pending value, the others take the server's.
      store.setEntity('product', 'p1', {
        id: 'p1',
        price: '$79.99',
        status: 'Low Stock',
      });
      expect(clone(store.getEntity('product', 'p1').fields)).toEqual({
        id: 'p1',
        price: '$89.99',
        status: 'Low Stock',
      });

      // The rollback restores the server's current data, not the pre-edit snapshot.
      expect(store.rollbackMutation('rb_price')).toBe(true);
      expect(clone(store.getEntity('product', 'p1').fields)).toEqual({
        id: 'p1',
        price: '$79.99',
        status: 'Low Stock',
      });
    });

    it('replaces a committed edit with the next server write', () => {
      const store = page.window.AetherPlugins.entities.store;
      store.setEntity('product', 'p1', {id: 'p1', price: '$79.99'});
      store.applyPatches([
        {
          kind: 'merge',
          entityType: 'product',
          id: 'p1',
          fields: {price: '$99.99'},
          rollbackId: 'rb_commit',
        },
      ]);
      expect(store.commitMutation('rb_commit')).toBe(true);
      page.Aether.applyStateDelta({
        operations: [
          {
            op: 'replace',
            entity_type: 'product',
            entity_id: 'p1',
            entity_properties: {price: '$79.99'},
          },
        ],
      });
      expect(store.getEntity('product', 'p1').fields.price).toBe('$79.99');
    });

    it('does not republish a set that does not contain the entity', () => {
      const store = page.window.AetherPlugins.entities.store;
      store.setSet('other', {item_ids: ['product:x']});
      const seen: unknown[] = [];
      page.Aether.watch('other', (v: unknown) => seen.push(v));
      store.setEntity('product', 'p9', {id: 'p9'});
      expect(seen).toEqual([]);
    });

    it('projects registered EntityBindings into state with dot-keys, version, and null on missing/delete', async () => {
      const win = page.window as any;
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_sel'] = (s: any) => s.selectedId || 'p1';

      resetState(page, {selectedId: 'p1'});
      const store = page.window.AetherPlugins.entities.store;
      store.setEntity('product', 'p1', {id: 'p1', name: 'Keyboard', price: 99});
      store.setEntity('product', 'p2', {id: 'p2', name: 'Mouse', price: 49});

      page.Aether.registerEntityBindings([
        {
          stateKey: 'entities.product',
          entityType: 'product',
          idExpr: 'e_sel',
        },
      ]);

      expect(clone(page.Aether._liveState['entities.product'])).toEqual({
        id: 'p1',
        name: 'Keyboard',
        price: 99,
        version: 1,
      });
      expect(page.Aether._liveState['entities.product.name']).toBe('Keyboard');
      expect(page.Aether._liveState['entities.product.version']).toBe(1);

      // Switching selectedId re-evaluates idExpr and projects p2.
      page.Aether.state.selectedId = 'p2';
      await page.settle();
      expect(page.Aether._liveState['entities.product.name']).toBe('Mouse');
      expect(page.Aether._liveState['entities.product.price']).toBe(49);

      // Switching to a missing entity projects null and clears dot-keys.
      page.Aether.state.selectedId = 'missing_id';
      await page.settle();
      expect(page.Aether._liveState['entities.product']).toBeNull();
      expect(page.Aether._liveState['entities.product.name']).toBeNull();

      // useEntity returns [readOnlyProxy, updateEntity, removeEntity] and whole-entity remove deletes record.
      page.Aether.state.selectedId = 'p1';
      await page.settle();
      const [prod, updateProd, removeProd] = page.Aether.useEntity(
        'product',
        'p1',
      );
      expect(prod.name).toBe('Keyboard');
      expect(prod.version).toBe(1);
      updateProd({price: 120});
      expect(prod.price).toBe(120);
      expect(prod.version).toBe(2);
      expect(page.Aether._liveState['entities.product.price']).toBe(120);

      removeProd();
      expect(store.getEntity('product', 'p1')).toBeUndefined();
      expect(page.Aether._liveState['entities.product']).toBeNull();
    });
  },
);

describeDom('stateValue dynamic reactivity', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootPage();
  });

  afterEach(() => {
    page.close();
  });

  it('tracks computed stateValue keys, updates when the target key changes, and re-subscribes when the selector changes', async () => {
    const win = page.window as any;
    const doc = win.document as Document;
    win.__ae_expr_manifest = win.__ae_expr_manifest || {};
    let evalCount = 0;
    // The SSR lowering of `stateValue(state.selected_key)`, verbatim
    // (`proto_ast_to_js_body_internal` in client/web/ssr/src/expr.rs).
    win.__ae_expr_manifest['e_dyn_sv'] = function (__ae_state: any) {
      evalCount++;
      const Aether = win.Aether;
      return ((__k: any) => {
        if (__k == null) return null;
        __k = String(__k).replace(/^(?:Aether\.state\.|state\.)/, '');
        if (!__k) return null;
        Aether?._trackStateRead?.(__k);
        if (
          __ae_state != null &&
          Object.prototype.hasOwnProperty.call(Object(__ae_state), __k)
        )
          return __ae_state[__k] ?? null;
        let __o = __ae_state;
        for (const __p of __k.split('.')) {
          if (
            __o == null ||
            !Object.prototype.hasOwnProperty.call(Object(__o), __p)
          )
            return null;
          __o = __o[__p];
        }
        return __o ?? null;
      })(__ae_state.selected_key);
    };

    resetState(page, {
      selected_key: 'speed',
      speed: '1.25x',
      pitch: '0 Hz',
      'player.rate': '1.5x',
    });

    // A text slot as SSR emits it: the slot comment names the static key,
    // the host element the expression.
    const el = doc.createElement('span');
    el.setAttribute('ae-expr', 'e_dyn_sv');
    el.innerHTML =
      '<!--ae-s:sv_label:selected_key-->1.25x<!--/ae-s:sv_label-->';
    doc.getElementById('ae-root')!.appendChild(el);

    page.Aether.init();
    expect(el.textContent).toBe('1.25x');

    // Mutating the dynamically-resolved target key ('speed') updates the DOM.
    page.Aether.state.speed = '2.0x';
    await page.settle();
    expect(el.textContent).toBe('2.0x');

    // Switching the selector key ('selected_key') to 'pitch' updates the DOM and re-subscribes.
    page.Aether.state.selected_key = 'pitch';
    await page.settle();
    expect(el.textContent).toBe('0 Hz');

    // Mutating 'pitch' now updates the DOM.
    page.Aether.state.pitch = '+3 Hz';
    await page.settle();
    expect(el.textContent).toBe('+3 Hz');

    // Mutating the old target key ('speed') no longer triggers re-evaluation of the slot.
    const countBeforeStaleWrite = evalCount;
    page.Aether.state.speed = '3.0x';
    await page.settle();
    expect(evalCount).toBe(countBeforeStaleWrite);
    expect(el.textContent).toBe('+3 Hz');

    // Switching to a flat dotted key ('player.rate') resolves via own-property check and subscribes.
    page.Aether.state.selected_key = 'player.rate';
    await page.settle();
    expect(el.textContent).toBe('1.5x');

    page.Aether.applyStateDelta({
      operations: [{op: 'replace', path: 'player.rate', value: '1.75x'}],
    });
    await page.settle();
    expect(el.textContent).toBe('1.75x');
  });
});

describe('§8 command_key delta operations', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootPage();
  });

  afterEach(() => {
    page.close();
  });

  it('adds, replaces, and removes command_table entries via StateDelta and dispatches them via runCommandsRef', async () => {
    const win = page.window as any;
    win.__ae_expr_manifest = win.__ae_expr_manifest || {};
    win.__ae_expr_manifest['e_command_table'] = () => ({
      static_cmd: 'a_static_cmd',
    });
    // An SSR-compiled handler: a manifest closure.
    win.__ae_expr_manifest['a_static_cmd'] = (
      _state: any,
      _props: any,
      aether: any,
    ) => {
      aether.state.log = 'from_ssr';
    };

    resetState(page, {log: 'init', flag: false, hostOut: ''});

    // Static SSR entry works before any delta.
    win.Aether.runCommandsRef('static_cmd');
    await page.settle();
    expect(page.Aether.state.log).toBe('from_ssr');

    // Add a new command_key entry via StateDelta (proto Command shape).
    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'PATCH_OP_ADD',
          command_key: 'dyn_cmd',
          commands: {
            commands: [
              {
                type: 'COMMAND_TYPE_SET_STATE',
                set_state_params: {
                  key: 'log',
                  value: {string_value: 'from_delta_add'},
                },
              },
              {
                type: 'COMMAND_TYPE_TOGGLE_STATE',
                toggle_state_params: {key: 'flag'},
              },
            ],
          },
        },
      ],
    });

    win.Aether.runCommandsRef('dyn_cmd');
    await page.settle();
    expect(page.Aether.state.log).toBe('from_delta_add');
    expect(page.Aether.state.flag).toBe(true);

    // Replace existing static_cmd via StateDelta, including a host function that returns a StateDelta.
    win.Aether.host.register('test.host.fn', (call: any) => ({
      operations: [
        {
          op: 'replace',
          state_path: 'hostOut',
          value: `${call.instanceId}:${call.payloadType}`,
        },
      ],
    }));

    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'replace',
          command_key: 'static_cmd',
          commands: {
            commands: [
              {
                type: 'COMMAND_TYPE_SET_STATE',
                set_state_params: {
                  key: 'log',
                  value: {string_value: 'from_delta_replace'},
                },
              },
              {
                type: 'COMMAND_TYPE_INVOKE_HOST_FUNCTION',
                invoke_host_function_params: {
                  function_id: 'test.host.fn',
                  instance_id: 'inst_1',
                  payload_type: 'yt.TestEndpoint',
                },
              },
            ],
          },
        },
      ],
    });

    win.Aether.runCommandsRef('static_cmd');
    await page.settle();
    expect(page.Aether.state.log).toBe('from_delta_replace');
    expect(page.Aether.state.hostOut).toBe('inst_1:yt.TestEndpoint');

    // Remove static_cmd via PATCH_OP_REMOVE; subsequent runCommandsRef must skip it (even though SSR manifest had it).
    page.Aether.state.log = 'before_remove';
    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'PATCH_OP_REMOVE',
          command_key: 'static_cmd',
        },
      ],
    });

    win.Aether.runCommandsRef('static_cmd');
    await page.settle();
    expect(page.Aether.state.log).toBe('before_remove');
  });

  it('runs host functions called as Aether.host(id, args)', async () => {
    const win = page.window as any;
    resetState(page, {hostOut: ''});
    const wasTrusted = win.Aether.isCurrentRouteTrusted;
    const prevMcpApp = win.Aether.mcpApp;
    try {
      win.Aether.isCurrentRouteTrusted = () => true;
      win.Aether.host.register('test.host.direct', (call: any) => ({
        operations: [
          {op: 'replace', state_path: 'hostOut', value: `n=${call.args.n}`},
        ],
      }));
      win.Aether.host.register('test.host.async', async (call: any) => ({
        doubled: Number(call.args.n) * 2,
      }));
      win.Aether.host.register('test.host.null', async () => null);
      win.Aether.host.register('test.host.throw', () => {
        throw new Error('sync boom');
      });
      win.Aether.host.register('test.host.reject', async () => {
        throw new Error('async boom');
      });
      win.Aether.host.register(
        'test.host.public',
        async (call: any) => `ok:${call.args.v}`,
        {allowUntrusted: true},
      );
      win.Aether.host.register(
        'aether.reserved',
        async () => 'should-not-run',
        {allowUntrusted: true},
      );
      win.Aether.host.register(
        'callTool',
        async () => ({tool: 'ran'}),
        {allowUntrusted: true},
      );

      // Unregistered resolves to undefined (no unhandled rejection).
      expect(await win.Aether.host('test.host.missing')).toBeUndefined();

      // StateDelta is applied before the returned Promise resolves.
      await win.Aether.host('test.host.direct', {n: 7});
      expect(page.Aether.state.hostOut).toBe('n=7');

      // Async return values resolve; null normalizes to undefined.
      expect(await win.Aether.host('test.host.async', {n: 21})).toEqual({
        doubled: 42,
      });
      expect(await win.Aether.host('test.host.null')).toBeUndefined();

      const expectRejected = async (
        p: Promise<unknown>,
        pattern: RegExp | string,
        name?: string,
      ) => {
        try {
          await p;
          fail(`expected promise to reject matching ${pattern}`);
        } catch (err: any) {
          if (name !== undefined) expect(err.name).toBe(name);
          if (typeof pattern === 'string') {
            expect(String(err.message)).toBe(pattern);
          } else {
            expect(String(err.message)).toMatch(pattern);
          }
        }
      };

      // Thrown or rejected handlers reject the Promise.
      await expectRejected(win.Aether.host('test.host.throw'), 'sync boom');
      await expectRejected(win.Aether.host('test.host.reject'), 'async boom');

      // Empty or >256-byte IDs and uncoercible IDs reject (never throw synchronously).
      await expectRejected(win.Aether.host(''), /empty/);
      await expectRejected(
        win.Aether.host(Object.create(null)),
        /convert|primitive/i,
      );
      await expectRejected(win.Aether.host('a'.repeat(257)), /256/);
      await expectRejected(
        win.Aether.host('\u{1F600}'.repeat(70)),
        /256/,
      );

      // Trusted-only by default; allowUntrusted works; aether.* blocked when untrusted.
      win.Aether.isCurrentRouteTrusted = () => false;
      await expectRejected(
        win.Aether.host('test.host.direct', {n: 8}),
        /SecurityError/,
        'SecurityError',
      );
      expect(page.Aether.state.hostOut).toBe('n=7');
      expect(await win.Aether.host('test.host.public', {v: 'hi'})).toBe('ok:hi');
      await expectRejected(
        win.Aether.host('aether.reserved'),
        /SecurityError/,
        'SecurityError',
      );

      // Declarative host.invoke stays fire-and-forget on denial/missing.
      expect(
        win.Aether.host.invoke({
          functionId: 'test.host.direct',
          instanceId: '',
          args: {n: 9},
          payload: '',
          payloadType: '',
        }),
      ).toBeUndefined();

      // MCP App guest blocks non-callTool host functions even when allowUntrusted.
      win.Aether.mcpApp = {isActive: true};
      await expectRejected(
        win.Aether.host('test.host.public', {v: 'x'}),
        /SecurityError/,
        'SecurityError',
      );
      expect(await win.Aether.host('callTool', {name: 'ping'})).toEqual({
        tool: 'ran',
      });
    } finally {
      for (const id of [
        'test.host.direct',
        'test.host.async',
        'test.host.null',
        'test.host.throw',
        'test.host.reject',
        'test.host.public',
        'aether.reserved',
        'callTool',
      ]) {
        win.Aether.host.unregister(id);
      }
      win.Aether.isCurrentRouteTrusted = wasTrusted;
      win.Aether.mcpApp = prevMcpApp;
    }
  });

  it('sets the document title from a trusted route only', async () => {
    const win = page.window as any;
    const doc = win.document as Document;
    const wasTrusted = win.Aether.isCurrentRouteTrusted;
    const wasTitle = doc.title;
    const titleCommand = (key: string, title: string) => ({
      op: 'add',
      command_key: key,
      commands: {
        commands: [
          {
            type: 'COMMAND_TYPE_SET_METADATA',
            set_metadata_params: {title},
          },
        ],
      },
    });
    try {
      win.Aether.isCurrentRouteTrusted = () => true;
      page.Aether.applyStateDelta({
        operations: [
          titleCommand('title_trusted', 'Checkout'),
          titleCommand('title_untrusted', 'Spoofed'),
        ],
      });
      win.Aether.runCommandsRef('title_trusted');
      await page.settle();
      expect(doc.title).toBe('Checkout');

      win.Aether.isCurrentRouteTrusted = () => false;
      win.Aether.runCommandsRef('title_untrusted');
      await page.settle();
      expect(doc.title).toBe('Checkout');
    } finally {
      win.Aether.isCurrentRouteTrusted = wasTrusted;
      doc.title = wasTitle;
    }
  });

  it('rejects command_key delta operations on untrusted routes', async () => {
    const win = page.window as any;
    resetState(page, {pwned: false});
    win.Aether.isCurrentRouteTrusted = () => false;

    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'add',
          command_key: 'untrusted_cmd',
          commands: {
            commands: [
              {
                type: 'COMMAND_TYPE_SET_STATE',
                set_state_params: {
                  key: 'pwned',
                  value: {bool_value: true},
                },
              },
            ],
          },
        },
      ],
    });

    win.Aether.runCommandsRef('untrusted_cmd');
    await page.settle();
    expect(page.Aether.state.pwned).toBe(false);
  });

  it('rejects untrusted replacement and removal of an existing SSR entry', async () => {
    const win = page.window as any;
    win.__ae_expr_manifest = win.__ae_expr_manifest || {};
    win.__ae_expr_manifest['e_command_table'] = () => ({ssr: 'a_ssr'});
    // An SSR-compiled handler: a manifest closure.
    win.__ae_expr_manifest['a_ssr'] = (
      _state: any,
      _props: any,
      aether: any,
    ) => {
      aether.state.log = 'ssr';
    };
    resetState(page, {log: 'init'});
    win.Aether.isCurrentRouteTrusted = () => false;

    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'replace',
          command_key: 'ssr',
          commands: {
            commands: [
              {set_state_params: {key: 'log', value: {string_value: 'pwned'}}},
            ],
          },
        },
        {op: 'remove', command_key: 'ssr'},
      ],
    });
    // A caller cannot widen trust through the public options.
    page.Aether.applyStateDelta(
      {operations: [{op: 2, command_key: 'ssr'}]},
      {isTrusted: true},
    );

    win.Aether.runCommandsRef('ssr');
    await page.settle();
    expect(page.Aether.state.log).toBe('ssr');
  });

  it('runs proto-JSON commands whose params carry action/command/type fields', async () => {
    const win = page.window as any;
    resetState(page, {log: 'init', list: null});
    const invalidated: string[] = [];
    win.Aether.invalidateResources = (p: string) => invalidated.push(p);

    page.Aether.applyStateDelta({
      operations: [
        {
          op: 1,
          command_key: 'mixed',
          commands: {
            commands: [
              {
                type: 'COMMAND_TYPE_INVALIDATE_RESOURCES',
                invalidate_resources_params: {tag_pattern: 'feed:*'},
              },
              {
                type: 'COMMAND_TYPE_SET_STATE',
                set_state_params: {
                  key: 'list',
                  value: {
                    list_value: {
                      items: [{string_value: 'a'}, {int_value: '2'}],
                    },
                  },
                },
              },
              {
                type: 'COMMAND_TYPE_DELAYED',
                delayed_command_params: {
                  delay_ms: 0,
                  command: {
                    set_state_params: {
                      key: 'log',
                      value: {string_value: 'delayed'},
                    },
                  },
                },
              },
            ],
          },
        },
      ],
    });

    win.Aether.runCommandsRef('mixed');
    await page.settle();
    await new Promise((r) => win.setTimeout(r, 20));
    await page.settle();
    expect(invalidated).toEqual(['feed:*']);
    expect(page.Aether.state.list).toEqual(['a', 2]);
    expect(page.Aether.state.log).toBe('delayed');
  });

  it('never deletes a key for a value_expr AST it cannot evaluate', async () => {
    const win = page.window as any;
    resetState(page, {count: 3});
    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'replace',
          command_key: 'inc',
          commands: {
            commands: [
              {
                set_state_params: {
                  key: 'count',
                  value_expr: {identExpr: {name: 'count'}},
                },
              },
            ],
          },
        },
      ],
    });
    win.Aether.runCommandsRef('inc');
    await page.settle();
    expect(page.Aether.state.count).toBe(3);
  });

  it('keeps only the fixed-value commands of a server-sent entry, as the core does', async () => {
    const win = page.window as any;
    resetState(page, {a: 'init', b: 'init', c: 'init'});
    const write = (key: string, value: string) => ({
      set_state_params: {key, value: {string_value: value}},
    });
    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'replace',
          command_key: 'mixed',
          commands: {
            commands: [
              write('a', 'fixed'),
              // A nested expression drops the whole batch.
              {
                batch_params: {
                  commands: [
                    write('b', 'batched'),
                    {
                      set_state_params: {
                        key: 'b',
                        value_expr: {identExpr: {name: 'a'}},
                      },
                    },
                  ],
                },
              },
              // LET / FOR_EACH only bind expressions.
              {let_params: {commands: [write('c', 'let')]}},
              {
                forEachParams: {
                  itemBinding: 'x',
                  commands: [write('c', 'loop')],
                },
              },
              // A host call with an argument expression.
              {
                invoke_host_function_params: {
                  function_id: 'app.open',
                  args: {id: {identExpr: {name: 'row.id'}}},
                },
              },
            ],
          },
        },
      ],
    });
    win.Aether.runCommandsRef('mixed');
    await page.settle();
    expect(page.Aether.state.a).toBe('fixed');
    expect(page.Aether.state.b).toBe('init');
    expect(page.Aether.state.c).toBe('init');
  });

  it('runs override and SSR entries in commands_ref order, and drops overrides on clear', async () => {
    const win = page.window as any;
    win.__ae_expr_manifest = win.__ae_expr_manifest || {};
    win.__ae_expr_manifest['e_command_table'] = () => ({ssr: 'a_ssr_log'});
    // An SSR-compiled handler: a manifest closure.
    win.__ae_expr_manifest['a_ssr_log'] = (
      _state: any,
      _props: any,
      aether: any,
    ) => {
      aether.state.log = 'ssr';
    };
    resetState(page, {log: 'init'});
    page.Aether.applyStateDelta({
      operations: [
        {
          op: 'add',
          command_key: 'dyn',
          commands: {
            commands: [
              {set_state_params: {key: 'log', value: {string_value: 'dyn'}}},
            ],
          },
        },
      ],
    });

    // `dyn` then `ssr`: the SSR write lands last.
    win.Aether.runCommandsRef(['dyn', 'ssr']);
    await page.settle();
    expect(page.Aether.state.log).toBe('ssr');
    // `ssr` then `dyn`: the override write lands last.
    win.Aether.runCommandsRef(['ssr', 'dyn']);
    await page.settle();
    expect(page.Aether.state.log).toBe('dyn');

    // Navigation clears delta-installed entries (spa.ts).
    win.Aether.clearCommandTableOverrides();
    page.Aether.state.log = 'cleared';
    win.Aether.runCommandsRef('dyn');
    await page.settle();
    expect(page.Aether.state.log).toBe('cleared');
  });

  describe('Milestone 2 carry-overs: bound-text styled runs & nested ae-click (R2 & R4)', () => {
    it('re-renders ae-runs on bound text updates with clamping and outward surrogate snap', async () => {
      const win = page.window as any;
      const runsSpec = JSON.stringify([
        // Splits "😀" (UTF-16 0..2) at low surrogate index 1 -> snaps outward to [0, 2).
        {s: 1, l: 1, t: 'span', st: 'font-weight:700'},
        // Length 0 -> runs to end of current text from UTF-16 index 3.
        {
          s: 3,
          l: 0,
          t: 'span',
          st: 'font-style:italic',
          a: {'ae-click': 'a_run_tap'},
        },
        // Out-of-bounds run when text shrinks -> skipped cleanly.
        {s: 20, l: 5, t: 'span', st: 'text-decoration:underline'},
      ]);
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['a_run_tap'] = (
        _s: unknown,
        _p: unknown,
        aether: {state: Record<string, unknown>},
      ) => {
        aether.state.clicked = 'inner_run';
      };
      win.__ae_expr_manifest['a_node_tap'] = (
        _s: unknown,
        _p: unknown,
        aether: {state: Record<string, unknown>},
      ) => {
        aether.state.clicked = 'outer_node';
      };

      const host = page.document.createElement('span');
      host.id = 'bound_runs_node';
      host.setAttribute('ae-runs', runsSpec);
      host.setAttribute('ae-click', 'a_node_tap');
      host.innerHTML =
        '<!--ae-s:bound_runs_node:headline--><!--/ae-s:bound_runs_node-->';
      page.document.getElementById('ae-root')!.appendChild(host);

      resetState(page, {headline: '😀 World', clicked: 'none'});
      page.Aether.init();
      await page.settle();

      expect(host.textContent).toBe('😀 World');
      const spans = host.querySelectorAll('span');
      expect(spans.length).toBe(2);
      expect(spans[0].textContent).toBe('😀');
      expect(spans[0].getAttribute('style')).toContain('font-weight:700');
      expect(spans[1].textContent).toBe('World');
      expect(spans[1].getAttribute('style')).toContain('font-style:italic');
      expect(spans[1].getAttribute('ae-click')).toBe('a_run_tap');

      // R4: clicking the inner run with ae-click invokes ONLY the run's action, not the parent node's.
      spans[1].dispatchEvent(new win.MouseEvent('click', {bubbles: true}));
      await page.settle();
      expect(page.Aether.state.clicked).toBe('inner_run');

      // Clicking a sibling span without ae-click bubbles to the enclosing TEXT node's ae-click.
      spans[0].dispatchEvent(new win.MouseEvent('click', {bubbles: true}));
      await page.settle();
      expect(page.Aether.state.clicked).toBe('outer_node');

      // Shrinking bound text clamps out-of-range runs without throwing.
      page.Aether.state.headline = '😀';
      await page.settle();
      const shortSpans = host.querySelectorAll('span');
      expect(shortSpans.length).toBe(1);
      expect(shortSpans[0].textContent).toBe('😀');

      host.remove();
    });

    it('renders inline images and keeps run bindings (`run.<id>.<field>`) across re-renders', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const manifest = (win.__ae_expr_manifest ??= {});
      manifest['e_run_color'] = (s: Record<string, unknown>) => s.accent;
      manifest['e_run_url'] = (s: Record<string, unknown>) => s.avatar;
      const runsSpec = JSON.stringify([
        {
          s: 0,
          l: 1,
          t: 'span',
          i: {
            u: 'https://example.com/a.png',
            w: 16,
            h: 12,
            v: 'middle',
            alt: 'A',
          },
          r: '1',
        },
        {s: 2, l: 0, t: 'span', st: 'font-weight:700', r: '2'},
      ]);
      const root = page.document.getElementById('ae-root')!;
      const host = page.document.createElement('span');
      host.id = 'bound_run_bindings';
      host.setAttribute('ae-runs', runsSpec);
      host.innerHTML =
        '<!--ae-s:bound_run_bindings:title--><!--/ae-s:bound_run_bindings-->';
      root.appendChild(
        page.document.createComment(
          'ae-attr:bound_run_bindings:accent:run.2.color:e_run_color',
        ),
      );
      root.appendChild(
        page.document.createComment(
          'ae-attr:bound_run_bindings:avatar:run.1.attachmentUrl:e_run_url',
        ),
      );
      root.appendChild(host);

      resetState(page, {
        title: '\uFFFC hi',
        accent: '#ff0000',
        avatar: 'https://example.com/a.png',
      });
      page.Aether.init();
      await page.settle();

      const img = host.querySelector('img')!;
      expect(img).not.toBeNull();
      expect(img.getAttribute('src')).toBe('https://example.com/a.png');
      expect(img.getAttribute('width')).toBe('16');
      expect(img.style.verticalAlign).toBe('middle');
      expect(img.alt).toBe('A');
      expect(img.parentElement!.getAttribute('data-ae-run')).toBe('1');
      expect(host.textContent).toBe(' hi');

      page.Aether.state.accent = '#00ff00';
      page.Aether.state.avatar = 'javascript:alert(1)';
      await page.settle();
      const run = host.querySelector('[data-ae-run="2"]') as HTMLElement;
      expect(run.textContent).toBe('hi');
      expect(run.style.color).toBe('rgb(0, 255, 0)');
      expect(run.getAttribute('style')).toContain('font-weight');
      expect(host.querySelector('img')!.getAttribute('src')).toBe(
        'about:invalid#zAetherz',
      );

      // A text update re-renders the runs with the bindings' latest values.
      page.Aether.state.title = '\uFFFC there';
      await page.settle();
      const rerun = host.querySelector('[data-ae-run="2"]') as HTMLElement;
      expect(rerun.textContent).toBe('there');
      expect(rerun.style.color).toBe('rgb(0, 255, 0)');
      expect(host.querySelector('img')!.getAttribute('src')).toBe(
        'about:invalid#zAetherz',
      );

      // An unset colour inherits again.
      page.Aether.state.accent = null;
      await page.settle();
      expect(
        (host.querySelector('[data-ae-run="2"]') as HTMLElement).style.color,
      ).toBe('');
      host.remove();
    });
  });

  describe('§17.4-17.5 declarative unmount exit retention and re-show cancellation', () => {
    it('retains an exiting node with suppressed hit-testing/a11y and dispatches onTransitionComplete(phase="unmount") when finished', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const phases: string[] = [];
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_show_box'] = (s: Record<string, unknown>) =>
        s.showBox !== false;
      win.__ae_expr_manifest['a_tx_done'] = (
        _s: Record<string, unknown>,
        p: {$event?: {phase?: unknown}},
      ) => {
        phases.push(String(p?.$event?.phase ?? ''));
      };

      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<!--ae-attr:unm_box:showBox:visibleKey:e_show_box-->' +
          '<div id="unm_box" ae-id="unm_box" ' +
          'ae-tx=\'[{"p":"opacity","d":25,"c":"linear","unm":1,"to":0},{"p":"ty","d":25,"c":"linear","unm":1,"to":16}]\' ' +
          'ae-tx-complete="a_tx_done">Toast</div>',
      );
      const box = page.document.getElementById('unm_box') as HTMLElement;

      resetState(page, {showBox: true});
      page.Aether.init();
      await page.settle();
      expect(box.style.display).toBe('');

      // Hide the node: exit retention keeps display !== 'none' while animating to exit_to.
      page.Aether.state.showBox = false;
      await page.settle();
      expect(box.style.display).toBe('');
      expect(box.style.pointerEvents).toBe('none');
      expect(box.getAttribute('aria-hidden')).toBe('true');
      expect(box.hasAttribute('inert')).toBe(true);
      expect(box.style.opacity).toBe('0');
      expect(box.style.transform).toBe('translate(0px, 16px) scale(1, 1)');
      expect(phases).toEqual([]);

      // Wait for the 25ms exit batch to settle.
      await new Promise((r) => win.setTimeout(r, 45));
      await page.settle();
      expect(box.style.display).toBe('none');
      expect(box.style.pointerEvents).toBe('');
      expect(box.getAttribute('aria-hidden')).toBeNull();
      expect(box.hasAttribute('inert')).toBe(false);
      expect(box.style.opacity).toBe('');
      expect(box.style.transform).toBe('');
      expect(phases).toEqual(['unmount']);

      box.remove();
    });

    it('cancels exit retention and suppresses unmount completion when re-shown mid-exit', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const phases: string[] = [];
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_show_cancel'] = (s: Record<string, unknown>) =>
        s.showCancel !== false;
      win.__ae_expr_manifest['a_tx_cancel_done'] = (
        _s: Record<string, unknown>,
        p: {$event?: {phase?: unknown}},
      ) => {
        phases.push(String(p?.$event?.phase ?? ''));
      };

      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<!--ae-attr:unm_cancel:showCancel:visibleKey:e_show_cancel-->' +
          '<div id="unm_cancel" ae-id="unm_cancel" ' +
          'ae-tx=\'[{"p":"opacity","d":50,"c":"linear","unm":1,"to":0}]\' ' +
          'ae-tx-complete="a_tx_cancel_done">Banner</div>',
      );
      const box = page.document.getElementById('unm_cancel') as HTMLElement;

      resetState(page, {showCancel: true});
      page.Aether.init();
      await page.settle();

      // Start exiting.
      page.Aether.state.showCancel = false;
      await page.settle();
      expect(box.style.display).toBe('');
      expect(box.getAttribute('aria-hidden')).toBe('true');
      expect(box.style.opacity).toBe('0');

      // Re-show mid-exit before 50ms elapses.
      await new Promise((r) => win.setTimeout(r, 10));
      page.Aether.state.showCancel = true;
      await page.settle();
      expect(box.style.display).toBe('');
      expect(box.style.pointerEvents).toBe('');
      expect(box.getAttribute('aria-hidden')).toBeNull();
      expect(box.hasAttribute('inert')).toBe(false);
      expect(box.style.opacity).toBe('');

      // Wait past the original 50ms exit timer: must remain visible and never fire unmount.
      await new Promise((r) => win.setTimeout(r, 65));
      await page.settle();
      expect(box.style.display).toBe('');
      expect(phases).toEqual([]);

      box.remove();
    });
  });

  describe('§17.7 declarative layout-bounds transitions (BOUNDS_X/Y/WIDTH/HEIGHT)', () => {
    it('animates bw/bh on mount, change, and unmount with overflow clipping and dispatches onTransitionComplete', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const phases: string[] = [];
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_show_bounds'] = (s: Record<string, unknown>) =>
        s.showBounds !== false;
      win.__ae_expr_manifest['e_w_bounds'] = (s: Record<string, unknown>) =>
        `${String(s.w ?? 200)}px`;
      win.__ae_expr_manifest['e_h_bounds'] = (s: Record<string, unknown>) =>
        `${String(s.h ?? 80)}px`;
      win.__ae_expr_manifest['a_bounds_done'] = (
        _s: Record<string, unknown>,
        p: {$event?: {phase?: unknown}},
      ) => {
        phases.push(String(p?.$event?.phase ?? ''));
      };

      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<!--ae-attr:bounds_box:showBounds:visibleKey:e_show_bounds-->' +
          '<!--ae-attr:bounds_box:w:style.width:e_w_bounds-->' +
          '<!--ae-attr:bounds_box:h:style.height:e_h_bounds-->' +
          '<div id="bounds_box" ae-id="bounds_box" class="keep ae-txb-hold1" style="width: 200px; height: 80px;" ' +
          'ae-tx=\'[{"p":"bw","d":25,"c":"linear","chg":1,"mnt":1,"from":40,"unm":1,"to":0},' +
          '{"p":"bh","d":25,"c":"linear","chg":1,"mnt":1,"from":20,"unm":1,"to":0}]\' ' +
          'ae-tx-complete="a_bounds_done"><span>Content</span></div>',
      );
      const box = page.document.getElementById('bounds_box') as HTMLElement;

      resetState(page, {showBounds: true, w: 200, h: 80});
      page.Aether.init();
      await page.settle();

      // 1. Mount transition starts with overflow: hidden and width/height transition, after
      // dropping the SSR hold class (and nothing else).
      expect(box.classList.contains('ae-txb-hold1')).toBeFalse();
      expect(box.classList.contains('keep')).toBeTrue();
      expect(box.style.overflow).toBe('hidden');
      expect(box.style.transition).toContain('width 25ms linear 0ms');
      expect(box.style.transition).toContain('height 25ms linear 0ms');
      expect(box.style.width).toBe('200px');
      expect(box.style.height).toBe('80px');

      await new Promise((r) => win.setTimeout(r, 40));
      await page.settle();
      expect(box.style.overflow).toBe('');
      expect(phases).toEqual(['mount']);

      // 2. Change transition when state updates width/height from 200x80 -> 320x140.
      page.Aether.state.w = 320;
      page.Aether.state.h = 140;
      await page.settle();
      expect(box.style.overflow).toBe('hidden');
      expect(box.style.transition).toContain('width 25ms linear 0ms');
      expect(box.style.width).toBe('320px');
      expect(box.style.height).toBe('140px');

      await new Promise((r) => win.setTimeout(r, 40));
      await page.settle();
      expect(box.style.overflow).toBe('');
      expect(box.style.width).toBe('320px');
      expect(box.style.height).toBe('140px');
      expect(phases).toEqual(['mount', 'change']);

      // 3. Unmount transition retains the node while collapsing width/height to 0.
      page.Aether.state.showBounds = false;
      await page.settle();
      expect(box.style.display).toBe('');
      expect(box.style.overflow).toBe('hidden');
      expect(box.style.width).toBe('0px');
      expect(box.style.height).toBe('0px');

      await new Promise((r) => win.setTimeout(r, 40));
      await page.settle();
      expect(box.style.display).toBe('none');
      expect(box.style.overflow).toBe('');
      expect(phases).toEqual(['mount', 'change', 'unmount']);

      box.remove();
    });

    it('animates bx/by on change and unmount via FLIP translation and dispatches onTransitionComplete', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const phases: string[] = [];
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_show_xy'] = (s: Record<string, unknown>) =>
        s.showXY !== false;
      win.__ae_expr_manifest['e_x_xy'] = (s: Record<string, unknown>) =>
        `${String(s.x ?? 20)}px`;
      win.__ae_expr_manifest['e_y_xy'] = (s: Record<string, unknown>) =>
        `${String(s.y ?? 30)}px`;
      win.__ae_expr_manifest['a_xy_done'] = (
        _s: Record<string, unknown>,
        p: {$event?: {phase?: unknown}},
      ) => {
        phases.push(String(p?.$event?.phase ?? ''));
      };

      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<!--ae-attr:xy_box:showXY:visibleKey:e_show_xy-->' +
          '<!--ae-attr:xy_box:x:style.left:e_x_xy-->' +
          '<!--ae-attr:xy_box:y:style.top:e_y_xy-->' +
          '<div id="xy_box" ae-id="xy_box" style="position: absolute; left: 20px; top: 30px;" ' +
          'ae-tx=\'[{"p":"bx","d":25,"c":"linear","chg":1,"unm":1,"to":0},' +
          '{"p":"by","d":25,"c":"linear","chg":1,"unm":1,"to":0}]\' ' +
          'ae-tx-complete="a_xy_done">Chip</div>',
      );
      const box = page.document.getElementById('xy_box') as HTMLElement;

      resetState(page, {showXY: true, x: 20, y: 30});
      page.Aether.init();
      await page.settle();
      expect(phases).toEqual([]);

      // Move from (20, 30) to (100, 90): starts a transform transition and settles with phase='change'.
      page.Aether.state.x = 100;
      page.Aether.state.y = 90;
      await page.settle();
      expect(box.style.transition).toContain('transform 25ms linear 0ms');

      await new Promise((r) => win.setTimeout(r, 40));
      await page.settle();
      expect(box.style.transition).toBe('');
      expect(phases).toEqual(['change']);

      // Unmount from (100, 90) to (0, 0): translates by (-100px, -90px) while exiting.
      page.Aether.state.showXY = false;
      await page.settle();
      expect(box.style.display).toBe('');
      expect(box.style.transform).toBe('translate(-100px, -90px) scale(1, 1)');

      await new Promise((r) => win.setTimeout(r, 40));
      await page.settle();
      expect(box.style.display).toBe('none');
      expect(phases).toEqual(['change', 'unmount']);

      box.remove();
    });

    it('measures bx/by from the parent content box (inside its border and padding)', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_show_origin'] = (s: Record<string, unknown>) =>
        s.showOrigin !== false;
      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<div id="origin_parent" style="padding-left: 10px; padding-top: 4px; ' +
          'border-left: 2px solid; border-top: 1px solid;">' +
          '<!--ae-attr:origin_box:showOrigin:visibleKey:e_show_origin-->' +
          '<div id="origin_box" ae-id="origin_box" ' +
          'ae-tx=\'[{"p":"bx","d":25,"c":"linear","unm":1,"to":0},' +
          '{"p":"by","d":25,"c":"linear","unm":1,"to":0}]\'>Chip</div></div>',
      );
      const parent = page.document.getElementById(
        'origin_parent',
      ) as HTMLElement;
      const box = page.document.getElementById('origin_box') as HTMLElement;
      const rect = (left: number, top: number) =>
        ({
          left,
          top,
          right: left + 50,
          bottom: top + 20,
          width: 50,
          height: 20,
          x: left,
          y: top,
        }) as DOMRect;
      parent.getBoundingClientRect = () => rect(100, 200);
      // The box sits 30px right of and 15px below the parent's border edge.
      box.getBoundingClientRect = () => rect(130, 215);
      try {
        resetState(page, {showOrigin: true});
        page.Aether.init();
        await page.settle();

        // Exiting to (0, 0) from content-box position (30 - 2 - 10, 15 - 1 - 4) = (18, 10).
        page.Aether.state.showOrigin = false;
        await page.settle();
        expect(box.style.transform).toBe('translate(-18px, -10px) scale(1, 1)');
      } finally {
        parent.remove();
      }
    });

    it('animates a root-origin bx when an ancestor moves, and a parent-origin bx does not', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const phases: string[] = [];
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_holder_left'] = (s: Record<string, unknown>) =>
        `${String(s.holderLeft ?? 20)}px`;
      win.__ae_expr_manifest['a_root_done'] = (
        _s: Record<string, unknown>,
        p: {$event?: {phase?: unknown}},
      ) => {
        phases.push(String(p?.$event?.phase ?? ''));
      };
      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<!--ae-attr:holder:holderLeft:style.left:e_holder_left-->' +
          '<div id="holder" ae-id="holder" style="position: absolute; left: 20px; top: 0px;">' +
          '<div id="root_child" ae-tx=\'[{"p":"bx","d":25,"c":"linear","chg":1,"o":1}]\' ' +
          'ae-tx-complete="a_root_done">Root</div>' +
          '<div id="parent_child" ae-tx=\'[{"p":"bx","d":25,"c":"linear","chg":1}]\'>Parent</div>' +
          '</div>',
      );
      const holder = page.document.getElementById('holder') as HTMLElement;
      const rootChild = page.document.getElementById(
        'root_child',
      ) as HTMLElement;
      const parentChild = page.document.getElementById(
        'parent_child',
      ) as HTMLElement;
      const rect = (left: number) =>
        ({
          left,
          top: 0,
          right: left + 50,
          bottom: 20,
          width: 50,
          height: 20,
          x: left,
          y: 0,
        }) as DOMRect;
      // Layout stand-in: the children sit 10px inside the holder, wherever it is.
      const holderLeft = () =>
        Number((holder.style.left || '0').replace('px', ''));
      holder.getBoundingClientRect = () => rect(holderLeft());
      rootChild.getBoundingClientRect = () => rect(holderLeft() + 10);
      parentChild.getBoundingClientRect = () => rect(holderLeft() + 10);
      try {
        resetState(page, {holderLeft: 20});
        page.Aether.init();
        await page.settle();

        page.Aether.state.holderLeft = 100;
        await page.settle();
        // The root-origin child starts 80px back (its old root position) and glides.
        expect(rootChild.style.transition).toContain(
          'transform 25ms linear 0ms',
        );
        // The parent-origin child did not move within its parent.
        expect(parentChild.style.transition).toBe('');

        await new Promise((r) => win.setTimeout(r, 40));
        await page.settle();
        expect(rootChild.style.transition).toBe('');
        expect(phases).toEqual(['change']);
      } finally {
        holder.remove();
      }
    });

    it('runs bw/bh change transitions with 0ms durations under reduced motion and still dispatches', async () => {
      const win = page.window as Window & {
        __ae_expr_manifest?: Record<string, unknown>;
      };
      const phases: string[] = [];
      const originalMatchMedia = win.matchMedia;
      (win as unknown as {matchMedia: unknown}).matchMedia = (q: string) => ({
        matches: q.includes('prefers-reduced-motion'),
        media: q,
      });
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest['e_w_rm'] = (s: Record<string, unknown>) =>
        `${String(s.rmW ?? 100)}px`;
      win.__ae_expr_manifest['a_rm_done'] = (
        _s: Record<string, unknown>,
        p: {$event?: {phase?: unknown}},
      ) => {
        phases.push(String(p?.$event?.phase ?? ''));
      };

      const root = page.document.getElementById('ae-root')!;
      root.insertAdjacentHTML(
        'beforeend',
        '<!--ae-attr:rm_box:rmW:style.width:e_w_rm-->' +
          '<div id="rm_box" ae-id="rm_box" style="width: 100px; height: 40px;" ' +
          'ae-tx=\'[{"p":"bw","d":400,"dl":50,"c":"linear","chg":1}]\' ' +
          'ae-tx-complete="a_rm_done"><span>Content</span></div>',
      );
      const box = page.document.getElementById('rm_box') as HTMLElement;
      try {
        resetState(page, {rmW: 100});
        page.Aether.init();
        await page.settle();

        // The 0ms batch settles within the update, so the written inline styles are
        // read back from the mutation records.
        const styles: string[] = [];
        const observer = new (
          win as unknown as {
            MutationObserver: typeof MutationObserver;
          }
        ).MutationObserver((records) => {
          for (const r of records) styles.push(r.oldValue ?? '');
        });
        observer.observe(box, {attributes: true, attributeOldValue: true});
        page.Aether.state.rmW = 180;
        await page.settle();
        await new Promise((r) => win.setTimeout(r, 20));
        await page.settle();
        observer.disconnect();
        styles.push(box.getAttribute('style') ?? '');
        expect(
          styles.some((s) => s.includes('width 0ms linear 0ms')),
        ).toBeTrue();
        expect(styles.some((s) => s.includes('400ms'))).toBeFalse();
        expect(box.style.width).toBe('180px');
        expect(box.style.overflow).toBe('');
        expect(phases).toEqual(['change']);
      } finally {
        (win as unknown as {matchMedia: unknown}).matchMedia =
          originalMatchMedia;
        box.remove();
      }
    });

    it('synchronizes sys.os with documentElement[data-os], sessionStorage, and useMedia("(os: ...)")', async () => {
      const docEl = page.document.documentElement;
      const prevDataOs = docEl.getAttribute('data-os');
      try {
        page.Aether.applyStateUpdate({'sys.os': 'macos'});
        await page.settle();
        expect(docEl.getAttribute('data-os')).toBe('macos');
        expect(page.Aether.sys.os).toBe('macos');
        expect(page.Aether._liveState['sys.os']).toBe('macos');
        expect(page.window.sessionStorage.getItem('aether_os_override')).toBe(
          'macos',
        );
        expect(page.Aether.useMedia('(os: macos)')).toBeTrue();
        expect(page.Aether.useMedia('(os: ios)')).toBeFalse();

        page.Aether.applyStateUpdate({'sys.os': 'ios'});
        await page.settle();
        expect(docEl.getAttribute('data-os')).toBe('ios');
        expect(page.Aether.sys.os).toBe('ios');
        expect(page.Aether.useMedia('(os: ios)')).toBeTrue();
        expect(page.Aether.useMedia('(os: macos)')).toBeFalse();

        page.Aether.applyStateUpdate({'sys.os': 'auto'});
        await page.settle();
        expect(
          page.window.sessionStorage.getItem('aether_os_override'),
        ).toBeNull();
      } finally {
        if (prevDataOs) {
          docEl.setAttribute('data-os', prevDataOs);
        } else {
          docEl.removeAttribute('data-os');
        }
      }
    });

    it('never nests state proxies across repeated read-modify-write cycles (AG-017/AG-019)', async () => {
      interface ThreadRow {
        id: string;
        subject: string;
        selected: boolean;
        labels: string[];
        meta: {unread: boolean};
      }
      interface ProxyMarked {
        __isProxy?: boolean;
      }
      const initialThreads: ThreadRow[] = Array.from({length: 50}, (_, i) => ({
        id: `t_${i}`,
        subject: `Subject ${i}`,
        selected: false,
        labels: ['inbox', `l_${i % 3}`],
        meta: {unread: i % 2 === 0},
      }));
      resetState(page, {threads: initialThreads, selectedThreadIds: []});

      // Repeated reads of the same object/array reuse a single proxy.
      expect(page.Aether.state.threads).toBe(page.Aether.state.threads);
      expect(page.Aether.state.threads[0]).toBe(page.Aether.state.threads[0]);

      // Simulate selecting individual rows and repeatedly toggling select-all.
      for (let cycle = 0; cycle < 25; cycle++) {
        const targetId = `t_${cycle % 10}`;
        const currentThreads = page.Aether.state.threads as ThreadRow[];
        page.Aether.state.threads = currentThreads.map((t) =>
          t.id === targetId ? {...t, selected: !t.selected} : t,
        );
        const allSelected = cycle % 2 === 0;
        const updatedThreads = page.Aether.state.threads as ThreadRow[];
        page.Aether.state.threads = updatedThreads.map((t) => ({
          ...t,
          selected: allSelected,
        }));
        page.Aether.state.selectedThreadIds = allSelected
          ? (page.Aether.state.threads as ThreadRow[]).map((t) => t.id)
          : [];
      }
      await page.settle();

      // Stored live state must stay 100% proxy-free at every level.
      const storedThreads = page.Aether._liveState.threads as ThreadRow[] &
        ProxyMarked;
      expect(storedThreads.__isProxy).toBeUndefined();
      expect(storedThreads.length).toBe(50);
      for (const item of storedThreads) {
        expect((item as unknown as ProxyMarked).__isProxy).toBeUndefined();
        expect(
          (item.labels as unknown as ProxyMarked).__isProxy,
        ).toBeUndefined();
        expect((item.meta as unknown as ProxyMarked).__isProxy).toBeUndefined();
      }
      expect(
        (page.Aether._liveState.selectedThreadIds as ProxyMarked).__isProxy,
      ).toBeUndefined();
      expect(page.errors).toEqual([]);
    });
  });

  it('applies append_text operations in FIFO order alongside replace', async () => {
    const p = bootPage();
    try {
      resetState(p, {reply: 'Hi', reset: 'old'});
      p.Aether.applyStateDelta({
        operations: [
          {op: 'append_text', path: '/state.reply', value: ', '},
          {op: 'patch_op_append_text', state_path: '/reply', value: 'world'},
          {op: 'append_text', path: '/reply', value: ''},
          {op: 'append_text', path: '/fresh', value: 'start'},
          {op: 'append_text', path: '/reset', value: '-mid'},
          {op: 'replace', path: '/reset', value: 'new'},
        ],
      });
      await p.settle();
      expect(p.Aether.state.reply).toBe('Hi, world');
      expect(p.Aether.state.fresh).toBe('start');
      expect(p.Aether.state.reset).toBe('new');
      expect(p.errors).toEqual([]);
    } finally {
      p.close();
    }
  });

  it('coalesces consecutive SSE state_delta frames per animation frame without dropping earlier ones', async () => {
    const p = bootPage();
    try {
      const win = p.window as any;
      if (typeof win.Aether?.subscribe !== 'function') return;
      const rafQueue = new Map<number, FrameRequestCallback>();
      let nextRaf = 1;
      const origRaf = win.requestAnimationFrame;
      const origCaf = win.cancelAnimationFrame;
      const origEs = win.EventSource;
      const listeners = new Map<string, Array<(e: any) => void>>();
      class FakeEventSource {
        static OPEN = 1;
        readyState = 1;
        onopen: (() => void) | null = null;
        onmessage: ((e: any) => void) | null = null;
        onerror: ((e: any) => void) | null = null;
        constructor(public url: string) {}
        addEventListener(type: string, cb: (e: any) => void) {
          const arr = listeners.get(type) ?? [];
          arr.push(cb);
          listeners.set(type, arr);
        }
        close() {
          this.readyState = 2;
        }
      }
      win.EventSource = FakeEventSource;
      win.requestAnimationFrame = (cb: FrameRequestCallback) => {
        const id = nextRaf++;
        rafQueue.set(id, cb);
        return id;
      };
      win.cancelAnimationFrame = (id: number) => {
        rafQueue.delete(id);
      };
      try {
        resetState(p, {stream: ''});
        const unsub = win.Aether.subscribe(['chat_test_coalesce']);
        const emit = (type: string, data: string) => {
          for (const cb of listeners.get(type) ?? []) cb({data});
        };
        emit(
          'state_delta',
          JSON.stringify({
            state_delta: [{op: 'append_text', path: '/stream', value: 'A'}],
          }),
        );
        emit(
          'state_delta',
          JSON.stringify({
            state_delta: [{op: 'append_text', path: '/stream', value: 'B'}],
          }),
        );
        emit(
          'state_delta',
          JSON.stringify({
            state_delta: [{op: 'append_text', path: '/stream', value: 'C'}],
          }),
        );
        // Only one rAF scheduled; nothing applied yet and earlier tokens are preserved.
        expect(rafQueue.size).toBe(1);
        expect(p.Aether.state.stream).toBe('');
        const cbs = Array.from(rafQueue.values());
        rafQueue.clear();
        for (const cb of cbs) cb(16);
        await p.settle();
        expect(p.Aether.state.stream).toBe('ABC');
        unsub();
      } finally {
        win.requestAnimationFrame = origRaf;
        win.cancelAnimationFrame = origCaf;
        win.EventSource = origEs;
      }
    } finally {
      p.close();
    }
  });

  it('reads and writes nested state.storage.* and state.session.* on untrusted routes via sandbox.*', () => {
    const p = bootPage(false);
    try {
      expect(p.Aether.isCurrentRouteTrusted()).toBe(false);
      p.Aether._liveState['storage.theme'] = 'host-light';
      p.Aether._liveState['session.token'] = 'host-tok';
      p.Aether._liveState['theme'] = 'root-theme';

      p.Aether.state.storage.theme = 'guest-dark';
      p.Aether.state.session.draft = 'hello';

      expect(p.Aether._liveState['storage.theme']).toBe('host-light');
      expect(p.Aether._liveState['sandbox.storage.theme']).toBe('guest-dark');
      expect(p.Aether._liveState['sandbox.session.draft']).toBe('hello');
      expect(p.Aether.state.storage.theme).toBe('guest-dark');
      expect(p.Aether.state.session.draft).toBe('hello');
      expect('theme' in p.Aether.state.storage).toBe(true);
      expect('toString' in p.Aether.state.storage).toBe(false);
      expect(p.Aether.state.storage.toString).toBeUndefined();
      expect(p.Aether.state.session.token).toBeUndefined();
      expect(Object.keys(p.Aether.state.storage)).toEqual(['theme']);
      expect({...p.Aether.state.storage}).toEqual({theme: 'guest-dark'});

      // Nested objects and arrays under sandboxed storage/session must work
      // without skipping `target` or violating Proxy `length` invariants.
      p.Aether.state.storage.prefs = {color: 'red'};
      expect(p.Aether.state.storage.prefs.color).toBe('red');
      expect('color' in p.Aether.state.storage.prefs).toBe(true);
      p.Aether.state.storage.prefs.color = 'blue';
      expect(p.Aether.state.storage.prefs.color).toBe('blue');
      expect(Object.keys(p.Aether.state.storage.prefs)).toEqual(['color']);
      expect(Object.keys(p.Aether.state.storage)).toEqual(['theme', 'prefs']);
      delete p.Aether.state.storage.prefs.color;
      expect(p.Aether.state.storage.prefs.color).toBeUndefined();

      p.Aether.state.storage.items = ['a', 'b'];
      expect(p.Aether.state.storage.items.length).toBe(2);
      expect(p.Aether.state.storage.items.map((x: string) => x.toUpperCase())).toEqual([
        'A',
        'B',
      ]);
      expect(Object.keys(p.Aether.state.storage.items)).toEqual(['0', '1']);
      expect([...p.Aether.state.storage.items]).toEqual(['a', 'b']);

      delete p.Aether.state.storage.theme;
      expect(p.Aether.state.storage.theme).toBeUndefined();
      expect(p.Aether._liveState['storage.theme']).toBe('host-light');
    } finally {
      p.close();
    }
  });

  it('does not return a stale proxy after reassigning a nested object or array', () => {
    const p = bootPage(true);
    try {
      p.Aether.state.user = {name: 'Alice'};
      expect(p.Aether.state.user.name).toBe('Alice');
      p.Aether.state.user = {name: 'Bob'};
      expect(p.Aether.state.user.name).toBe('Bob');
    } finally {
      p.close();
    }
  });

  it('reads and writes nested state.storage.* on trusted routes without colliding with root keys', () => {
    const p = bootPage(true);
    try {
      expect(p.Aether.isCurrentRouteTrusted()).toBe(true);
      p.Aether._liveState['theme'] = 'root-only';
      expect(p.Aether.state.storage.theme).toBeUndefined();
      expect('theme' in p.Aether.state.storage).toBe(false);

      p.Aether.state.storage.theme = 'dark';
      expect(p.Aether._liveState['storage.theme']).toBe('dark');
      expect(p.Aether._liveState['theme']).toBe('root-only');
      expect(p.Aether.state.storage.theme).toBe('dark');
      expect(Object.keys(p.Aether.state.storage)).toEqual(['theme']);
    } finally {
      p.close();
    }
  });
});

describeDom('StateWriteSource trust-gate enforcement (STATE_SEMANTICS.md §5)', () => {
  it('blocks untrusted sys.* and _aether* writes across proxy, write(), applyStateDelta, and applyStateUpdateImmediate', async () => {
    const p = bootPage(false);
    try {
      expect(p.Aether.isCurrentRouteTrusted()).toBe(false);
      const initialTheme = p.Aether._liveState['sys.theme'];
      const initialSysTheme = p.Aether.sys.theme;
      p.Aether._liveState['_aether_known_routes'] = {'/admin': true};

      // Proxy writes & deletes
      p.Aether.state['sys.theme'] = 'pwned';
      p.Aether.state['state.sys.locale'] = 'zz';
      p.Aether.state.sys.theme = 'pwned2';
      p.Aether.state._aether_known_routes = 'wiped';
      delete p.Aether.state['sys.theme'];
      delete p.Aether.state._aether_known_routes;

      // Aether.write()
      expect(p.Aether.write('sys.theme', 'pwned3')).toBeUndefined();
      expect(p.Aether.write('state.sys.locale', 'xx')).toBeUndefined();
      expect(p.Aether.write('_aether_flag', 'bad')).toBeUndefined();

      // applyStateDelta (operations & map) and applyStateUpdateImmediate
      p.Aether.applyStateDelta({
        operations: [
          {op: 'replace', state_path: '//sys.theme', value: 'pwned4'},
          {op: 'replace', path: '/state._aether_x', value: 'bad'},
        ],
      });
      p.Aether.applyStateDelta({'sys.os': 'pwned', '_aether_y': 1});
      p.Aether.applyStateUpdateImmediate({'sys.contrast': 'more', '_aether_z': 2});
      await p.settle();

      expect(p.Aether._liveState['sys.theme']).toBe(initialTheme);
      expect(p.Aether.sys.theme).toBe(initialSysTheme);
      expect(p.Aether._liveState['sys.locale']).not.toBe('zz');
      expect(p.Aether._liveState['sys.locale']).not.toBe('xx');
      expect(p.Aether._liveState['_aether_known_routes']).toEqual({'/admin': true});
      expect('_aether_flag' in p.Aether._liveState).toBeFalse();
      expect('_aether_x' in p.Aether._liveState).toBeFalse();
      expect('_aether_y' in p.Aether._liveState).toBeFalse();
      expect('_aether_z' in p.Aether._liveState).toBeFalse();
    } finally {
      p.close();
    }
  });

  it('honors options.isTrusted===false on session_path, storage_path, and state_path', async () => {
    const p = bootPage(true);
    try {
      expect(p.Aether.isCurrentRouteTrusted()).toBe(true);
      const win = p.window as any;
      win.AetherSession = win.AetherSession || {};
      win.AetherSession.secret = 'host-secret';
      const origLsSet = p.window.localStorage.getItem('storage.pref');

      p.Aether.applyStateDelta(
        {
          operations: [
            {op: 'replace', session_path: '/secret', value: 'sandboxed'},
            {op: 'replace', storage_path: '/pref', value: 'guest'},
            {op: 'replace', state_path: '/storage.key', value: 'v1'},
            {op: 'replace', state_path: '/sys.theme', value: 'dark'},
          ],
        },
        {isTrusted: false},
      );
      await p.settle();

      expect(win.AetherSession.secret).toBe('host-secret');
      expect(p.window.localStorage.getItem('storage.pref')).toBe(origLsSet);
      expect(p.Aether._liveState['sandbox.session.secret']).toBe('sandboxed');
      expect(p.Aether._liveState['sandbox.storage.pref']).toBe('guest');
      expect(p.Aether._liveState['sandbox.storage.key']).toBe('v1');
      expect(p.Aether._liveState['sys.theme']).not.toBe('dark');
    } finally {
      p.close();
    }
  });

  it('blocks ServerResponse and ServerAction sys.*/_aether* writes even on trusted routes', async () => {
    const p = bootPage(true);
    try {
      const prevTheme = p.Aether._liveState['sys.theme'];
      p.Aether.applyStateDelta(
        {'sys.theme': 'evil', '_aether_flag': 'bad', normalKey: 'ok'},
        {source: StateWriteSource.ServerResponse},
      );
      p.Aether.applyStateDelta(
        {'sys.os': 'evil', '_aether_flag2': 'bad', actionOut: 'ok'},
        {source: StateWriteSource.ServerAction},
      );
      await p.settle();

      expect(p.Aether._liveState['sys.theme']).toBe(prevTheme);
      expect('_aether_flag' in p.Aether._liveState).toBeFalse();
      expect('_aether_flag2' in p.Aether._liveState).toBeFalse();
      expect(p.Aether._liveState.normalKey).toBe('ok');
      expect(p.Aether._liveState.actionOut).toBe('ok');
    } finally {
      p.close();
    }
  });

  it('gates untrusted ServerResponse (applyServerActionBody, fetchResource entities, SSE) to sandbox.* only', async () => {
    const p = bootPage(false);
    try {
      const win = p.window as any;
      const store = win.AetherPlugins.entities.store;
      resetState(p, {hostKey: 'safe', 'sandbox.ok': 'before'});

      // 1. applyServerActionBody: drops initial_entities, entity ops, and non-sandbox.* keys
      p.window.Aether.applyServerActionBody(
        {
          initial_entities: {'user:1': {id: '1', name: 'Evil'}},
          state_delta: {
            operations: [
              {
                op: 'replace',
                entity_type: 'user',
                entity_id: '2',
                entity_properties: {name: 'Evil2'},
              },
              {op: 'replace', set_id: 'users', entity_ids: ['user:2']},
              {op: 'replace', state_path: '/hostKey', value: 'pwned'},
              {op: 'replace', state_path: '/storage.tok', value: 'pwned'},
              {op: 'replace', state_path: '/sandbox.ok', value: 'after'},
            ],
          },
          result: 'ok',
        },
        true,
      );
      p.window.Aether.applyServerActionBody(
        {hostKey: 'pwned2', 'sandbox.plain': 42},
        false,
      );
      await p.settle();

      expect(store.getEntityByKey('user:1')).toBeUndefined();
      expect(store.getEntityByKey('user:2')).toBeUndefined();
      expect(store.getSet('users')).toBeUndefined();
      expect(p.Aether._liveState.hostKey).toBe('safe');
      expect('sandbox.storage.tok' in p.Aether._liveState).toBeFalse();
      expect(p.Aether._liveState['sandbox.ok']).toBe('after');
      expect(p.Aether._liveState['sandbox.plain']).toBe(42);

      // 2. fetchResource with entityType: drops entity store writes on untrusted route
      p.Aether.allowedRpc = ['/api/*'];
      const server = new FakeServer(p);
      server.respond(200, [{id: 'p1', title: 'Item'}]);
      await p.Aether.fetchResource({
        id: 'catalog',
        fetchUrl: '/api/catalog',
        entityType: 'product',
      });
      await p.settle();
      expect(store.getEntityByKey('product:p1')).toBeUndefined();
      expect(store.getSet('catalog')).toBeUndefined();
      expect('entity_sets.catalog' in p.Aether._liveState).toBeFalse();
      expect(clone(p.Aether._liveState.catalog)).toEqual([{id: 'p1', title: 'Item'}]);

      // 3. SSE push ops & dynamic_state: drops entities and non-sandbox.* keys
      if (typeof win.Aether?.subscribe === 'function') {
        const origEs = win.EventSource;
        const listeners = new Map<string, Array<(e: any) => void>>();
        class FakeEs {
          static OPEN = 1;
          readyState = 1;
          constructor(public url: string) {}
          addEventListener(type: string, cb: (e: any) => void) {
            const arr = listeners.get(type) ?? [];
            arr.push(cb);
            listeners.set(type, arr);
          }
          close() {}
        }
        win.EventSource = FakeEs;
        try {
          const unsub = win.Aether.subscribe(['untrusted_chan']);
          for (const cb of listeners.get('state_delta') ?? []) {
            cb({
              data: JSON.stringify({
                entities: {'user:3': {id: '3', name: 'SseEvil'}},
                dynamic_state: {
                  hostKey: 'sse-pwned',
                  'sys.theme': 'dark',
                  'sandbox.sse_dyn': 'ok',
                },
                operations: [
                  {
                    op: 'replace',
                    entity_key: 'user:4',
                    entity_type: 'user',
                    entity_id: '4',
                    entity_properties: {name: 'SseEvil4'},
                  },
                  {op: 'replace', path: '/hostKey', value: 'sse-op-pwned'},
                  {op: 'replace', path: '/sandbox.sse_op', value: 'ok'},
                ],
              }),
            });
          }
          await p.settle();
          expect(store.getEntityByKey('user:3')).toBeUndefined();
          expect(store.getEntityByKey('user:4')).toBeUndefined();
          expect(p.Aether._liveState.hostKey).toBe('safe');
          expect(p.Aether._liveState['sandbox.sse_dyn']).toBe('ok');
          expect(p.Aether._liveState['sandbox.sse_op']).toBe('ok');
          unsub();
        } finally {
          win.EventSource = origEs;
        }
      }
    } finally {
      p.close();
    }
  });

  it('blocks untrusted routes from reading or overwriting host entities via bindings, DOM scans, initEntities, and patchEntities', async () => {
    const p = bootPage(false);
    try {
      const win = p.window as any;
      const store = win.AetherPlugins.entities.store;
      // Seed a host entity as if an earlier trusted route loaded it before SPA navigation.
      store.setEntity('product', 'host_1', {id: 'host_1', price: '$10'});

      // 1. Entity bindings must not project host entities onto an untrusted route.
      win.__ae_expr_manifest = win.__ae_expr_manifest || {};
      win.__ae_expr_manifest.e_host_id = () => 'host_1';
      win.Aether.registerEntityBindings([
        {stateKey: 'entities.prod', entityType: 'product', idExpr: 'e_host_id'},
      ]);
      await p.settle();
      expect(p.Aether._liveState['entities.prod']).toBeNull();
      expect(p.Aether._liveState['entities.prod.price']).toBeUndefined();

      // 2. scanAndBindEntities must not populate DOM from host entities on an untrusted route.
      const el = p.document.createElement('span');
      el.setAttribute('ae-bind', 'text:entity:product:host_1.price');
      el.textContent = 'untouched';
      p.document.body.appendChild(el);
      win.Aether.scanAndBindEntities(p.document.body);
      expect(el.textContent).toBe('untouched');

      // 3. initEntities must not ingest __AE_ENTITIES__ on an untrusted route.
      win.__AE_ENTITIES__ = {'product:host_1': {id: 'host_1', price: '$999'}};
      win.AetherPlugins.entities.init();
      expect(store.getEntity('product', 'host_1').fields.price).toBe('$10');

      // 4. patchEntities command (actions.ts) and direct applyPatches drop writes on untrusted routes.
      const btn = p.document.createElement('button');
      p.document.body.appendChild(btn);
      const applySpy = spyOn(store, 'applyPatches').and.callThrough();
      win.Aether.setCommandTableEntry('patch_host', [
        {
          type: 'COMMAND_TYPE_PATCH_ENTITIES',
          patch_entities_params: {
            patches: [
              {
                kind: 'KIND_MERGE',
                entity_type: 'product',
                entity_id: 'host_1',
                fields: [{name: 'price', value: {string_value: '$777'}}],
              },
            ],
          },
        },
      ]);
      win.Aether.runCommandsRef('patch_host', btn);
      await p.settle();
      expect(applySpy).not.toHaveBeenCalled();
      expect(
        store.applyPatches([
          {
            kind: 'merge',
            entityType: 'product',
            id: 'host_1',
            fields: {price: '$888'},
          },
        ]),
      ).toBe(0);
      expect(store.getEntity('product', 'host_1').fields.price).toBe('$10');

      // 5. applyStateDelta (even with LayoutCommand/default options) drops entity/set writes and hydration.
      store.setSet('host_catalog', {item_ids: ['product:host_1']});
      p.Aether.applyStateDelta({
        key: 'host_catalog',
        operations: [
          {
            op: 'replace',
            entity_type: 'product',
            entity_id: 'host_1',
            entity_properties: {price: '$666'},
          },
          {op: 'replace', set_id: 'host_catalog', entity_ids: []},
        ],
      });
      await p.settle();
      expect(store.getEntity('product', 'host_1').fields.price).toBe('$10');
      expect(store.getSet('host_catalog').item_ids).toEqual(['product:host_1']);
      expect(p.Aether._liveState['entity_sets.host_catalog']).toBeUndefined();
      expect(p.Aether._liveState.host_catalog).toBeUndefined();

      // 6. useEntity and useEntitySet fail closed on untrusted routes.
      const [ent, updateEnt, removeEnt] = win.Aether.useEntity(
        'product',
        'host_1',
      );
      expect(ent).toBeNull();
      updateEnt({price: '$555'});
      removeEnt();
      expect(store.getEntity('product', 'host_1').fields.price).toBe('$10');

      const [setItems] = win.Aether.useEntitySet('host_catalog', {
        entityType: 'product',
      });
      expect(setItems).toEqual([]);
    } finally {
      p.close();
    }
  });

  it('allows internal runtime sys.* updates (allowSys, languagechange, invalidateResources) while blocking untrusted experiments', async () => {
    const p = bootPage(false);
    try {
      const win = p.window as any;
      p.Aether.applyStateUpdate({'sys.theme': 'dark'}, {allowSys: true});
      await p.settle();
      expect(p.Aether._liveState['sys.theme']).toBe('dark');
      expect(p.Aether.sys.theme).toBe('dark');

      // languagechange internal listener updates sys.deviceLocale
      const origLang = win.navigator.language;
      try {
        Object.defineProperty(win.navigator, 'language', {
          value: 'ja-JP',
          configurable: true,
        });
        win.dispatchEvent(new win.Event('languagechange'));
        await p.settle();
        expect(p.Aether._liveState['sys.deviceLocale']).toBe('ja-JP');
      } finally {
        Object.defineProperty(win.navigator, 'language', {
          value: origLang,
          configurable: true,
        });
      }

      // Untrusted replaceRouteState blocks sys.experiments.* mutations as well as arbitrary sys.* / _aether*
      p.Aether._liveState['sys.experiments.old'] = 'on';
      p.Aether.replaceRouteState({
        'sys.experiments.next': 'on',
        'sys.theme': 'light',
        '_aether_evil': true,
      });
      await p.settle();
      expect(p.Aether._liveState['sys.experiments.old']).toBe('on');
      expect('sys.experiments.next' in p.Aether._liveState).toBeFalse();
      expect(p.Aether._liveState['sys.theme']).toBe('dark');
      expect('_aether_evil' in p.Aether._liveState).toBeFalse();

      // invalidateResources with an allowlisted route-scoped pattern updates sys.resources.invalidated
      const rootEl = p.document.getElementById('ae-root');
      rootEl?.setAttribute('ae-route', '/home');
      p.Aether.invalidateResources('home_feed');
      await p.settle();
      expect(p.Aether._liveState['sys.resources.invalidated']).toBe('home_feed');
    } finally {
      p.close();
    }
  });

  it('does not leak batch privileges into synchronous listeners during commitBatch() or SPA init()', async () => {
    const p = bootPage(false);
    try {
      const win = p.window as any;
      const prevTheme = p.Aether._liveState['sys.theme'];
      p.Aether.stateChangeListeners = p.Aether.stateChangeListeners ?? [];
      const leakAttempt = () => {
        p.Aether.applyStateDelta({
          'sys.theme': 'leaked',
          'sys.auth.status': 'signed_in',
          '_aether_leaked': true,
        });
      };
      p.Aether.stateChangeListeners.push(leakAttempt);
      try {
        p.Aether.beginBatch();
        p.Aether.applyStateDelta({count: 1});
        p.Aether.commitBatch();
        await p.settle();
        expect(p.Aether._liveState.count).toBe(1);
        expect(p.Aether._liveState['sys.theme']).toBe(prevTheme);
        expect(p.Aether._liveState['sys.auth.status']).not.toBe('signed_in');
        expect('_aether_leaked' in p.Aether._liveState).toBeFalse();
      } finally {
        const idx = p.Aether.stateChangeListeners.indexOf(leakAttempt);
        if (idx >= 0) p.Aether.stateChangeListeners.splice(idx, 1);
      }

      // SPA init() (!isColdBoot) drops untrusted sys.*/sys.experiments.*/_aether* from initialDataState
      // while redirecting untrusted storage.*/session.* into sandbox.*
      win.Aether.init(
        p.document.getElementById('ae-root'),
        {
          'sys.theme': 'poisoned',
          '_aether_poison': true,
          'sys.experiments.spa_flag': 'on',
          'storage.draft': 'untrusted-default',
          pageOk: 'yes',
        },
        0,
        false,
      );
      await p.settle();
      expect(p.Aether._liveState['sys.theme']).toBe(prevTheme);
      expect('_aether_poison' in p.Aether._liveState).toBeFalse();
      expect('sys.experiments.spa_flag' in p.Aether._liveState).toBeFalse();
      expect('storage.draft' in p.Aether._liveState).toBeFalse();
      expect(p.Aether._liveState['sandbox.storage.draft']).toBe(
        'untrusted-default',
      );
      expect(p.Aether._liveState.pageOk).toBe('yes');
      // Subtree re-init passing _liveState as source must not copy host storage into sandbox.*
      p.Aether._liveState['storage.host_only'] = 'secret';
      win.Aether.init(
        p.document.getElementById('ae-root'),
        p.Aether._liveState,
        0,
        false,
      );
      await p.settle();
      expect(p.Aether._liveState['storage.host_only']).toBe('secret');
      expect('sandbox.storage.host_only' in p.Aether._liveState).toBeFalse();
    } finally {
      p.close();
    }
  });

  it('blocks ServerAction targetKey/optimisticState/errorStateKey from writing sys.*/_aether* on trusted routes', async () => {
    const p = bootPage(true);
    try {
      const server = new FakeServer(p);
      const prevTheme = p.Aether._liveState['sys.theme'];
      server.respond(200, {value: 'evil'});
      await p.window.AetherPlugins.rpc.dispatchAction(
        '/api/sa',
        {},
        undefined,
        undefined,
        {targetStateKey: 'sys.theme'},
      );
      server.respond(200, {ok: true});
      await p.window.AetherPlugins.rpc.dispatchAction(
        '/api/sa_opt',
        {},
        undefined,
        undefined,
        {optimisticState: {'_aether_opt': 'evil', safeOpt: 1}},
      );
      await p.settle();
      expect(p.Aether._liveState['sys.theme']).toBe(prevTheme);
      expect('_aether_opt' in p.Aether._liveState).toBeFalse();
      expect(p.Aether._liveState.safeOpt).toBe(1);
    } finally {
      p.close();
    }
  });

  it('isolates Aether.storage, Aether.session, read/write, and clearStorage/clearSession on untrusted routes', () => {
    const p = bootPage(false);
    try {
      expect(p.Aether.isCurrentRouteTrusted()).toBe(false);
      p.window.localStorage.setItem('storage.hostSecret', JSON.stringify('host-ls'));
      p.window.sessionStorage.setItem(
        'session.hostToken',
        JSON.stringify('host-ss'),
      );
      p.Aether._liveState['storage.hostSecret'] = 'host-ls';
      p.Aether._liveState['session.hostToken'] = 'host-ss';

      expect(p.Aether.storage.hostSecret).toBeUndefined();
      expect(p.Aether.session.hostToken).toBeUndefined();
      expect('hostSecret' in p.Aether.storage).toBeFalse();
      expect(Object.keys(p.Aether.storage)).toEqual([]);
      expect(p.Aether.read('storage.hostSecret')).toBeUndefined();
      expect(p.Aether.read('session.hostToken')).toBeUndefined();
      expect(p.Aether.applyStorageState()).toEqual({});
      expect(p.Aether.getStorageDelta()).toEqual({});

      p.Aether.storage.hostSecret = 'guest-pref';
      p.Aether.write('session.hostToken', 'guest-tok');

      expect(JSON.parse(p.window.localStorage.getItem('storage.hostSecret')!)).toBe(
        'host-ls',
      );
      expect(JSON.parse(p.window.sessionStorage.getItem('session.hostToken')!)).toBe(
        'host-ss',
      );
      expect(p.Aether._liveState['storage.hostSecret']).toBe('host-ls');
      expect(p.Aether._liveState['session.hostToken']).toBe('host-ss');
      expect(p.Aether._liveState['sandbox.storage.hostSecret']).toBe('guest-pref');
      expect(p.Aether._liveState['sandbox.session.hostToken']).toBe('guest-tok');
      expect(p.Aether.storage.hostSecret).toBe('guest-pref');
      expect(p.Aether.read('storage.hostSecret')).toBe('guest-pref');
      expect(p.Aether.read('session.hostToken')).toBe('guest-tok');
      expect('hostSecret' in p.Aether.storage).toBeTrue();
      expect(Object.keys(p.Aether.storage)).toEqual(['storage.hostSecret']);

      p.Aether.storage.hostSecret = null;
      expect(p.Aether.storage.hostSecret).toBeUndefined();
      expect('hostSecret' in p.Aether.storage).toBeFalse();
      expect(Object.keys(p.Aether.storage)).toEqual([]);
      expect(p.Aether.storage.hostSecret = 'guest-pref').toBe('guest-pref');

      p.Aether.clearStorage();
      p.Aether.clearSession();
      expect(p.Aether.storage.hostSecret).toBeUndefined();
      expect(p.Aether.session.hostToken).toBeUndefined();
      expect(p.window.localStorage.getItem('storage.hostSecret')).toBe('"host-ls"');
      expect(p.window.sessionStorage.getItem('session.hostToken')).toBe(
        '"host-ss"',
      );
      expect(p.Aether._liveState['storage.hostSecret']).toBe('host-ls');
      expect(p.Aether._liveState['session.hostToken']).toBe('host-ss');
    } finally {
      p.close();
    }
  });

  it('purges host storage/session and redirects flat Aether.state/read reads after trusted -> untrusted SPA navigation', async () => {
    const p = bootPage(true);
    const origFetch = p.Aether.fetch;
    try {
      p.window.localStorage.setItem(
        'storage.hostSecret',
        JSON.stringify('host-ls-val'),
      );
      p.window.sessionStorage.setItem(
        'session.hostToken',
        JSON.stringify('host-ss-val'),
      );
      expect(p.Aether.isCurrentRouteTrusted()).toBe(true);
      p.Aether.applyStorageState();
      expect(p.Aether._liveState['storage.hostSecret']).toBe('host-ls-val');
      expect(p.Aether._liveState['session.hostToken']).toBe('host-ss-val');
      expect(p.Aether.state['storage.hostSecret']).toBe('host-ls-val');

      const untrustedHtml =
        '<!DOCTYPE html><html><head><title>Untrusted</title></head><body>' +
        '<div id="ae-root" class="aether-screen" ae-route="/untrusted" ae-trusted="false">' +
        '<p>Untrusted</p>' +
        '</div>' +
        '<script id="__AE_SYSTEM__" type="application/json">{"is_trusted":false}</script>' +
        '<script id="__AE_STATE__" type="application/json">{"routeVar":"ok","storage.injected":"evil","state.storage.injected2":"evil2"}</script>' +
        '</body></html>';
      const trustedHtml =
        '<!DOCTYPE html><html><head><title>Trusted</title></head><body>' +
        '<div id="ae-root" class="aether-screen" ae-route="/trusted" ae-trusted="true">' +
        '<p>Trusted</p>' +
        '</div>' +
        '<script id="__AE_SYSTEM__" type="application/json">{"is_trusted":true}</script>' +
        '<script id="__AE_STATE__" type="application/json">{"routeVar":"trusted"}</script>' +
        '</body></html>';
      let nextHtml = untrustedHtml;
      let nextRoute = '/untrusted';
      let nextTrust = '0';
      p.Aether.fetch = async () => {
        const headers: Record<string, string> = {
          'content-type': 'text/html; charset=utf-8',
          'x-aether-trust': nextTrust,
          'x-aether-route': nextRoute,
        };
        return {
          ok: true,
          status: 200,
          type: 'basic',
          url: '',
          headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
          text: async () => nextHtml,
        } as any;
      };

      await p.window.AetherPlugins.spa.navigate('/untrusted');
      await p.settle();

      expect(p.Aether.isCurrentRouteTrusted()).toBe(false);
      // Host storage/session keys must be purged from _liveState on untrusted nav,
      // while untrusted __AE_STATE__ storage.* entries are sandboxed by
      // post-assign gating and purged before any untrusted -> trusted return.
      expect('storage.hostSecret' in p.Aether._liveState).toBeFalse();
      expect('session.hostToken' in p.Aether._liveState).toBeFalse();
      expect(p.Aether._liveState['sandbox.storage.injected']).toBe('evil');
      expect(p.Aether._liveState['sandbox.storage.injected2']).toBe('evil2');
      expect(p.Aether.state['storage.injected']).toBe('evil');
      expect(p.Aether.state['state.storage.injected2']).toBe('evil2');
      expect(p.Aether.read('storage.injected')).toBe('evil');

      // Even if a host storage/session entry is present in _liveState, flat
      // Aether.state / Aether.read / SSR fallbacks must redirect to sandbox.*.
      p.Aether._liveState['storage.hostSecret'] = 'stale-host-ls';
      p.Aether._liveState['session.hostToken'] = 'stale-host-ss';
      const ssrFallback =
        p.Aether?.storage?.hostSecret ??
        p.Aether.state?.['storage.hostSecret'] ??
        null;
      expect(ssrFallback).toBeNull();
      expect(p.Aether.state['storage.hostSecret']).toBeUndefined();
      expect(p.Aether.state['state.storage.hostSecret']).toBeUndefined();
      expect(p.Aether.state['session.hostToken']).toBeUndefined();
      expect('storage.hostSecret' in p.Aether.state).toBeFalse();
      expect('session.hostToken' in p.Aether.state).toBeFalse();
      expect(Object.keys(p.Aether.state)).not.toContain('storage.hostSecret');
      expect(p.Aether.read('storage.hostSecret')).toBeUndefined();
      expect(p.Aether.read('state.storage.hostSecret')).toBeUndefined();
      expect(p.Aether.read('session.hostToken')).toBeUndefined();

      p.Aether.state['storage.hostSecret'] = 'guest-ls';
      expect(p.Aether._liveState['storage.hostSecret']).toBe('stale-host-ls');
      expect(p.Aether._liveState['sandbox.storage.hostSecret']).toBe('guest-ls');
      expect(p.Aether.state['storage.hostSecret']).toBe('guest-ls');
      expect(p.Aether.read('storage.hostSecret')).toBe('guest-ls');

      // Navigating untrusted -> trusted drops untrusted storage.*/sandbox.*
      // entries and rehydrates genuine host storage/session state.
      nextHtml = trustedHtml;
      nextRoute = '/trusted';
      nextTrust = '1';
      await p.window.AetherPlugins.spa.navigate('/trusted');
      await p.settle();
      expect(p.Aether.isCurrentRouteTrusted()).toBe(true);
      expect('storage.injected' in p.Aether._liveState).toBeFalse();
      expect('state.storage.injected2' in p.Aether._liveState).toBeFalse();
      expect('sandbox.storage.hostSecret' in p.Aether._liveState).toBeFalse();
      expect(p.Aether.state['storage.hostSecret']).toBe('host-ls-val');
      expect(p.Aether.state['session.hostToken']).toBe('host-ss-val');
    } finally {
      p.Aether.fetch = origFetch;
      p.close();
    }
  });
});
