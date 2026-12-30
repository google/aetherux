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

// DOM tier: the host side of the sandbox frame (src/plugins/sandbox.ts) on a
// booted untrusted page. The frame's origin is opaque ("null"), so the page
// tells its own frame apart from every other window by `event.source` alone:
// a host RPC, a ready signal or a reply from anywhere else is ignored.

import * as fs from 'fs';
import * as path from 'path';
import * as vm from 'vm';

import {AE} from '../../src/constants';
import {BootedPage, bootGoldenPage, describeDom, specEnv} from '../harness';

describeDom('sandbox frame messages (aetherux/debug, untrusted)', () => {
  let page: BootedPage;

  beforeEach(() => {
    // Boot starts the frame (the route's sandbox script is loaded into it);
    // jsdom never fetches the runner, so the frame stays silent until a spec
    // speaks for it.
    page = bootGoldenPage('aetherux/debug');
  });

  afterEach(() => {
    page.close();
  });

  function frameWindow(): any {
    const frame = page.document.querySelector('iframe[sandbox]');
    expect(frame).withContext('the sandbox frame').not.toBeNull();
    return frame.contentWindow;
  }

  function post(data: unknown, source: unknown): void {
    page.window.dispatchEvent(
      new page.window.MessageEvent('message', {data, source}),
    );
  }

  const mutate = (value: number) => ({
    type: AE.IPC_HOST_RPC,
    actionType: 'STATE_MUTATE',
    payload: {key: 'probe', value},
  });

  it('runs host RPCs only for its own frame', () => {
    const {Aether, window} = page;
    const own = frameWindow();
    Aether.state.probe = 0;

    // The page itself, a sibling frame, and a message with no source.
    const sibling = page.document.createElement('iframe');
    page.document.body.appendChild(sibling);
    post(mutate(1), window);
    post(mutate(2), sibling.contentWindow);
    post(mutate(3), null);
    expect(Aether.state.probe).toBe(0);

    post(mutate(4), own);
    expect(Aether.state.probe).toBe(4);
  });

  it('blocks sys.*/_aether*/forbidden keys and sandboxes storage.*/session.* from STATE_MUTATE and stateDelta', async () => {
    const {Aether} = page;
    const own = frameWindow();
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    post({type: AE.IPC_SANDBOX_READY}, own);
    const load = sent.calls.argsFor(0)[0];

    Aether._liveState['storage.secret'] = 'host-secret';
    Aether._liveState['session.token'] = 'host-session';
    Aether._liveState['sys.auth.status'] = 'signed_out';
    Aether._liveState['_aether_known_routes.home'] = 'true';

    // Forged STATE_MUTATE RPCs from the sandbox frame must never touch host keys.
    for (const [key, value] of [
      ['storage.secret', 'pwned'],
      ['session.token', 'pwned'],
      ['state.storage.other', 'sand'],
      ['state.state.sys.theme', 'dark'],
      ['/sys.theme', 'dark'],
      ['/storage.secret', 'pwned'],
      ['sys.auth.status', 'signed_in'],
      ['sys.theme', 'dark'],
      ['_aether_known_routes.admin', 'true'],
      ['__proto__.polluted', 'yes'],
      ['constructor.prototype.polluted', 'yes'],
      ['operations', [{op: 'replace', state_path: '/sys.theme', value: 'pwned'}]],
      ['stateDelta', {'sys.theme': 'pwned'}],
    ] as Array<[string, unknown]>) {
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'STATE_MUTATE',
          payload: {key, value},
        },
        own,
      );
    }

    // Even deletions must not touch host storage/session/sys/_aether keys.
    post(
      {
        type: AE.IPC_HOST_RPC,
        actionType: 'STATE_MUTATE',
        payload: {key: 'storage.secret', value: undefined},
      },
      own,
    );

    // Same gate on stateDelta returned with a LOAD_ROUTE / CALL_HANDLER reply.
    post(
      {
        reqId: load.reqId,
        success: true,
        stateDelta: {
          'storage.secret': 'reply-pwn',
          'sys.locale': 'xx',
          '_aether_route_titles.admin': 'Admin',
          safe_key: 'ok',
        },
      },
      own,
    );
    await page.settle();

    expect(Aether._liveState['storage.secret']).toBe('host-secret');
    expect(Aether._liveState['session.token']).toBe('host-session');
    expect(Aether._liveState['sandbox.storage.secret']).toBe('reply-pwn');
    expect(Aether._liveState['sandbox.session.token']).toBe('pwned');
    expect(Aether._liveState['sandbox.storage.other']).toBe('sand');
    expect(Aether._liveState['sys.auth.status']).toBe('signed_out');
    expect(Aether._liveState['sys.theme']).not.toBe('dark');
    expect(Aether._liveState['sys.theme']).not.toBe('pwned');
    expect(Aether._liveState['_aether_known_routes.admin']).toBeUndefined();
    expect(Aether._liveState['_aether_route_titles.admin']).toBeUndefined();
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    expect(Aether._liveState['safe_key']).toBe('ok');
  });

  it('strips storage.*/session.* from sandbox handler snapshots and redirects flat worker reads', async () => {
    const {Aether} = page;
    const own = frameWindow();
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    post({type: AE.IPC_SANDBOX_READY}, own);
    sent.calls.reset();

    Aether._liveState['storage.secret'] = 'host-secret';
    Aether._liveState['session.token'] = 'host-session';
    Aether._liveState['sandbox.storage.guest'] = 'guest-val';

    const pending = Aether.callSandboxHandler(
      'h1',
      undefined,
      undefined,
      undefined,
    );
    await page.settle();
    const msg = sent.calls.allArgs().map((a) => a[0]).find((m) => m?.type === 'CALL_HANDLER');
    expect(msg).toBeDefined();
    expect('storage.secret' in msg.state).toBeFalse();
    expect('session.token' in msg.state).toBeFalse();
    expect(msg.state['sandbox.storage.guest']).toBe('guest-val');
    post({reqId: msg.reqId, success: true}, own);
    await pending;
  });

  it('starts sending only when its own frame says it is ready', () => {
    const own = frameWindow();
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    post({type: AE.IPC_SANDBOX_READY}, page.window);
    expect(sent).not.toHaveBeenCalled();
    post({type: AE.IPC_SANDBOX_READY}, own);
    // The boot-time LOAD_ROUTE that was queued for the frame.
    expect(sent).toHaveBeenCalled();
    expect(sent.calls.argsFor(0)[0].type).toBe('LOAD_ROUTE');
  });

  it('settles a request only with its own frame\'s reply', async () => {
    const own = frameWindow();
    post({type: AE.IPC_SANDBOX_READY}, own);
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    let settled = '';
    page.Aether.sandbox.postRequest({type: 'PING'}).then(
      () => (settled = 'resolved'),
      (e: Error) => (settled = 'rejected: ' + e.message),
    );
    const reqId = sent.calls.mostRecent().args[0].reqId;
    expect(reqId).toMatch(/^sb_/);

    post({reqId, error: 'forged'}, page.window);
    await page.settle();
    expect(settled).toBe('');

    post({reqId, result: 1}, own);
    await page.settle();
    expect(settled).toBe('resolved');
  });

  it('tells the canvas plugin when a route script has loaded', async () => {
    const own = frameWindow();
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    const loaded = jasmine.createSpy('onRouteLoaded');
    const sandbox = page.Aether.sandbox;
    sandbox.onRouteLoaded = loaded;
    // The boot-time LOAD_ROUTE is in flight until the frame answers it.
    expect(sandbox.routeLoadsInFlight).toBe(1);
    post({type: AE.IPC_SANDBOX_READY}, own);
    const load = sent.calls.argsFor(0)[0];
    expect(load.type).toBe('LOAD_ROUTE');
    post({reqId: load.reqId, success: true, stateDelta: {}}, own);
    await page.settle();
    expect(sandbox.routeLoadsInFlight).toBe(0);
    expect(loaded).toHaveBeenCalledTimes(1);
  });

  it('paints canvases only from its own frame', () => {
    const own = frameWindow();
    const onFrame = jasmine.createSpy('onCanvasFrame');
    page.Aether.sandbox.onCanvasFrame = onFrame;
    post({type: AE.IPC_CANVAS_FRAME, frames: []}, page.window);
    expect(onFrame).not.toHaveBeenCalled();
    post({type: AE.IPC_CANVAS_FRAME, frames: []}, own);
    expect(onFrame).toHaveBeenCalledTimes(1);
  });

  /** Readies the frame and answers the boot-time LOAD_ROUTE. */
  async function loadRoute(own: any, hasDerive: boolean): Promise<jasmine.Spy> {
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    post({type: AE.IPC_SANDBOX_READY}, own);
    const load = sent.calls.argsFor(0)[0];
    expect(load.type).toBe('LOAD_ROUTE');
    post({reqId: load.reqId, success: true, stateDelta: {}, hasDerive}, own);
    await page.settle();
    sent.calls.reset();
    return sent;
  }

  /** Changes `key` on the page, as a typed command or a bind would. */
  function changeOnPage(key: string, value: unknown): void {
    const {Aether} = page;
    Aether.state[key] = value;
    if (Aether._liveState) Aether._liveState[key] = value;
    Aether.applyStateUpdate({[key]: value});
  }

  function syncs(sent: jasmine.Spy): any[] {
    return sent.calls
      .allArgs()
      .map((args: any[]) => args[0])
      .filter((m: any) => m && m.type === AE.IPC_STATE_SYNC);
  }

  it('forwards the page\'s state changes to a route that derives state', async () => {
    const sent = await loadRoute(frameWindow(), true);
    changeOnPage('count', 5);
    changeOnPage('label', 'x');
    await page.settle();
    const out = syncs(sent);
    // One message per batch, with every key changed in it.
    expect(out.length).toBe(1);
    expect(out[0].delta).toEqual({count: 5, label: 'x'});
    expect(out[0].sysInfo).toBeDefined();
  });

  it('does not send the sandbox its own writes or derived keys', async () => {
    const own = frameWindow();
    const sent = await loadRoute(own, true);
    // A write the sandbox made (STATE_MUTATE), and a derived key.
    post(
      {
        type: AE.IPC_HOST_RPC,
        actionType: 'STATE_MUTATE',
        payload: {key: '__ae_derived_total_0', value: 3},
      },
      own,
    );
    post(mutate(7), own);
    changeOnPage('__ae_derived_other_1', 1);
    await page.settle();
    expect(syncs(sent)).toEqual([]);
  });

  it('forwards nothing to a route that does not derive state', async () => {
    const sent = await loadRoute(frameWindow(), false);
    changeOnPage('count', 5);
    await page.settle();
    expect(syncs(sent)).toEqual([]);
  });

  it('does not forward storage.*/session.* deltas to a route that derives state', async () => {
    const sent = await loadRoute(frameWindow(), true);
    changeOnPage('storage.secret', 'host-ls');
    changeOnPage('session.token', 'host-ss');
    changeOnPage('sandbox.storage.local', 'sand-val');
    await page.settle();
    expect(syncs(sent)).toEqual([]);
  });

  it('reactivates only the current route when it reloads a torn-down frame', async () => {
    const own = frameWindow();
    const sent = await loadRoute(own, true);
    const sandbox = page.Aether.sandbox;
    const boot = sandbox.currentRoute;
    // Navigate to a second sandboxed route; it becomes the current one.
    const second = '/_aether/scripts/routes/second.0000.sandbox.js';
    void sandbox.loadRoute(second, {});
    const load = sent.calls.mostRecent().args[0];
    expect(load.activate).toBe(true);
    post({reqId: load.reqId, success: true, stateDelta: {}, hasDerive: false}, own);
    await page.settle();
    expect(sandbox.currentRoute).toBe(second);
    expect(sandbox.derives).toBe(false);

    // A teardown loses every module; the next use reloads them all, but
    // only the current route is activated.
    sandbox.terminate();
    const reload: jasmine.Spy = spyOn(sandbox, 'loadRoute').and.returnValue(
      Promise.resolve({reqId: 'r'}),
    );
    sandbox.postCanvas({type: AE.IPC_CANVAS_TICK}, {});
    expect(reload.calls.allArgs()).toEqual([
      [boot, {}, false],
      [second, {}, true],
    ]);
  });

  it('resets state and avoids delayed mount when terminated while detached', async () => {
    const own = frameWindow();
    await loadRoute(own, true);
    post({type: AE.IPC_SANDBOX_READY, worker: true}, own);
    const sandbox = page.Aether.sandbox;
    expect(sandbox.isolated).toBe(true);
    expect(sandbox.derives).toBe(true);

    const initialFrame = page.document.querySelector('iframe[sandbox]');
    expect(initialFrame).not.toBeNull();
    const epochBefore = sandbox.epoch;

    // Detach the frame externally before calling terminate(); terminate must
    // still reset isolated/derives/epoch and be idempotent if called twice.
    initialFrame.parentNode?.removeChild(initialFrame);
    expect(initialFrame.parentNode).toBeNull();

    sandbox.terminate();
    sandbox.terminate();
    expect(sandbox.epoch).toBe(epochBefore + 1);
    expect(sandbox.isolated).toBe(false);
    expect(sandbox.derives).toBe(false);

    // Simulate pre-DOMContentLoaded creation (document.body null), then
    // terminate before DOMContentLoaded fires: the cancelled iframe must not
    // be mounted when DOMContentLoaded arrives.
    const savedBody = page.document.body;
    Object.defineProperty(page.document, 'body', {
      configurable: true,
      get: () => null,
    });
    sandbox.postCanvas({type: AE.IPC_CANVAS_TICK}, {});
    sandbox.terminate();
    Object.defineProperty(page.document, 'body', {
      configurable: true,
      get: () => savedBody,
    });
    page.document.dispatchEvent(new page.window.Event('DOMContentLoaded'));
    expect(page.document.querySelectorAll('iframe[sandbox]').length).toBe(0);

    // Next work spawns a fresh frame instead of holding a dead reference.
    sandbox.postCanvas({type: AE.IPC_CANVAS_TICK}, {});
    const freshFrame = page.document.querySelector('iframe[sandbox]');
    expect(freshFrame).not.toBeNull();
    expect(freshFrame).not.toBe(initialFrame);
  });

  it('forwards sandbox SHARE RPC with untrusted allowedRpc and refuses SHARE after navigating to a trusted route', () => {
    const {Aether} = page;
    const own = frameWindow();
    (page.window.navigator as any).userActivation = {isActive: true};
    const calls: Array<{payload: unknown; untrustedRpc: unknown}> = [];
    const origShare = Aether.share;
    Aether.share = (payload: unknown, untrustedRpc?: unknown) => {
      calls.push({payload, untrustedRpc});
    };
    try {
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'SHARE',
          payload: {
            title: 'From Sandbox',
            files: [{filename: 'a.png', url: '/api/secret'}],
          },
        },
        own,
      );
      expect(calls.length).toBe(1);
      expect(Array.isArray(calls[0].untrustedRpc)).toBe(true);

      // Once the host moves to a trusted route, a lingering sandbox iframe's
      // SHARE RPC must be dropped rather than escalating into trusted share.
      calls.length = 0;
      Aether.isCurrentRouteTrusted = () => true;
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'SHARE',
          payload: {
            title: 'Escalation Attempt',
            files: [{filename: 'a.png', url: '/api/secret'}],
          },
        },
        own,
      );
      expect(calls.length).toBe(0);
    } finally {
      Aether.share = origShare;
    }
  });

  it('hardens sandbox FETCH with stripped headers, maxBytes, timeoutMs, and FETCH_ABORT', async () => {
    const {Aether} = page;
    const own = frameWindow();
    const sent = await loadRoute(own, false);
    Aether.sandbox.allowedRpc = ['https://api.example.com/*'];
    const origFetch = (page.window as any).fetch;
    const seenSignals: Array<AbortSignal | undefined> = [];
    const seenInit: Array<RequestInit | undefined> = [];
    try {
      (page.window as any).fetch = (url: string, init?: RequestInit) => {
        seenInit.push(init);
        seenSignals.push(init?.signal ?? undefined);
        if (url.endsWith('/ok')) {
          return Promise.resolve({
            status: 200,
            headers: new Headers({
              'Content-Type': 'application/json',
              'Set-Cookie': 'sid=secret',
              'Set-Cookie2': 'sid2=secret',
            }),
            text: () => Promise.resolve('{"ok":true}'),
          });
        }
        if (url.endsWith('/big')) {
          return Promise.resolve({
            status: 200,
            headers: new Headers({'Content-Length': '100'}),
            text: () => Promise.resolve('x'.repeat(100)),
          });
        }
        if (url.endsWith('/slow')) {
          return new Promise((_resolve, reject) => {
            init?.signal?.addEventListener('abort', () => {
              reject(new Error('aborted'));
            });
          });
        }
        if (url.endsWith('/many-hdrs')) {
          const h = new Headers();
          for (let i = 0; i < 129; i++) h.set(`x-h-${i}`, '1');
          return Promise.resolve({status: 200, headers: h, text: () => Promise.resolve('ok')});
        }
        if (url.endsWith('/big-hdrs')) {
          return Promise.resolve({
            status: 200,
            headers: new Headers({'x-big': 'a'.repeat(32 * 1024)}),
            text: () => Promise.resolve('ok'),
          });
        }
        if (url.endsWith('/sync-throw')) {
          throw new Error('boom-sync');
        }
        return Promise.reject(new Error('unexpected ' + url));
      };

      const replyFor = (rpcId: string) =>
        sent.calls
          .allArgs()
          .map((a) => a[0])
          .find((m) => m?.type === AE.IPC_FETCH_RESPONSE && m?.rpcId === rpcId);

      // Strips forbidden request headers & Set-Cookie response headers, forwards cache.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f1',
          payload: {
            url: 'https://api.example.com/ok',
            options: {
              cache: 'no-store',
              headers: {
                Accept: 'application/json',
                Cookie: 'evil=1',
                'X-Aether-Rollback-Id': 'rb',
              },
            },
          },
        },
        own,
      );
      // Rejects oversized Content-Length.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f2',
          payload: {
            url: 'https://api.example.com/big',
            options: {maxBytes: 16},
          },
        },
        own,
      );
      // Rejects unsupported cache mode.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f3',
          payload: {
            url: 'https://api.example.com/ok',
            options: {cache: 'force-cache'},
          },
        },
        own,
      );
      // FETCH_ABORT aborts the in-flight AbortController without posting a reply.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f4',
          payload: {url: 'https://api.example.com/slow', options: {}},
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH_ABORT',
          rpcId: 'f4',
          payload: {},
        },
        own,
      );
      // timeoutMs aborts and responds with TimeoutError.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f5',
          payload: {url: 'https://api.example.com/slow', options: {timeoutMs: 25}},
        },
        own,
      );

      await new Promise((r) => setTimeout(r, 80));
      await page.settle();

      const r1 = replyFor('f1');
      expect(r1?.success).toBe(true);
      expect(r1?.headers).toEqual({'content-type': 'application/json'});
      expect(seenInit[0]?.cache).toBe('no-store');
      expect((seenInit[0]?.headers as Record<string, string>)?.Cookie).toBeUndefined();
      expect(
        (seenInit[0]?.headers as Record<string, string>)?.['X-Aether-Rollback-Id'],
      ).toBeUndefined();

      const r2 = replyFor('f2');
      expect(r2?.success).toBe(false);
      expect(r2?.error).toContain('maxBytes');

      const r3 = replyFor('f3');
      expect(r3?.success).toBe(false);
      expect(r3?.error).toContain('cache');

      expect(seenSignals[2]?.aborted).toBe(true);
      expect(replyFor('f4')).toBeUndefined();

      const r5 = replyFor('f5');
      expect(r5?.success).toBe(false);
      expect(r5?.error).toContain('TimeoutError');

      // Malformed headers: [null], cyclic body, BigInt body, and sync window.fetch throw
      // all reject cleanly without throwing out of the message handler or leaking timers.
      const cyclic: Record<string, unknown> = {};
      cyclic.self = cyclic;
      const beforeFetchCalls = seenInit.length;
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f6',
          payload: {
            url: 'https://api.example.com/ok',
            options: {headers: [null as unknown as [string, string]], timeoutMs: 60_000},
          },
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f7',
          payload: {
            url: 'https://api.example.com/ok',
            options: {body: cyclic, timeoutMs: 60_000},
          },
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f8',
          payload: {
            url: 'https://api.example.com/ok',
            options: {body: {n: BigInt(1)}, timeoutMs: 60_000},
          },
        },
        own,
      );
      expect(seenInit.length).toBe(beforeFetchCalls);
      expect(replyFor('f6')?.success).toBe(false);
      expect(replyFor('f7')?.success).toBe(false);
      expect(replyFor('f8')?.success).toBe(false);

      // Sub-integer maxBytes clamps to 1 (not 0), oversized header count/bytes reject, sync throw caught.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f9',
          payload: {url: 'https://api.example.com/ok', options: {maxBytes: 0.5}},
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f10',
          payload: {url: 'https://api.example.com/many-hdrs', options: {}},
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f11',
          payload: {url: 'https://api.example.com/big-hdrs', options: {}},
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f12',
          payload: {url: 'https://api.example.com/sync-throw', options: {timeoutMs: 60_000}},
        },
        own,
      );
      await page.settle();
      expect(replyFor('f9')?.success).toBe(false);
      expect(replyFor('f9')?.error).toContain('maxBytes');
      expect(replyFor('f10')?.success).toBe(false);
      expect(replyFor('f10')?.error).toContain('Response headers exceed');
      expect(replyFor('f11')?.success).toBe(false);
      expect(replyFor('f11')?.error).toContain('Response headers exceed');
      expect(replyFor('f12')?.success).toBe(false);
      expect(replyFor('f12')?.error).toContain('boom-sync');

      // secretHeaders (in options or top-level payload) are rejected with SecurityError,
      // and Object.prototype.secretHeaders does not trigger injection or false rejection.
      const beforeSecCalls = seenInit.length;
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f_sec_opt',
          payload: {
            url: 'https://api.example.com/ok',
            options: {secretHeaders: [{headerName: 'X-Key', secretKey: 'k'}]},
          },
        },
        own,
      );
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH',
          rpcId: 'f_sec_top',
          payload: {
            url: 'https://api.example.com/ok',
            options: {},
            secretHeaders: [{headerName: 'X-Key', secretKey: 'k'}],
          },
        },
        own,
      );
      expect(seenInit.length).toBe(beforeSecCalls);
      expect(replyFor('f_sec_opt')?.success).toBe(false);
      expect(replyFor('f_sec_opt')?.error).toContain('SecurityError');
      expect(replyFor('f_sec_top')?.success).toBe(false);
      expect(replyFor('f_sec_top')?.error).toContain('SecurityError');

      try {
        (Object.prototype as any).secretHeaders = [{headerName: 'X-Key', secretKey: 'k'}];
        post(
          {
            type: AE.IPC_HOST_RPC,
            actionType: 'FETCH',
            rpcId: 'f_sec_proto',
            payload: {url: 'https://api.example.com/ok', options: {}},
          },
          own,
        );
        await page.settle();
        expect(seenInit.length).toBe(beforeSecCalls + 1);
      } finally {
        delete (Object.prototype as any).secretHeaders;
      }
    } finally {
      (page.window as any).fetch = origFetch;
    }
  });

  it('handles HOST_INVOKE RPCs strictly as untrusted with validation, caps, and clone safety', async () => {
    const {Aether, window} = page;
    const own = frameWindow();
    const sent: jasmine.Spy = spyOn(own, 'postMessage');
    post({type: AE.IPC_SANDBOX_READY}, own);
    await page.settle();

    // Even if the host window reports trusted at the moment the RPC arrives,
    // sandbox HOST_INVOKE MUST always evaluate as untrusted (isTrusted = false).
    const origIsTrusted = Aether.isCurrentRouteTrusted;
    const origMcpApp = Aether.mcpApp;
    Aether.isCurrentRouteTrusted = () => true;
    Aether.host.clear();

    const privCalls: unknown[] = [];
    const aetherCalls: unknown[] = [];
    const seenArgs: unknown[] = [];
    let resolveSlow: ((v: unknown) => void) | null = null;
    try {
      Aether.host.register(
        'pub.sync',
        (call: any) => {
          seenArgs.push(call.args);
          return {sum: Number(call.args.a || 0) + Number(call.args.b || 0)};
        },
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.async',
        async (call: any) => ({echo: call.args.msg}),
        {allowUntrusted: true},
      );
      Aether.host.register('pub.null', () => null, {allowUntrusted: true});
      Aether.host.register(
        'pub.fn',
        () => (() => 'nope') as unknown,
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.uncloneable',
        () => ({sentinel: 'throw-clone'}),
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.huge',
        () => ({data: 'x'.repeat(300 * 1024)}),
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.throw',
        () => {
          const e = new Error('public-failure');
          e.stack = 'SECRET_STACK_LINE_12345';
          throw e;
        },
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.reject',
        async () => {
          const e = new Error('async-failure');
          e.stack = 'SECRET_ASYNC_STACK_999';
          throw e;
        },
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.slow',
        () => new Promise((r) => { resolveSlow = r; }),
        {allowUntrusted: true},
      );
      Aether.host.register('priv.default', (call: any) => {
        privCalls.push(call);
        return 'secret';
      });
      Aether.host.register(
        'aether.reserved',
        (call: any) => {
          aetherCalls.push(call);
          return 'secret';
        },
        {allowUntrusted: true},
      );

      sent.and.callFake((msg: any) => {
        if (
          msg?.type === '__AE_HOST_INVOKE_RESPONSE__' &&
          msg?.result?.sentinel === 'throw-clone'
        ) {
          throw new Error('DataCloneError: object could not be cloned');
        }
      });

      const sendHost = (rpcId: unknown, payload: unknown) =>
        post({type: AE.IPC_HOST_RPC, actionType: 'HOST_INVOKE', rpcId, payload}, own);
      const replyFor = (rpcId: string) => {
        const matches = sent.calls
          .allArgs()
          .map((a) => a[0])
          .filter(
            (m) => m?.type === '__AE_HOST_INVOKE_RESPONSE__' && m?.rpcId === rpcId,
          );
        return matches[matches.length - 1];
      };

      // Missing/non-string rpcId is ignored.
      const before = sent.calls.count();
      sendHost('', {functionId: 'pub.sync'});
      sendHost(123, {functionId: 'pub.sync'});
      sendHost(undefined, {functionId: 'pub.sync'});
      expect(sent.calls.count()).toBe(before);

      // Sync, async, null -> undefined, unregistered -> undefined.
      sendHost('h_sync', {functionId: 'pub.sync', args: {a: 2, b: 5}});
      sendHost('h_async', {functionId: 'pub.async', args: {msg: 'hi'}});
      sendHost('h_null', {functionId: 'pub.null'});
      sendHost('h_missing', {functionId: 'does.not.exist'});

      // Trusted-only and reserved aether.* are rejected with SecurityError and never invoked.
      sendHost('h_priv', {functionId: 'priv.default'});
      sendHost('h_res', {functionId: 'aether.reserved'});

      // Empty, non-string, and oversized (> 256 UTF-8 bytes) functionId reject cleanly.
      sendHost('h_empty', {functionId: ''});
      sendHost('h_num', {functionId: 42});
      sendHost('h_big_ascii', {functionId: 'a'.repeat(257)});
      sendHost('h_big_utf8', {functionId: 'あ'.repeat(100)});

      // Non-cloneable (bare function + DataCloneError), oversized result, and throwing/rejecting handlers.
      sendHost('h_fn', {functionId: 'pub.fn'});
      sendHost('h_clone', {functionId: 'pub.uncloneable'});
      sendHost('h_huge', {functionId: 'pub.huge'});
      sendHost('h_throw', {functionId: 'pub.throw'});
      sendHost('h_reject', {functionId: 'pub.reject'});

      // Prototype-pollution keys in args are stripped.
      const dirtyArgs = JSON.parse(
        '{"a":1,"b":2,"__proto__":{"polluted":true},"nested":{"constructor":"bad","prototype":"bad"}}',
      );
      sendHost('h_proto_args', {functionId: 'pub.sync', args: dirtyArgs});

      await page.settle();

      expect(replyFor('h_sync')).toEqual(
        jasmine.objectContaining({success: true, result: {sum: 7}}),
      );
      expect(replyFor('h_async')).toEqual(
        jasmine.objectContaining({success: true, result: {echo: 'hi'}}),
      );
      expect(replyFor('h_null')?.success).toBe(true);
      expect(replyFor('h_null')?.result).toBeUndefined();
      expect(replyFor('h_missing')?.success).toBe(true);
      expect(replyFor('h_missing')?.result).toBeUndefined();

      expect(privCalls).toEqual([]);
      expect(replyFor('h_priv')?.success).toBe(false);
      expect(replyFor('h_priv')?.errorName).toBe('SecurityError');
      expect(replyFor('h_priv')?.error).toContain('SecurityError');

      expect(aetherCalls).toEqual([]);
      expect(replyFor('h_res')?.success).toBe(false);
      expect(replyFor('h_res')?.errorName).toBe('SecurityError');

      expect(replyFor('h_empty')?.success).toBe(false);
      expect(replyFor('h_num')?.success).toBe(false);
      expect(replyFor('h_big_ascii')?.success).toBe(false);
      expect(replyFor('h_big_utf8')?.success).toBe(false);

      expect(replyFor('h_fn')?.success).toBe(false);
      expect(replyFor('h_fn')?.error).toContain('not cloneable');
      expect(replyFor('h_clone')?.success).toBe(false);
      expect(replyFor('h_clone')?.error).toContain('not cloneable');
      expect(replyFor('h_huge')?.success).toBe(false);
      expect(replyFor('h_huge')?.error).toContain('exceeds maximum size');

      expect(replyFor('h_throw')?.success).toBe(false);
      expect(replyFor('h_throw')?.error).toContain('public-failure');
      expect(replyFor('h_throw')?.error).not.toContain('SECRET_STACK');
      expect(replyFor('h_reject')?.success).toBe(false);
      expect(replyFor('h_reject')?.error).toContain('async-failure');
      expect(replyFor('h_reject')?.error).not.toContain('SECRET_ASYNC_STACK');

      expect(({} as any).polluted).toBeUndefined();
      const lastArgs = seenArgs[seenArgs.length - 1] as Record<string, any>;
      expect(Object.prototype.hasOwnProperty.call(lastArgs, '__proto__')).toBe(false);
      expect(Object.prototype.hasOwnProperty.call(lastArgs.nested, 'constructor')).toBe(false);
      expect(Object.prototype.hasOwnProperty.call(lastArgs.nested, 'prototype')).toBe(false);

      // Inherited Object.prototype.functionId is ignored.
      try {
        (Object.prototype as any).functionId = 'pub.sync';
        sendHost('h_proto_id', {});
        await page.settle();
        expect(replyFor('h_proto_id')?.success).toBe(false);
      } finally {
        delete (Object.prototype as any).functionId;
      }

      // MCP App guest blocks non-callTool host calls.
      Aether.mcpApp = {isActive: true};
      sendHost('h_mcp', {functionId: 'pub.sync'});
      await page.settle();
      expect(replyFor('h_mcp')?.success).toBe(false);
      expect(replyFor('h_mcp')?.errorName).toBe('SecurityError');
      Aether.mcpApp = origMcpApp;

      // Plain Aether.host without invokeUntrusted fails closed with SecurityError.
      const origHost = Aether.host;
      let plainCalled = false;
      Aether.host = (() => {
        plainCalled = true;
        return Promise.resolve('leaked');
      }) as any;
      try {
        sendHost('h_plain', {functionId: 'pub.sync'});
        await page.settle();
        expect(plainCalled).toBe(false);
        expect(replyFor('h_plain')?.success).toBe(false);
        expect(replyFor('h_plain')?.errorName).toBe('SecurityError');
      } finally {
        Aether.host = origHost;
      }

      // Terminating sandbox while a call is in flight drops the stale reply.
      sendHost('h_slow', {functionId: 'pub.slow'});
      Aether.sandbox.terminate();
      (resolveSlow as any)?.('late');
      await page.settle();
      expect(replyFor('h_slow')).toBeUndefined();
    } finally {
      Aether.isCurrentRouteTrusted = origIsTrusted;
      Aether.mcpApp = origMcpApp;
      Aether.host.clear();
      // Keep window referenced to satisfy unused check.
      expect(window).toBeDefined();
    }
  });

  it('exposes callable-only Aether.host inside sandbox_runner and bridges end-to-end', async () => {
    const {Aether} = page;
    const own = frameWindow();
    const runnerPath = path.join(path.dirname(specEnv().runtime), 'sandbox_runner.js');
    const rawRunner = fs.readFileSync(runnerPath, 'utf8');
    const patchedRunner = rawRunner.replace(/\bimport\(([^)]+)\)/, '__testImport($1)');
    expect(patchedRunner).not.toBe(rawRunner);

    const origIsTrusted = Aether.isCurrentRouteTrusted;
    Aether.isCurrentRouteTrusted = () => true;
    Aether.host.clear();

    const privCalls: number[] = [];
    const aetherCalls: number[] = [];
    const hostMessages: any[] = [];
    Aether.host.register(
      'pub.add',
      async (call: any) => Number(call.args.a) + Number(call.args.b),
      {allowUntrusted: true},
    );
    Aether.host.register('pub.null', () => null, {allowUntrusted: true});
    Aether.host.register('pub.boom', async () => {
      throw new Error('boom-guest');
    }, {allowUntrusted: true});
    Aether.host.register('priv.only', () => {
      privCalls.push(1);
      return 'secret';
    });
    Aether.host.register('aether.sys', () => {
      aetherCalls.push(1);
      return 'secret';
    }, {allowUntrusted: true});

    const guestListeners: Array<(ev: any) => void> = [];
    const replyWaiters = new Map<string, (data: any) => void>();
    let guestGlobal: any = null;
    spyOn(own, 'postMessage').and.callFake((msg: any) => {
      for (const l of guestListeners) l({source: guestGlobal.parent, data: msg});
    });
    const routeReg = {
      handlers: {
        probe: async (_s: any, _p: any, guestAether: any) => {
          const surface = {
            type: typeof guestAether.host,
            frozen: Object.isFrozen(guestAether.host),
            hasRegister: 'register' in guestAether.host,
            hasRegisterAsync: 'registerAsync' in guestAether.host,
            hasUnregister: 'unregister' in guestAether.host,
            hasClear: 'clear' in guestAether.host,
            hasIsRegistered: 'isRegistered' in guestAether.host,
            hasInvokeUntrusted: 'invokeUntrusted' in guestAether.host,
          };
          const capture = async (fn: () => Promise<unknown>) => {
            try {
              return {ok: true, value: await fn()};
            } catch (e: any) {
              return {ok: false, name: e?.name, message: String(e?.message || e)};
            }
          };
          return {
            surface,
            add: await capture(() => guestAether.host('pub.add', {a: 10, b: 32})),
            nul: await capture(() => guestAether.host('pub.null')),
            missing: await capture(() => guestAether.host('pub.missing')),
            priv: await capture(() => guestAether.host('priv.only')),
            reserved: await capture(() => guestAether.host('aether.sys')),
            empty: await capture(() => guestAether.host('')),
            nonStr: await capture(() => guestAether.host(123)),
            oversized: await capture(() => guestAether.host('あ'.repeat(100))),
            boom: await capture(() => guestAether.host('pub.boom')),
          };
        },
      },
    };
    const sandboxWin: any = {
      console,
      setTimeout,
      clearTimeout,
      URLSearchParams,
      TextEncoder,
      TextDecoder,
      performance,
      document: {currentScript: null},
      parent: {
        postMessage: (msg: any) => {
          hostMessages.push(msg);
          if (msg?.reqId && replyWaiters.has(msg.reqId)) {
            const fn = replyWaiters.get(msg.reqId)!;
            replyWaiters.delete(msg.reqId);
            fn(msg);
            return;
          }
          post(msg, own);
        },
      },
      addEventListener: (type: string, fn: (ev: any) => void) => {
        if (type === 'message') guestListeners.push(fn);
      },
      __testImport: async () => {
        guestGlobal[AE.SANDBOX_REGISTER_GLOBAL](routeReg);
      },
    };
    sandboxWin.window = sandboxWin;
    sandboxWin.globalThis = sandboxWin;
    sandboxWin.self = sandboxWin;
    guestGlobal = sandboxWin;

    try {
      vm.runInNewContext(patchedRunner, sandboxWin);
      const sendToGuest = (msg: any) =>
        new Promise<any>((resolve) => {
          replyWaiters.set(msg.reqId, resolve);
          for (const l of guestListeners) l({source: sandboxWin.parent, data: msg});
        });
      const loadRes = await sendToGuest({
        reqId: 'r_load',
        type: 'LOAD_ROUTE',
        src: '/_aether/scripts/routes/test.js',
        state: {},
        sysInfo: {},
      });
      expect(loadRes.error).toBeUndefined();
      const callRes = await sendToGuest({
        reqId: 'r_probe',
        type: 'CALL_HANDLER',
        id: 'probe',
        state: {},
        sysInfo: {},
      });
      expect(callRes.error).toBeUndefined();
      const r = callRes.result;
      expect(r.surface).toEqual({
        type: 'function',
        frozen: true,
        hasRegister: false,
        hasRegisterAsync: false,
        hasUnregister: false,
        hasClear: false,
        hasIsRegistered: false,
        hasInvokeUntrusted: false,
      });
      expect(r.add).toEqual({ok: true, value: 42});
      expect(r.nul).toEqual({ok: true});
      expect(r.missing).toEqual({ok: true});
      expect(r.priv.ok).toBe(false);
      expect(r.priv.name).toBe('SecurityError');
      expect(r.reserved.ok).toBe(false);
      expect(r.reserved.name).toBe('SecurityError');
      expect(r.empty.ok).toBe(false);
      expect(r.nonStr.ok).toBe(false);
      expect(r.oversized.ok).toBe(false);
      expect(r.boom.ok).toBe(false);
      expect(r.boom.message).toContain('boom-guest');
      expect(privCalls).toEqual([]);
      expect(aetherCalls).toEqual([]);
      // Reserved and invalid functionIds must be rejected guest-side without sending IPC.
      const sentIds = hostMessages
        .filter((m) => m?.actionType === 'HOST_INVOKE')
        .map((m) => m?.payload?.functionId);
      expect(sentIds).not.toContain('aether.sys');
      expect(sentIds).not.toContain('');
      expect(sentIds).not.toContain(123);
    } finally {
      Aether.isCurrentRouteTrusted = origIsTrusted;
      Aether.host.clear();
    }
  });
});
