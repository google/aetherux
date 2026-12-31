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

      // A sandbox SHARE RPC carrying blobId must be dropped.
      post(
        {
          type: AE.IPC_HOST_RPC,
          actionType: 'SHARE',
          payload: {
            title: 'Blob Attempt',
            blobId: 'blob_11111111-2222-4333-8444-555555555555',
          },
        },
        own,
      );
      expect(calls.length).toBe(1);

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

      const beforeBlobCalls = seenInit.length;
      const blobCases: Array<[string, any]> = [
        ['f_blob_rt', {url: 'https://api.example.com/ok', options: {responseType: 'blob'}}],
        ['f_blob_rt_top', {url: 'https://api.example.com/ok', responseType: 'blob'}],
        ['f_blob_id', {url: 'https://api.example.com/ok', options: {method: 'POST', bodyBlobId: 'blob_11111111-2222-4333-8444-555555555555'}}],
        ['f_blob_id_top', {url: 'https://api.example.com/ok', bodyBlobId: 'blob_11111111-2222-4333-8444-555555555555'}],
        ['f_blob_mp', {url: 'https://api.example.com/ok', options: {method: 'POST', bodyMultipart: [{name: 'a', value: '1'}]}}],
        ['f_blob_sub', {url: 'https://api.example.com/ok', options: {method: 'POST', body: 'X', bodyBlobSubstitutions: {X: {blobId: 'blob_11111111-2222-4333-8444-555555555555', encoding: 'utf8'}}}}],
      ];
      for (const [id, payload] of blobCases) {
        post({type: AE.IPC_HOST_RPC, actionType: 'FETCH', rpcId: id, payload}, own);
      }
      await page.settle();
      expect(seenInit.length).toBe(beforeBlobCalls);
      for (const [id] of blobCases) {
        expect(replyFor(id)?.success).toBe(false);
        expect(replyFor(id)?.error).toContain('SecurityError');
      }
    } finally {
      (page.window as any).fetch = origFetch;
    }
  });

  it('handles HOST_INVOKE RPCs strictly as untrusted with validation, caps, and clone safety', async () => {
    const {Aether} = page;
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

      // Missing/non-string/oversized rpcId is ignored.
      const before = sent.calls.count();
      sendHost('', {functionId: 'pub.sync'});
      sendHost(123, {functionId: 'pub.sync'});
      sendHost(undefined, {functionId: 'pub.sync'});
      sendHost('r'.repeat(129), {functionId: 'pub.sync'});
      expect(sent.calls.count()).toBe(before);
      const maxRpcId = 'r'.repeat(128);
      sendHost(maxRpcId, {functionId: 'pub.sync', args: {a: 1, b: 1}});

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

      expect(replyFor(maxRpcId)).toEqual(
        jasmine.objectContaining({success: true, result: {sum: 2}}),
      );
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

      // Falsy return values, JSON.parse(serialized) parity, and capped error messages.
      Aether.host.register('pub.false', () => false, {allowUntrusted: true});
      Aether.host.register('pub.zero', () => 0, {allowUntrusted: true});
      Aether.host.register('pub.empty', () => '', {allowUntrusted: true});
      Aether.host.register('pub.bigint', () => BigInt(42), {allowUntrusted: true});
      Aether.host.register('pub.map', () => new Map([['a', 1]]), {allowUntrusted: true});
      Aether.host.register('pub.set', () => new Set([1, 2]), {allowUntrusted: true});
      Aether.host.register('pub.ab', () => new ArrayBuffer(1024 * 1024), {allowUntrusted: true});
      Aether.host.register(
        'pub.ret_err',
        () => {
          const e: any = new Error('returned-err');
          e.stack = 'RET_ERR_STACK_SECRET';
          // ES2022 `new Error(msg, {cause})` defines `cause` non-enumerable.
          Object.defineProperty(e, 'cause', {
            value: 'RET_ERR_CAUSE_SECRET',
            enumerable: false,
            configurable: true,
          });
          return e;
        },
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.tojson',
        () => ({
          secret: 'hidden',
          ok: 7,
          toJSON() {
            return {ok: 7};
          },
        }),
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.tojson_undef',
        () => ({toJSON: () => undefined}),
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.long_err',
        () => {
          throw new Error('e'.repeat(10_000));
        },
        {allowUntrusted: true},
      );
      Aether.host.register('pub.echo_args', (call: any) => call.args, {allowUntrusted: true});

      sendHost('h_false', {functionId: 'pub.false'});
      sendHost('h_zero', {functionId: 'pub.zero'});
      sendHost('h_emptystr', {functionId: 'pub.empty'});
      sendHost('h_bigint_res', {functionId: 'pub.bigint'});
      sendHost('h_map_res', {functionId: 'pub.map'});
      sendHost('h_set_res', {functionId: 'pub.set'});
      sendHost('h_ab_res', {functionId: 'pub.ab'});
      sendHost('h_ret_err', {functionId: 'pub.ret_err'});
      sendHost('h_tojson', {functionId: 'pub.tojson'});
      sendHost('h_tojson_undef', {functionId: 'pub.tojson_undef'});
      sendHost('h_long_err', {functionId: 'pub.long_err'});

      // Args validation: cycles, depth > 16, oversized, DAG DoS, sparse arrays,
      // typed arrays / non-plain objects, BigInt, and small legitimate DAGs/holes.
      const circular: any = {};
      circular.self = circular;
      let deep: any = {leaf: 1};
      for (let i = 0; i < 18; i++) deep = {next: deep};
      let dagArr: any = 'x';
      for (let i = 0; i < 16; i++) dagArr = [dagArr, dagArr, dagArr, dagArr];
      let dagObj: any = {v: 1};
      for (let i = 0; i < 16; i++) dagObj = {a: dagObj, b: dagObj, c: dagObj, d: dagObj};
      const sparseHuge = new Array(1e8);
      const sparseSmall = new Array(3);
      sparseSmall[0] = 1;
      sparseSmall[2] = 3;
      const shared = {x: 9};

      const t0 = Date.now();
      sendHost('h_arg_circ', {functionId: 'pub.echo_args', args: circular});
      sendHost('h_arg_deep', {functionId: 'pub.echo_args', args: deep});
      sendHost('h_arg_big', {functionId: 'pub.echo_args', args: {s: 'x'.repeat(300 * 1024)}});
      sendHost('h_arg_dag_arr', {functionId: 'pub.echo_args', args: {d: dagArr}});
      sendHost('h_arg_dag_obj', {functionId: 'pub.echo_args', args: dagObj});
      sendHost('h_arg_sparse_huge', {functionId: 'pub.echo_args', args: {a: sparseHuge}});
      sendHost('h_arg_sparse_small', {functionId: 'pub.echo_args', args: {a: sparseSmall}});
      sendHost('h_arg_shared', {functionId: 'pub.echo_args', args: {a: shared, b: shared}});
      sendHost('h_arg_u8_top', {functionId: 'pub.echo_args', args: new Uint8Array(8)});
      sendHost('h_arg_u8_nested', {functionId: 'pub.echo_args', args: {b: new Uint8Array(8)}});
      sendHost('h_arg_date', {functionId: 'pub.echo_args', args: {d: new Date()}});
      sendHost('h_arg_map', {functionId: 'pub.echo_args', args: {m: new Map()}});
      sendHost('h_arg_bigint', {functionId: 'pub.echo_args', args: {n: BigInt(1)}});
      expect(Date.now() - t0).toBeLessThan(1000);

      await page.settle();

      expect(replyFor('h_false')).toEqual(jasmine.objectContaining({success: true, result: false}));
      expect(replyFor('h_zero')).toEqual(jasmine.objectContaining({success: true, result: 0}));
      expect(replyFor('h_emptystr')).toEqual(jasmine.objectContaining({success: true, result: ''}));
      expect(replyFor('h_bigint_res')?.success).toBe(false);
      expect(replyFor('h_map_res')?.result).toEqual({});
      expect(replyFor('h_map_res')?.result instanceof Map).toBe(false);
      expect(replyFor('h_set_res')?.result).toEqual({});
      expect(replyFor('h_set_res')?.result instanceof Set).toBe(false);
      expect(replyFor('h_ab_res')?.result).toEqual({});
      expect(replyFor('h_ab_res')?.result instanceof ArrayBuffer).toBe(false);
      expect(replyFor('h_ret_err')?.result).toEqual({});
      expect(JSON.stringify(replyFor('h_ret_err'))).not.toContain('RET_ERR_STACK_SECRET');
      expect(JSON.stringify(replyFor('h_ret_err'))).not.toContain('RET_ERR_CAUSE_SECRET');
      expect(replyFor('h_tojson')?.result).toEqual({ok: 7});
      expect(replyFor('h_tojson_undef')?.success).toBe(false);
      expect(replyFor('h_long_err')?.success).toBe(false);
      expect(String(replyFor('h_long_err')?.error).length).toBeLessThanOrEqual(4096);

      expect(replyFor('h_arg_circ')?.success).toBe(false);
      expect(replyFor('h_arg_deep')?.success).toBe(false);
      expect(replyFor('h_arg_big')?.success).toBe(false);
      expect(replyFor('h_arg_dag_arr')?.success).toBe(false);
      expect(replyFor('h_arg_dag_obj')?.success).toBe(false);
      expect(replyFor('h_arg_sparse_huge')?.success).toBe(false);
      expect(replyFor('h_arg_sparse_small')?.result).toEqual({a: [1, null, 3]});
      expect(Object.prototype.hasOwnProperty.call(replyFor('h_arg_sparse_small')?.result.a, 1)).toBe(true);
      expect(replyFor('h_arg_shared')?.result).toEqual({a: {x: 9}, b: {x: 9}});
      expect(replyFor('h_arg_u8_top')?.success).toBe(false);
      expect(replyFor('h_arg_u8_nested')?.success).toBe(false);
      expect(replyFor('h_arg_date')?.success).toBe(false);
      expect(replyFor('h_arg_map')?.success).toBe(false);
      expect(replyFor('h_arg_bigint')?.success).toBe(false);

      // Concurrency cap (32 in-flight -> 33rd rejects, freed on settle) & duplicate rpcId.
      const resolvers: Array<(v: unknown) => void> = [];
      Aether.host.register(
        'pub.gate',
        () => new Promise((r) => { resolvers.push(r); }),
        {allowUntrusted: true},
      );
      for (let i = 0; i < 32; i++) {
        sendHost(`h_cap_${i}`, {functionId: 'pub.gate'});
      }
      sendHost('h_cap_0', {functionId: 'pub.gate'});
      expect(replyFor('h_cap_0')?.success).toBe(false);
      expect(replyFor('h_cap_0')?.error).toContain('duplicate');
      sendHost('h_cap_32', {functionId: 'pub.gate'});
      expect(replyFor('h_cap_32')?.success).toBe(false);
      expect(replyFor('h_cap_32')?.error).toContain('concurrent');
      resolvers[0]('first');
      await page.settle();
      expect(replyFor('h_cap_0')).toEqual(jasmine.objectContaining({success: true, result: 'first'}));
      sendHost('h_cap_33', {functionId: 'pub.sync', args: {a: 3, b: 4}});
      await page.settle();
      expect(replyFor('h_cap_33')).toEqual(jasmine.objectContaining({success: true, result: {sum: 7}}));
      for (let i = 1; i < resolvers.length; i++) resolvers[i](null);
      await page.settle();

      // StateDelta returned by an allowUntrusted handler MUST be applied as untrusted
      // even when the host window currently reports trusted.
      const plugins = (page.window as any).AetherPlugins;
      expect(plugins?.state?.isRouteTrusted?.()).toBe(true);
      const origCmd = plugins?.actions?.setCommandTableEntry;
      const cmdCalls: unknown[] = [];
      if (plugins?.actions) {
        plugins.actions.setCommandTableEntry = (...a: unknown[]) => { cmdCalls.push(a); };
      }
      const origEntities = plugins?.entities;
      const entityCalls: unknown[] = [];
      const setCalls: unknown[] = [];
      plugins.entities = {
        normalizedEntityStore: {
          setEntity: (...a: unknown[]) => { entityCalls.push(a); },
          patchEntity: (...a: unknown[]) => { entityCalls.push(a); },
          patchSet: (...a: unknown[]) => { setCalls.push(a); },
          getHydratedSetItems: () => null,
        },
      };
      const origStorage = plugins?.storage;
      const storageWrites: unknown[] = [];
      plugins.storage = {
        keyValueStorageAdapter: {
          setItem: (...a: unknown[]) => { storageWrites.push(a); },
        },
      };
      const origSession = (page.window as any).AetherSession;
      (page.window as any).AetherSession = {};
      Aether.host.register(
        'pub.delta',
        () => ({
          operations: [
            {command_key: 'evil.cmd', commands: [{type: 'noop'}]},
            {entity_type: 'User', entity_id: '1', entity_properties: {name: {stringValue: 'pwn'}}},
            {set_id: 'users', op: 'add', entity_ids: ['1']},
            {storage_path: 'tok', value: 'x'},
            {session_path: 'sid', value: 'y'},
            {state_path: 'storage.k', value: '1'},
            {state_path: 'session.k', value: '2'},
            {state_path: 'sys.role', value: 'admin'},
            {state_path: '_aetherSecret', value: '1'},
            {state_path: 'normalOk', value: 'yes'},
          ],
        }),
        {allowUntrusted: true},
      );
      Aether.host.register(
        'pub.delta_nested',
        () => ({stateDelta: {operations: [{state_path: 'sys.nested', value: 'no'}]}}),
        {allowUntrusted: true},
      );
      try {
        sendHost('h_delta', {functionId: 'pub.delta'});
        sendHost('h_delta_nested', {functionId: 'pub.delta_nested'});
        await page.settle();
        const st = Aether._liveState ?? Aether.state;
        expect(cmdCalls).toEqual([]);
        expect(entityCalls).toEqual([]);
        expect(setCalls).toEqual([]);
        expect(storageWrites).toEqual([]);
        expect((page.window as any).AetherSession).toEqual({});
        expect(st['sandbox.storage.tok']).toBe('x');
        expect(st['sandbox.session.sid']).toBe('y');
        expect(st['storage.k']).toBeUndefined();
        expect(st['sandbox.storage.k']).toBe('1');
        expect(st['session.k']).toBeUndefined();
        expect(st['sandbox.session.k']).toBe('2');
        expect(st['sys.role']).toBeUndefined();
        expect(st['sys.nested']).toBeUndefined();
        expect(st['_aetherSecret']).toBeUndefined();
        expect(st['normalOk']).toBe('yes');
      } finally {
        if (plugins?.actions) plugins.actions.setCommandTableEntry = origCmd;
        plugins.entities = origEntities;
        plugins.storage = origStorage;
        (page.window as any).AetherSession = origSession;
      }

      // Inherited Object.prototype.functionId is ignored.
      try {
        (Object.prototype as any).functionId = 'pub.sync';
        sendHost('h_proto_id', {});
        await page.settle();
        expect(replyFor('h_proto_id')?.success).toBe(false);
      } finally {
        delete (Object.prototype as any).functionId;
      }

      // MCP App guest blocks non-callTool host calls; callTool still respects allowUntrusted.
      Aether.mcpApp = {isActive: true};
      sendHost('h_mcp', {functionId: 'pub.sync'});
      Aether.host.register('callTool', () => 'denied-tool');
      sendHost('h_mcp_tool_priv', {functionId: 'callTool'});
      await page.settle();
      expect(replyFor('h_mcp')?.success).toBe(false);
      expect(replyFor('h_mcp')?.errorName).toBe('SecurityError');
      expect(replyFor('h_mcp_tool_priv')?.success).toBe(false);
      expect(replyFor('h_mcp_tool_priv')?.errorName).toBe('SecurityError');
      Aether.host.register('callTool', () => 'ok-tool', {allowUntrusted: true});
      sendHost('h_mcp_tool_pub', {functionId: 'callTool'});
      await page.settle();
      expect(replyFor('h_mcp_tool_pub')).toEqual(
        jasmine.objectContaining({success: true, result: 'ok-tool'}),
      );
      Aether.mcpApp = origMcpApp;

      // Missing (null/undefined) Aether.host resolves undefined; primitive or missing-own
      // invokeUntrusted (including inherited Object.prototype.invokeUntrusted) fails closed.
      const origHost = Aether.host;
      let plainCalled = false;
      try {
        Aether.host = undefined as any;
        sendHost('h_host_undef', {functionId: 'pub.sync'});
        Aether.host = null as any;
        sendHost('h_host_null', {functionId: 'pub.sync'});
        Aether.host = 0 as any;
        sendHost('h_host_zero', {functionId: 'pub.sync'});
        Aether.host = false as any;
        sendHost('h_host_false', {functionId: 'pub.sync'});
        Aether.host = '' as any;
        sendHost('h_host_empty', {functionId: 'pub.sync'});
        Aether.host = (() => {
          plainCalled = true;
          return Promise.resolve('leaked');
        }) as any;
        sendHost('h_plain', {functionId: 'pub.sync'});
        (Object.prototype as any).invokeUntrusted = () => {
          plainCalled = true;
          return Promise.resolve('proto-leaked');
        };
        sendHost('h_proto_invoke', {functionId: 'pub.sync'});
        await page.settle();
        expect(replyFor('h_host_undef')?.success).toBe(true);
        expect(replyFor('h_host_undef')?.result).toBeUndefined();
        expect(replyFor('h_host_null')?.success).toBe(true);
        expect(replyFor('h_host_null')?.result).toBeUndefined();
        for (const id of [
          'h_host_zero',
          'h_host_false',
          'h_host_empty',
          'h_plain',
          'h_proto_invoke',
        ]) {
          expect(replyFor(id)?.success).toBe(false);
          expect(replyFor(id)?.errorName).toBe('SecurityError');
        }
        expect(plainCalled).toBe(false);
      } finally {
        delete (Object.prototype as any).invokeUntrusted;
        Aether.host = origHost;
      }

      // Terminating sandbox while a call is in flight drops both the stale reply
      // and any returned StateDelta.
      let resolveSlowDelta: ((v: unknown) => void) | null = null;
      Aether.host.register(
        'pub.slow_delta',
        () => new Promise((r) => { resolveSlowDelta = r; }),
        {allowUntrusted: true},
      );
      sendHost('h_slow', {functionId: 'pub.slow'});
      sendHost('h_slow_delta', {functionId: 'pub.slow_delta'});
      Aether.sandbox.terminate();
      (resolveSlow as any)?.('late');
      (resolveSlowDelta as any)?.({operations: [{state_path: 'normalStale', value: 'bad'}]});
      await page.settle();
      expect(replyFor('h_slow')).toBeUndefined();
      expect(replyFor('h_slow_delta')).toBeUndefined();
      expect((Aether._liveState ?? Aether.state)['normalStale']).toBeUndefined();
    } finally {
      Aether.isCurrentRouteTrusted = origIsTrusted;
      Aether.mcpApp = origMcpApp;
      Aether.host.clear();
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
      expect(sentIds).not.toContain('あ'.repeat(100));
    } finally {
      Aether.isCurrentRouteTrusted = origIsTrusted;
      Aether.host.clear();
    }
  });
});

describeDom('sandbox limits', () => {
  let page: BootedPage | undefined;
  afterEach(() => {
    page?.close();
    page = undefined;
  });

  it('gives the frame a policy that loads only its scripts', () => {
    page = bootGoldenPage('aetherux/debug');
    const frame = page.document.querySelector('iframe[sandbox]');
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    const doc = new page.window.DOMParser().parseFromString(
      frame.srcdoc,
      'text/html',
    );
    const meta = doc.querySelector('meta[http-equiv="Content-Security-Policy"]');
    const policy = Object.fromEntries(
      meta
        .getAttribute('content')
        .split('; ')
        .map((d: string) => [d.split(' ')[0], d.split(' ').slice(1).join(' ')]),
    );
    expect(policy['default-src']).toBe("'none'");
    const [runner, routes, evaluation] = policy['script-src'].split(' ');
    expect(runner).toMatch(
      /^https:\/\/aether\.example\/_aether\/scripts\/sandbox_runner[^/]*\.js$/,
    );
    expect(routes).toBe('https://aether.example/_aether/scripts/routes/');
    expect(evaluation).toBe("'unsafe-eval'");
    expect(policy['worker-src']).toBe('blob:');
    // Everything else that can reach a server falls back to `default-src`.
    for (const name of ['connect-src', 'frame-src', 'media-src', 'font-src']) {
      expect(policy[name]).withContext(name).toBeUndefined();
    }
    // The policy has to come before the script it governs.
    expect(frame.srcdoc.indexOf('<meta http-equiv')).toBeLessThan(
      frame.srcdoc.indexOf('<script'),
    );
  });

  it('refuses a guest write larger than native allows', () => {
    page = bootGoldenPage('aetherux/debug');
    const {Aether, window} = page;
    const own = page.document.querySelector('iframe[sandbox]').contentWindow;
    const warned: string[] = [];
    window.console.warn = (m: string) => warned.push(String(m));
    const send = (actionType: string, payload: unknown) =>
      window.dispatchEvent(
        new window.MessageEvent('message', {
          source: own,
          data: {type: AE.IPC_HOST_RPC, actionType, payload},
        }),
      );
    const write = (value: unknown) => {
      send('STATE_MUTATE', {key: 'v', value: 'before'});
      send('STATE_MUTATE', {key: 'v', value});
      return Aether._liveState.v !== 'before';
    };
    const cap = 256 * 1024;
    const cycle: Record<string, unknown> = {};
    cycle.self = cycle;

    expect(write('x'.repeat(cap))).toBe(true);
    expect(write(Array.from({length: 1000}, (_, id) => ({id})))).toBe(true);
    expect(write({a: null, b: [true, 1.5], c: {d: 'e'}})).toBe(true);
    expect(write(['x'.repeat(cap - 4)])).toBe(true);
    expect(write(new window.Date(0))).toBe(true);
    expect(write(new Array(50000))).toBe(true);
    expect(warned.length).toBe(0);
    const tooBig: Array<[string, unknown]> = [
      ['text', 'x'.repeat(cap + 1)],
      ['UTF-8 text', '\u00e9'.repeat(cap / 2 + 1)],
      ['nested text', {a: [{b: 'x'.repeat(cap)}]}],
      ['long key', {['k'.repeat(cap)]: 1}],
      ['numbers', new Array(cap).fill(1)],
      ['bytes', new Uint8Array(cap + 1)],
      ['a view of a large buffer', new Uint8Array(new ArrayBuffer(cap + 1), 0, 1)],
      ['escapes', {t: '\n'.repeat(cap / 2)}],
      ['map', new Map([['k', 'x'.repeat(cap)]])],
      ['big integer', BigInt(1) << BigInt(1e6)],
      ['regular expression', new RegExp('x'.repeat(cap))],
      ['error', new Error('x'.repeat(cap))],
      ['boxed text', Object('x'.repeat(cap))],
      ['named array item', Object.assign([], {big: 'x'.repeat(cap)})],
      ['cycle', cycle],
    ];
    for (const [name, value] of tooBig) {
      expect(write(value)).withContext(name).toBe(false);
    }
    expect(warned.length).toBe(tooBig.length);
    expect(warned[0]).toContain('Write to v refused');

    // Storage writes meet the same limit; removing a key still works.
    const store = {area: 'storage', key: 'k'};
    send('STORAGE_MUTATE', {...store, op: 'set', value: 'kept'});
    send('STORAGE_MUTATE', {...store, op: 'set', value: 'x'.repeat(cap + 1)});
    expect(Aether._liveState['sandbox.storage.k']).toBe('kept');
    send('STORAGE_MUTATE', {...store, op: 'remove'});
    expect(Aether._liveState['sandbox.storage.k']).toBeUndefined();
  });

  it('shortens the text of a guest dialog', () => {
    page = bootGoldenPage('aetherux/debug');
    const {Aether, window} = page;
    const own = page.document.querySelector('iframe[sandbox]').contentWindow;
    const shown: string[][] = [];
    Aether.dialog = {show: (...text: string[]) => shown.push(text)};
    window.dispatchEvent(
      new window.MessageEvent('message', {
        source: own,
        data: {
          type: AE.IPC_HOST_RPC,
          actionType: 'DIALOG_SHOW',
          payload: {title: 't'.repeat(300), message: 'm'.repeat(5000)},
        },
      }),
    );
    expect(shown.map((text) => text.map((s) => s.length))).toEqual([
      [256, 4096],
    ]);
  });

  it('names the page as self when it was opened by IPv6 address', () => {
    page = bootGoldenPage('aetherux/debug', {url: 'http://[::1]:8080/debug'});
    const {srcdoc} = page.document.querySelector('iframe[sandbox]');
    expect(srcdoc).toContain("script-src 'self' 'unsafe-eval'");
  });

  it('bounds the fetches of a guest and refuses a malformed id', async () => {
    page = bootGoldenPage('aetherux/debug');
    const {Aether, window} = page;
    const own = page.document.querySelector('iframe[sandbox]').contentWindow;
    Aether.sandbox.allowedRpc = ['/api/*'];
    const replies: any[] = [];
    spyOn(own, 'postMessage').and.callFake((msg: any) => replies.push(msg));
    const settle: Array<(r: unknown) => void> = [];
    window.fetch = () => new Promise((resolve) => settle.push(resolve));
    const ask = (rpcId: unknown) =>
      window.dispatchEvent(
        new window.MessageEvent('message', {
          source: own,
          data: {
            type: AE.IPC_HOST_RPC,
            actionType: 'FETCH',
            rpcId,
            payload: {url: '/api/x'},
          },
        }),
      );
    for (const bad of [undefined, '', 7, {}, 'x'.repeat(129)]) ask(bad);
    expect(settle.length).toBe(0);

    for (let i = 0; i < 40; i++) ask(`f${i}`);
    expect(settle.length).toBe(32);
    const refused = replies.filter((r) => r.type === AE.IPC_FETCH_RESPONSE);
    expect(refused.length).toBe(8);
    expect(refused[0].error).toContain('at most 32');

    // One that ends, or is given up, makes room for one more.
    window.dispatchEvent(
      new window.MessageEvent('message', {
        source: own,
        data: {
          type: AE.IPC_HOST_RPC,
          actionType: 'FETCH_ABORT',
          rpcId: 'f0',
          payload: {},
        },
      }),
    );
    ask('late');
    expect(settle.length).toBe(33);
  });

  it('warns once when untrusted scripts share the page thread', () => {
    page = bootGoldenPage('aetherux/debug');
    const {window} = page;
    const own = page.document.querySelector('iframe[sandbox]').contentWindow;
    const warned: string[] = [];
    window.console.warn = (m: string) => warned.push(String(m));
    const ready = (worker: boolean) =>
      window.dispatchEvent(
        new window.MessageEvent('message', {
          source: own,
          data: {type: AE.IPC_SANDBOX_READY, worker},
        }),
      );
    ready(true);
    expect(warned.filter((m) => m.includes('No worker')).length).toBe(0);
    ready(false);
    ready(false);
    expect(warned.filter((m) => m.includes('No worker')).length).toBe(1);
  });

  it('runs nothing without a worker when the app requires one', async () => {
    page = bootGoldenPage('aetherux/debug');
    const {Aether, window} = page;
    const {sandbox} = Aether;
    expect(sandbox.requireIsolated).toBe(false);
    sandbox.requireIsolated = true;
    const frame = () => page!.document.querySelector('iframe[sandbox]');
    const ready = (worker: boolean) => {
      const own = frame().contentWindow;
      const sent = spyOn(own, 'postMessage');
      window.dispatchEvent(
        new window.MessageEvent('message', {
          source: own,
          data: {type: AE.IPC_SANDBOX_READY, worker},
        }),
      );
      return sent.calls.allArgs().map(([msg]: any) => msg.type);
    };
    const first = sandbox.callHandler('h', {}).catch((e: Error) => e.message);
    expect(ready(false)).toEqual([]);
    expect(await first).toContain('sandbox.require_isolated');
    expect(frame()).toBeNull();
    // A canvas keeps drawing; that must not start a frame each time.
    sandbox.postCanvas({type: 'CANVAS'}, {});
    expect(frame()).toBeNull();

    // The next request starts over, and runs once a worker is there.
    sandbox.callHandler('h', {}).catch(() => {});
    expect(ready(true)).toContain('CALL_HANDLER');
    expect(sandbox.isolated).toBe(true);
  });

  /** The runner's globals after it has started, over a fake clock. */
  function startedRunner() {
    const running = new Map<number, {fn: () => void; ms: number}>();
    let next = 1;
    const start = (fn: () => void, ms: number) => {
      running.set(next, {fn, ms});
      return next++;
    };
    const stop = (id: number) => running.delete(id);
    const win: any = {
      console: {warn() {}, log() {}, error() {}, debug() {}},
      setTimeout: start,
      setInterval: start,
      clearTimeout: stop,
      clearInterval: stop,
      URLSearchParams,
      TextEncoder,
      TextDecoder,
      XMLHttpRequest: class {},
      WebSocket: class {},
      Worker: class {},
      RTCPeerConnection: class {},
      document: {currentScript: null},
      parent: {postMessage() {}},
      addEventListener() {},
    };
    win.window = win.self = win.globalThis = win;
    vm.runInNewContext(
      fs
        .readFileSync(
          path.join(path.dirname(specEnv().runtime), 'sandbox_runner.js'),
          'utf8',
        )
        .replace(/\bimport\(([^)]+)\)/, 'Promise.resolve($1)'),
      win,
    );
    return {win, running};
  }

  it('bounds guest timers and frees the place of one that is cleared', () => {
    const {win, running} = startedRunner();
    const noop = () => {};
    for (let i = 0; i < 10; i++) {
      const id = win.setTimeout(noop, 0);
      expect(id).withContext(`round ${i}`).toBeGreaterThan(0);
      win.clearTimeout(id);
      win.clearTimeout(id);
    }
    expect(running.size).toBe(0);

    const ids = [1, 2, 3].map(() => win.setTimeout(noop, 1));
    expect(win.setTimeout(noop, 1)).toBe(0);
    // Clearing a stranger's id, or one twice, makes no room.
    win.clearTimeout(9999);
    win.clearTimeout(ids[0]);
    win.clearTimeout(ids[0]);
    expect(win.setTimeout(noop, 1)).toBeGreaterThan(0);
    expect(win.setTimeout(noop, 1)).toBe(0);
    expect([...running.values()].every((t) => t.ms === 50)).toBe(true);

    // One that fires makes room too, already for its own callback. An id may
    // come back as a string.
    const last = [...running.keys()].pop();
    win.clearTimeout(String(last));
    let next = 0;
    expect(
      win.setTimeout(() => {
        next = win.setTimeout(noop, 1);
      }, 1),
    ).toBeGreaterThan(0);
    expect(win.setTimeout(noop, 1)).toBe(0);
    const [firing, timer] = [...running.entries()].pop()!;
    running.delete(firing);
    timer.fn();
    expect(next).toBeGreaterThan(0);
    expect(win.setTimeout(noop, 1)).toBe(0);

    const every = Array.from({length: 9}, () => win.setInterval(noop, 0));
    expect(every.slice(0, 8).every((id) => id > 0)).toBe(true);
    expect(every[8]).toBe(0);
    win.clearInterval(every[0]);
    expect(win.setInterval(noop, 0)).toBeGreaterThan(0);
  });

  it("takes the platform's own network and thread APIs from the guest", () => {
    const {win} = startedRunner();
    for (const name of [
      'XMLHttpRequest',
      'WebSocket',
      'Worker',
      'RTCPeerConnection',
    ]) {
      expect(win[name]).withContext(name).toBeUndefined();
      expect(() => {
        'use strict';
        win[name] = class {};
      }).withContext(name).toThrow();
    }
    expect('EventSource' in win).toBe(false);
  });
});
