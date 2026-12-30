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

import {execFileSync} from 'child_process';
import * as path from 'path';

import {AE} from '../../src/constants';
import {installRouterLocation} from '../../src/plugins/router_location';
import {
  MAX_LOCATION_STATE_BYTES,
  MAX_SCANNED_KEY_BYTES,
  stableSerialize,
} from '../../src/stable_json';
import {specEnv} from '../harness';

function makeFakeWindow(initialHref: string, opts?: {trusted?: boolean; opaque?: boolean; mcpGuest?: boolean; throwSecurity?: boolean}) {
  const listeners = new Map<string, Set<Function>>();
  const stack: Array<{href: string; state: any}> = [{href: initialHref, state: null}];
  let idx = 0;
  let pushCalls = 0;
  let replaceCalls = 0;
  const parse = (href: string) => new URL(href, 'https://example.com');
  const win: any = {
    document: {title: 'Initial Title'},
    Aether: {
      isCurrentRouteTrusted: () => opts?.trusted !== false,
    },
    AetherPlugins: opts?.mcpGuest ? {mcp_app_guest: {}} : {},
    __AE_MCP_APP__: opts?.mcpGuest === true,
    location: {
      get href() { return stack[idx].href; },
      get origin() { return opts?.opaque ? 'null' : parse(stack[idx].href).origin; },
      get pathname() { return parse(stack[idx].href).pathname; },
      get search() { return parse(stack[idx].href).search; },
      get hash() { return parse(stack[idx].href).hash; },
      set hash(v: string) {
        const u = parse(stack[idx].href);
        u.hash = v;
        stack[idx] = {href: u.toString(), state: stack[idx].state};
      },
    },
    history: {
      get length() { return stack.length; },
      get state() { return stack[idx].state; },
      pushState(state: any, _title: string, url?: string) {
        pushCalls++;
        if (opts?.throwSecurity) {
          const e: any = new Error('Blocked');
          e.name = 'SecurityError';
          throw e;
        }
        const nextHref = url ? new URL(url, stack[idx].href).toString() : stack[idx].href;
        stack.length = idx + 1;
        stack.push({href: nextHref, state});
        idx = stack.length - 1;
      },
      replaceState(state: any, _title: string, url?: string) {
        replaceCalls++;
        if (opts?.throwSecurity) {
          const e: any = new Error('Blocked');
          e.name = 'SecurityError';
          throw e;
        }
        const nextHref = url ? new URL(url, stack[idx].href).toString() : stack[idx].href;
        stack[idx] = {href: nextHref, state};
      },
    },
    addEventListener(type: string, fn: Function) {
      let set = listeners.get(type);
      if (!set) { set = new Set(); listeners.set(type, set); }
      set.add(fn);
    },
    removeEventListener(type: string, fn: Function) {
      listeners.get(type)?.delete(fn);
    },
    dispatch(type: string, event: any) {
      for (const fn of Array.from(listeners.get(type) ?? [])) fn(event);
    },
    go(delta: number) {
      const next = idx + delta;
      if (next < 0 || next >= stack.length) return;
      idx = next;
      const st = stack[idx].state;
      win.dispatch('popstate', {state: st});
      win.dispatch('hashchange', {});
    },
    get pushCalls() { return pushCalls; },
    get replaceCalls() { return replaceCalls; },
    get listenerCount() {
      let n = 0;
      for (const s of listeners.values()) n += s.size;
      return n;
    },
  };
  return win;
}

describe('Same-route Aether.router location (Web)', () => {
  it('merges query, updates hash/title, preserves base_path, deduplicates pushes, and restores on pop without double-firing', () => {
    const win = makeFakeWindow('https://example.com/sub/app?keep=1&drop=2#init');
    const router: any = {back: () => win.go(-1), forward: () => win.go(1)};
    const dispose = installRouterLocation(win, router);
    const events: Array<{source: string; search: string; hash: string; state: any; title?: string}> = [];
    const unsub = router.onLocationChange((loc: any, info: any) => {
      events.push({source: info.source, search: loc.search, hash: loc.hash, state: loc.state, title: loc.title});
    });

    expect(router.location()).toEqual({
      pathname: '/sub/app',
      search: '?keep=1&drop=2',
      hash: '#init',
      state: null,
      title: 'Initial Title',
    });

    // Push preserves `keep`, deletes `drop`, sets `model`, adds leading `#`, sets title.
    router.pushLocation({query: {drop: null, model: 'house.glb'}, hash: 's=abc', state: {b: 2, a: 1}, title: 'House'});
    expect(win.location.pathname).toBe('/sub/app');
    expect(win.location.search).toBe('?keep=1&model=house.glb');
    expect(win.location.hash).toBe('#s=abc');
    expect(win.document.title).toBe('House');
    expect(win.pushCalls).toBe(1);

    // Duplicate consecutive push with reordered state keys is deduplicated.
    router.pushLocation({state: {a: 1, b: 2}});
    expect(win.pushCalls).toBe(1);
    expect(events.length).toBe(1);

    // Same URL but distinct state still pushes (e.g., two local-file navIds).
    router.pushLocation({state: {navId: 2}, title: 'Local 2'});
    expect(win.pushCalls).toBe(2);
    expect(win.document.title).toBe('Local 2');

    // Replace updates hash and preserves state when state omitted; does not increment pushCalls.
    router.replaceLocation({hash: ''});
    expect(win.location.hash).toBe('');
    expect(router.location().state).toEqual({navId: 2});
    expect(win.pushCalls).toBe(2);

    // Back fires `pop` ONCE (even though `go` dispatches popstate + hashchange) and restores title/state.
    expect(win.__ae_loc_is_same_route({state: win.history.state})).toBe(true);
    router.back();
    expect(win.document.title).toBe('House');
    expect(router.location().state).toEqual({a: 1, b: 2});
    expect(events.filter((e) => e.source === 'pop').length).toBe(1);

    // Back again restores initial title and initial query/hash.
    router.back();
    expect(win.document.title).toBe('Initial Title');
    expect(win.location.search).toBe('?keep=1&drop=2');
    expect(win.location.hash).toBe('#init');

    // Manual hashchange alone fires `pop` once.
    win.location.hash = '#manual';
    win.dispatch('hashchange', {});
    expect(router.location().hash).toBe('#manual');
    expect(events[events.length - 1].source).toBe('pop');

    // Unrelated in-page router popstate is ignored.
    const countBefore = events.length;
    win.dispatch('popstate', {state: {inPageRoute: true, subroute: '/details'}});
    expect(events.length).toBe(countBefore);

    // Rejects pathname changes and oversized payloads.
    expect(() => router.pushLocation({pathname: '/evil'})).toThrowError(/SecurityError/);
    expect(() => router.pushLocation({state: {big: 'x'.repeat(270000)}})).toThrow();
    expect(() => router.pushLocation({title: 't'.repeat(5000)})).toThrow();

    unsub();
    dispose();
    expect(win.listenerCount).toBe(0);
  });

  it('keeps history strictly in memory on untrusted routes, MCP guests, and opaque origins', () => {
    for (const cfg of [
      {trusted: false},
      {trusted: true, mcpGuest: true},
      {trusted: true, opaque: true},
      {trusted: true, throwSecurity: true},
    ]) {
      const win = makeFakeWindow('https://example.com/page', cfg);
      const router: any = {back: () => {}, forward: () => {}};
      const dispose = installRouterLocation(win, router);
      const popped: string[] = [];
      router.onLocationChange((loc: any, info: any) => {
        if (info.source === 'pop') popped.push(loc.hash);
      });

      router.pushLocation({query: {x: '1'}, hash: '#a', title: 'Spoofed'});
      expect(win.document.title).toBe('Initial Title');
      expect(win.location.search).toBe('');
      if (!cfg.throwSecurity) {
        expect(win.pushCalls).toBe(0);
        expect(win.replaceCalls).toBe(0);
      }
      expect(router.location().search).toBe('?x=1');
      expect(router.location().hash).toBe('#a');

      router.pushLocation({hash: '#b'});
      router.back();
      expect(router.location().hash).toBe('#a');
      expect(popped).toEqual(['#a']);

      // Caps in-memory stack at 200 entries without throwing.
      for (let i = 0; i < 210; i++) {
        router.pushLocation({hash: `#h${i}`});
      }
      expect(router.location().hash).toBe('#h209');
      dispose();
    }
  });

  it('handles SPA cross-route Back, same-pathname SPA nav, replace-then-push title, untitled intermediate title restore, inPageRoute preservation, and circular toJSON', () => {
    const win = makeFakeWindow('https://example.com/viewer');
    const router: any = {back: () => win.go(-1), forward: () => win.go(1)};
    const dispose = installRouterLocation(win, router);

    // 1. replaceLocation then pushLocation does not clobber replaced title.
    router.replaceLocation({hash: '#r', title: 'Replaced'});
    router.pushLocation({hash: '#p', title: 'Pushed'});
    router.back();
    expect(win.document.title).toBe('Replaced');

    // 2. Initial -> untitled intermediate -> 'B' -> pop restores 'Replaced'.
    router.pushLocation({hash: '#untitled'});
    expect(win.document.title).toBe('Replaced');
    router.pushLocation({hash: '#b', title: 'B'});
    expect(win.document.title).toBe('B');
    router.back();
    expect(win.location.hash).toBe('#untitled');
    expect(win.document.title).toBe('Replaced');

    // 3. Preserves inPageRoute/subroute on pushLocation.
    win.history.replaceState({inPageRoute: true, subroute: '/details', route: '/viewer'}, '', 'https://example.com/viewer');
    router.pushLocation({hash: '#cam1'});
    const cam1State = win.history.state;
    expect(cam1State.inPageRoute).toBe(true);
    expect(cam1State.subroute).toBe('/details');
    expect(win.__ae_loc_is_same_route({state: cam1State})).toBe(true);

    // 4. Cross-route SPA nav + Back to /viewer#cam1 is NOT swallowed as same-route.
    win.history.pushState({route: '/settings'}, '', 'https://example.com/settings');
    win.dispatch('aether:navigation-complete', {detail: {route: '/settings'}});
    expect(router.location().pathname).toBe('/settings');
    expect(win.__ae_loc_is_same_route({state: cam1State})).toBe(false);
    // Even after browser updates location back to /viewer#cam1, routeId differs.
    const checkBeforePop = {state: cam1State};
    win.history.replaceState(cam1State, '', 'https://example.com/viewer#cam1');
    expect(win.__ae_loc_is_same_route(checkBeforePop)).toBe(false);

    // 5. Same-pathname SPA nav updates search via aether:navigation-complete.
    win.history.pushState({route: '/app?tab=1'}, '', 'https://example.com/app?tab=1');
    win.__ae_loc_sync();
    expect(router.location().search).toBe('?tab=1');
    win.history.pushState({route: '/app?tab=2'}, '', 'https://example.com/app?tab=2');
    win.dispatch('aether:navigation-complete', {detail: {route: '/app?tab=2'}});
    expect(router.location().search).toBe('?tab=2');

    // 6. Circular toJSON throws TypeError instead of overflowing the stack.
    const circ: any = {};
    circ.toJSON = () => circ;
    expect(() => router.pushLocation({state: circ})).toThrowError(TypeError);

    // 7. Cross-route popstate from /settings to /sub/viewer?k=1#cam1 (with base_path, state, and
    //    routeId) is NOT wiped by the subsequent `aether:navigation-complete` (`isPopState: true`),
    //    and a second same-route Back returns to /sub/viewer?k=1.
    win.history.pushState({route: '/viewer'}, '', 'https://example.com/sub/viewer?k=1');
    win.__ae_loc_sync();
    router.pushLocation({hash: '#cam1', state: {navId: 42}, title: 'Cam 1'});
    const subCam1State = win.history.state;
    win.history.pushState({route: '/settings'}, '', 'https://example.com/sub/settings');
    win.__ae_loc_sync();
    expect(router.location().pathname).toBe('/sub/settings');
    const popEvents: string[] = [];
    const unsubPop = router.onLocationChange((loc: any, info: any) => {
      if (info.source === 'pop') popEvents.push(`${loc.pathname}${loc.search}${loc.hash}`);
    });
    // First Back: /sub/settings -> /sub/viewer?k=1#cam1 (cross-route popstate).
    router.back();
    expect(router.location().pathname).toBe('/sub/viewer');
    expect(router.location().search).toBe('?k=1');
    expect(router.location().hash).toBe('#cam1');
    expect(router.location().state).toEqual({navId: 42});
    // `spa.ts` finishes async restore and dispatches `aether:navigation-complete` with bare route.
    win.dispatch('aether:navigation-complete', {detail: {route: '/viewer', isPopState: true}});
    expect(router.location().pathname).toBe('/sub/viewer');
    expect(router.location().search).toBe('?k=1');
    expect(router.location().hash).toBe('#cam1');
    expect(router.location().state).toEqual({navId: 42});
    expect(win.__ae_loc_is_same_route({state: subCam1State})).toBe(true);
    // Second Back: /sub/viewer?k=1#cam1 -> /sub/viewer?k=1 (same-route pop).
    router.back();
    expect(router.location().pathname).toBe('/sub/viewer');
    expect(router.location().search).toBe('?k=1');
    expect(router.location().hash).toBe('');
    expect(popEvents).toEqual(['/sub/viewer?k=1']);
    unsubPop();

    dispose();
  });

  it('rejects shared-reference DAG state over the cap without materializing it, and accepts shared references under the cap', () => {
    const win = makeFakeWindow('https://example.com/page');
    const router: any = {back: () => {}, forward: () => {}};
    const dispose = installRouterLocation(win, router);

    // Shared references (a DAG, not a cycle) under the cap serialize normally.
    const shared = {x: 'A'.repeat(16)};
    router.pushLocation({state: {a: shared, b: shared}});
    expect(router.location().state).toEqual({a: shared, b: shared});

    // 31 tiny objects whose canonical form is ~2^30 leaves: must hit the
    // 256 KiB cap during traversal (RangeError), not after materializing it.
    let dag: any = {x: 'A'.repeat(16)};
    for (let i = 0; i < 30; i++) dag = {a: dag, b: dag};
    expect(() => router.pushLocation({state: dag})).toThrowError(RangeError);
    // Rejected push leaves the current entry untouched.
    expect(router.location().state).toEqual({a: shared, b: shared});

    dispose();
  });

  it('rejects oversized object keys before calling JSON.stringify on them', () => {
    const spy = spyOn(JSON, 'stringify').and.callThrough();

    // 1. Single key strictly larger than MAX_LOCATION_STATE_BYTES (both defined and undefined).
    const hugeKey = 'k'.repeat(MAX_LOCATION_STATE_BYTES + 1);
    expect(() => stableSerialize({[hugeKey]: 1})).toThrowError(RangeError);
    expect(() => stableSerialize({[hugeKey]: undefined})).toThrowError(RangeError);

    // 2. Single key within the 256 KiB single-key cap, but too large for the
    //    remaining emitted byte budget once existing output is charged.
    const bigKey = 'q'.repeat(200_000);
    expect(() =>
      stableSerialize({a: 'v'.repeat(100_000), [bigKey]: 1}),
    ).toThrowError(RangeError);

    for (const call of spy.calls.all()) {
      expect((call.args[0] as string).length).toBeLessThan(200_000);
    }

    // 3. Key raw length fits, but JSON escaping pushes it over the cap.
    const quotesKey = '"'.repeat(200_000);
    expect(() => stableSerialize({[quotesKey]: 1})).toThrowError(RangeError);
  });

  it('caps cumulative scanned undefined-valued keys at MAX_SCANNED_KEY_BYTES', () => {
    // One 200 KiB undefined-valued key is within both 256 KiB single-key and
    // 512 KiB cumulative scanned-key budgets and is omitted cleanly.
    const leaf: Record<string, unknown> = {['u'.repeat(200_000)]: undefined};
    expect(stableSerialize({a: leaf})).toBe('{"a":{}}');

    // Repeating that leaf in a DAG produces tiny `{}` outputs, so without the
    // cumulative scanned-key cap it would scan millions of key bytes before
    // hitting the 256 KiB output limit.
    let dag: Record<string, unknown> = leaf;
    for (let i = 0; i < 20; i++) dag = {a: dag, b: dag};
    expect(() => stableSerialize(dag)).toThrowError(RangeError);

    // Exact boundary across siblings: 2 * 256 KiB + 2 outer keys > 512 KiB.
    const half = 'x'.repeat(MAX_LOCATION_STATE_BYTES);
    expect(MAX_SCANNED_KEY_BYTES).toBe(2 * MAX_LOCATION_STATE_BYTES);
    expect(() =>
      stableSerialize({a: {[half]: undefined}, b: {[half]: undefined}}),
    ).toThrowError(RangeError);

    // Empty-string keys count as at least 1 scanned key byte, and toJSON sees `this`.
    expect(stableSerialize({'': 1})).toBe('{"":1}');
    // maxBytes = 20 -> scannedKeys = 40; output is `{"a":{}}` (8 <= 20), each
    // object has <= 2 keys, and every key is <= 20 chars. Total scanned keys:
    // 20 + 1 + 19 = 40 fits; adding `''` (41 > 40) rejects strictly due to `''`.
    const k20 = 'a'.repeat(20);
    const k19 = 'b'.repeat(19);
    expect(
      stableSerialize({[k20]: undefined, a: {[k19]: undefined}}, 20),
    ).toBe('{"a":{}}');
    expect(() =>
      stableSerialize(
        {[k20]: undefined, a: {[k19]: undefined, '': undefined}},
        20,
      ),
    ).toThrowError(RangeError);
    const withToJson = {
      tag: 'ok',
      toJSON() {
        return {tag: this.tag};
      },
    };
    expect(stableSerialize(withToJson)).toBe('{"tag":"ok"}');

    // Oversized sparse arrays and objects with too many keys reject immediately.
    expect(() => stableSerialize(new Array(MAX_LOCATION_STATE_BYTES))).toThrowError(
      RangeError,
    );
    expect(() => stableSerialize([1, 2, 3], 4)).toThrowError(RangeError);
    expect(stableSerialize([1, 2], 5)).toBe('[1,2]');
    expect(() =>
      stableSerialize({a: undefined, b: undefined, c: undefined}, 2),
    ).toThrowError(RangeError);
  });

  it('enforces bounded location-state serialization inside the bundled sandbox runner', () => {
    const runnerPath = path.join(path.dirname(specEnv().runtime), 'sandbox_runner.js');
    const regGlobal = AE.SANDBOX_REGISTER_GLOBAL;
    const readyType = AE.IPC_SANDBOX_READY;
    const driver = `
      const replies = [];
      let onMessage = null;
      const parent = { postMessage(msg) { replies.push(msg); } };
      globalThis.window = {
        parent,
        addEventListener(type, fn) { if (type === 'message') onMessage = fn; },
        removeEventListener() {},
      };
      const routeCode = \`
        globalThis[\${JSON.stringify(${JSON.stringify(regGlobal)})}]({
          handlers: {
            run(state, props, Aether) {
              const shared = { x: 'ok' };
              Aether.router.pushLocation({ state: { a: shared, b: shared } });
              const first = Aether.router.location().state;

              let dag = { x: 'A'.repeat(16) };
              for (let i = 0; i < 30; i++) dag = { a: dag, b: dag };
              let dagErr = null;
              try { Aether.router.pushLocation({ state: dag }); }
              catch (e) { dagErr = e.name + ': ' + e.message; }

              let undefLeaf = { ['u'.repeat(200000)]: undefined };
              let undefDag = undefLeaf;
              for (let i = 0; i < 20; i++) undefDag = { a: undefDag, b: undefDag };
              let undefErr = null;
              try { Aether.router.replaceLocation({ state: undefDag }); }
              catch (e) { undefErr = e.name + ': ' + e.message; }

              let keyErr = null;
              try { Aether.router.pushLocation({ state: { ['k'.repeat(262145)]: undefined } }); }
              catch (e) { keyErr = e.name + ': ' + e.message; }

              return { first, after: Aether.router.location().state, dagErr, undefErr, keyErr };
            }
          }
        });
      \`;
      const waitReply = (id) => new Promise((resolve) => {
        const poll = () => {
          const hit = replies.find((r) => r.reqId === id);
          if (hit) resolve(hit); else setImmediate(poll);
        };
        poll();
      });
      (async () => {
        await import(require('url').pathToFileURL(process.argv[1]).href);
        if (!replies.some((r) => r.type === ${JSON.stringify(readyType)})) {
          throw new Error('sandbox runner did not post ready');
        }
        onMessage({
          source: parent,
          data: {
            reqId: 'load',
            type: 'LOAD_ROUTE',
            src: 'data:text/javascript,' + encodeURIComponent(routeCode),
            state: {},
            sysInfo: { route: '/page' },
          },
        });
        const loaded = await waitReply('load');
        if (loaded.error) throw new Error(loaded.error);
        onMessage({
          source: parent,
          data: { reqId: 'call', type: 'CALL_HANDLER', id: 'run', state: {}, sysInfo: { route: '/page' } },
        });
        const called = await waitReply('call');
        if (called.error) throw new Error(called.error);
        process.stdout.write(JSON.stringify(called.result));
      })().catch((err) => {
        console.error(err);
        process.exit(1);
      });
    `;
    const raw = execFileSync(process.execPath, ['-e', driver, runnerPath], {
      encoding: 'utf8',
      timeout: 15_000,
    });
    const res = JSON.parse(raw);
    expect(res.first).toEqual({a: {x: 'ok'}, b: {x: 'ok'}});
    expect(res.after).toEqual({a: {x: 'ok'}, b: {x: 'ok'}});
    expect(res.dagErr).toBe('RangeError: Location payload exceeds maximum size');
    expect(res.undefErr).toBe('RangeError: Location payload exceeds maximum size');
    expect(res.keyErr).toBe('RangeError: Location payload exceeds maximum size');
  });
});
