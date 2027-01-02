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

import {
  AUTH_BEARER,
  bearerCredential,
  installAetherAuth,
  registerCredentialProvider,
  resetAuthStateForTests,
  setAuthPolicyForTest,
} from '../../src/auth';
import {
  getActiveSubscriptions,
  subscribe,
  unsubscribe,
  unsubscribeAll,
} from '../../src/plugins/sse';

describe('SSE explicit-endpoint subscribe (Web)', () => {
  const origWindow = (globalThis as any).window;
  let seenUrls: string[];
  let seenHeaders: Array<Record<string, string>>;
  let fakeWin: any;

  beforeEach(() => {
    seenUrls = [];
    seenHeaders = [];
    fakeWin = {
      location: {href: 'http://localhost:3000/app', pathname: '/app'},
      Aether: {
        isCurrentRouteTrusted: () => true,
        allowedRpc: [],
      },
      fetch: () => Promise.reject(new Error('unmocked')),
    };
    (globalThis as any).window = fakeWin;
  });

  afterEach(() => {
    unsubscribeAll();
    (globalThis as any).window = origWindow;
  });

  it('connects verbatim without appending query params, forwards all named events, and stops on EOF when reconnect is false', async () => {
    const payload = [
      ': heartbeat',
      'event: step',
      'id: 1',
      'data: {"pct":50}',
      '',
      'event: patch',
      'data: line1',
      'data: line2',
      '',
      'event: done',
      'data: ok',
      '',
      '',
    ].join('\r\n');
    const enc = new TextEncoder().encode(payload);
    fakeWin.fetch = (url: string, init?: RequestInit) => {
      seenUrls.push(url);
      seenHeaders.push((init?.headers as Record<string, string>) || {});
      let pos = 0;
      return Promise.resolve({
        ok: true,
        status: 200,
        url,
        headers: new Headers({'content-type': 'text/event-stream; charset=utf-8'}),
        body: {
          getReader() {
            return {
              read() {
                if (pos >= enc.length) {
                  return Promise.resolve({done: true, value: undefined});
                }
                const chunk = enc.slice(pos, pos + 7);
                pos += 7;
                return Promise.resolve({done: false, value: chunk});
              },
            };
          },
        },
      });
    };

    const events: Array<{event: string; data: string}> = [];
    let closed = 0;
    const unsub = subscribe({
      endpoint: 'http://127.0.0.1:4311/jobs/42/events?token=abc',
      reconnect: false,
      onEvent: (ev) => events.push(ev),
      onClose: () => closed++,
    });

    await new Promise((r) => setTimeout(r, 40));
    expect(seenUrls).toEqual(['http://127.0.0.1:4311/jobs/42/events?token=abc']);
    expect(seenHeaders[0].Accept).toBe('text/event-stream');
    expect(events).toEqual([
      {event: 'step', data: '{"pct":50}'},
      {event: 'patch', data: 'line1\nline2'},
      {event: 'done', data: 'ok'},
    ]);
    expect(closed).toBe(1);
    expect(getActiveSubscriptions().length).toBe(0);
    unsub();
  });

  it('supports [], null, and options-first, ignores empty+empty, rejects untrusted disallowed endpoint, and blocks https->http downgrade', async () => {
    let fetchCalls = 0;
    let aborted = false;
    fakeWin.fetch = (url: string, init?: RequestInit) => {
      fetchCalls++;
      init?.signal?.addEventListener('abort', () => {
        aborted = true;
      });
      if (url.includes('downgrade')) {
        return Promise.resolve({
          ok: true,
          status: 200,
          url: 'http://127.0.0.1:4311/plain',
          headers: new Headers({'content-type': 'text/event-stream'}),
          text: () => Promise.resolve(''),
        });
      }
      return new Promise(() => {});
    };

    // Empty channels + empty endpoint are no-ops.
    subscribe([])();
    subscribe(null, {})();
    subscribe({})();
    expect(fetchCalls).toBe(0);

    // Untrusted route without allowlist triggers SecurityError without calling fetch.
    fakeWin.Aether.isCurrentRouteTrusted = () => false;
    fakeWin.Aether.allowedRpc = [];
    let deniedErr = null as Error | null;
    subscribe([], {
      endpoint: 'https://api.example.com/stream',
      onError: (e) => {
        deniedErr = e;
      },
    });
    expect(fetchCalls).toBe(0);
    expect(deniedErr?.name).toBe('SecurityError');

    // Trusted route: https -> http downgrade aborts with SecurityError.
    fakeWin.Aether.isCurrentRouteTrusted = () => true;
    let downErr = null as Error | null;
    subscribe(null, {
      endpoint: 'https://api.example.com/downgrade',
      reconnect: false,
      onError: (e) => {
        downErr = e;
      },
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(downErr?.name).toBe('SecurityError');

    // Unsubscribe by endpoint aborts the in-flight request (trimmed).
    subscribe([], {endpoint: 'https://api.example.com/live', reconnect: false});
    expect(getActiveSubscriptions().length).toBe(1);
    unsubscribe('  https://api.example.com/live  ');
    expect(aborted).toBe(true);
    expect(getActiveSubscriptions().length).toBe(0);
  });

  it('uses credentials omit + redirect error on untrusted routes, enforces allowlist on res.url, catches throwing onError, and discards >1 MiB line tails', async () => {
    const seenInits: Array<RequestInit | undefined> = [];
    fakeWin.Aether.isCurrentRouteTrusted = () => false;
    fakeWin.Aether.allowedRpc = ['https://api.example.com/*'];
    let mode = 'redirect-evil';
    fakeWin.fetch = (url: string, init?: RequestInit) => {
      seenInits.push(init);
      if (mode === 'redirect-evil') {
        return Promise.resolve({
          ok: true,
          status: 200,
          url: 'https://evil.example/steal',
          headers: new Headers({'content-type': 'text/event-stream'}),
          text: () => Promise.resolve(''),
        });
      }
      if (mode === 'huge-line') {
        // Chunk 1 exceeds 1 MiB without newline; chunk 2 tail contains fake `id: injected`.
        const c1 = new TextEncoder().encode('data: ' + 'a'.repeat((1 << 20) + 16));
        const c2 = new TextEncoder().encode('id: injected\n\nevent: ok\ndata: hi\n\n');
        let idx = 0;
        return Promise.resolve({
          ok: true,
          status: 200,
          url,
          headers: new Headers({'content-type': 'text/event-stream'}),
          body: {
            getReader() {
              return {
                read() {
                  if (idx === 0) {
                    idx++;
                    return Promise.resolve({done: false, value: c1});
                  }
                  if (idx === 1) {
                    idx++;
                    return Promise.resolve({done: false, value: c2});
                  }
                  return Promise.resolve({done: true, value: undefined});
                },
              };
            },
          },
        });
      }
      return Promise.reject(new Error('unexpected'));
    };

    // Untrusted redirect to disallowed res.url stops even when onError throws.
    let closedCount = 0;
    subscribe({
      endpoint: 'https://api.example.com/start',
      reconnect: false,
      onError: () => {
        throw new Error('listener boom');
      },
      onClose: () => closedCount++,
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(seenInits[0]?.credentials).toBe('omit');
    expect(seenInits[0]?.redirect).toBe('error');
    expect(closedCount).toBe(1);
    expect(getActiveSubscriptions().length).toBe(0);

    // Oversized line tail is discarded (no `id:` injection) and subsequent event is delivered.
    mode = 'huge-line';
    const events: Array<{event: string; data: string}> = [];
    let closed2 = 0;
    subscribe({
      endpoint: 'https://api.example.com/huge',
      reconnect: false,
      onEvent: (ev) => events.push(ev),
      onClose: () => closed2++,
    });
    await new Promise((r) => setTimeout(r, 40));
    expect(closed2).toBe(1);
    expect(events).toEqual([{event: 'ok', data: 'hi'}]);
  });

  it('mints subscribe token via POST /_aether/api/v1/subscribe/token with 401 refresh for EventSource and omits on untrusted routes', async () => {
    const origEventSource = (globalThis as any).EventSource;
    const origLocation = (globalThis as any).location;
    const openedEsUrls: string[] = [];
    const fetchLog: Array<{url: string; auth: string | null; method: string}> = [];
    let refreshed = false;
    class FakeEventSource {
      static OPEN = 1;
      readyState = 1;
      url: string;
      onopen: (() => void) | null = null;
      onerror: ((err: unknown) => void) | null = null;
      onmessage: ((e: MessageEvent) => void) | null = null;
      constructor(url: string) {
        this.url = url;
        openedEsUrls.push(url);
      }
      addEventListener() {}
      close() {}
    }
    try {
      (globalThis as any).EventSource = FakeEventSource;
      (globalThis as any).location = fakeWin.location;
      installAetherAuth();
      setAuthPolicyForTest({mode: AUTH_BEARER, origins: []});
      registerCredentialProvider({
        credentialFor: () => bearerCredential('stale-tok'),
        refresh: () => {
          refreshed = true;
          return bearerCredential('fresh-tok');
        },
      });
      fakeWin.fetch = (url: string, init?: RequestInit) => {
        const hdrs = new Headers(init?.headers);
        const auth = hdrs.get('Authorization');
        fetchLog.push({url, auth, method: init?.method ?? 'GET'});
        if (url.endsWith('/subscribe/token')) {
          if (auth === 'Bearer stale-tok') {
            return Promise.resolve(new Response('', {status: 401}));
          }
          if (auth === 'Bearer fresh-tok') {
            return Promise.resolve(
              new Response(JSON.stringify({token: 'opaque_sub_1', expires_in_secs: 60}), {
                status: 200,
                headers: {'Content-Type': 'application/json'},
              }),
            );
          }
          return Promise.resolve(new Response('', {status: 401}));
        }
        return Promise.resolve({
          ok: true,
          status: 200,
          url,
          headers: new Headers({'content-type': 'text/event-stream'}),
          text: () => Promise.resolve(''),
        });
      };

      const unsubTrusted = subscribe(['news'], {reconnect: false});
      await new Promise((r) => setTimeout(r, 30));
      expect(refreshed).toBe(true);
      expect(fetchLog.map((e) => `${e.method}:${e.auth}`)).toEqual([
        'POST:Bearer stale-tok',
        'POST:Bearer fresh-tok',
      ]);
      expect(openedEsUrls.length).toBe(1);
      expect(openedEsUrls[0]).toContain('/_aether/api/v1/subscribe');
      expect(openedEsUrls[0]).toContain('token=opaque_sub_1');
      unsubTrusted();

      // Explicit fetch-based endpoint on trusted route carries Bearer header.
      subscribe({
        endpoint: '/_aether/api/v1/subscribe?channel=news',
        reconnect: false,
      });
      await new Promise((r) => setTimeout(r, 20));
      expect(fetchLog[fetchLog.length - 1]).toEqual({
        url: 'http://localhost:3000/_aether/api/v1/subscribe?channel=news',
        auth: 'Bearer fresh-tok',
        method: 'GET',
      });

      // Untrusted route must neither mint a subscribe token nor attach Bearer headers.
      fakeWin.Aether.isCurrentRouteTrusted = () => false;
      const beforeUntrustedFetchCount = fetchLog.length;
      const unsubUntrusted = subscribe(['public'], {reconnect: false});
      await new Promise((r) => setTimeout(r, 20));
      expect(fetchLog.length).toBe(beforeUntrustedFetchCount);
      expect(openedEsUrls.length).toBe(2);
      expect(openedEsUrls[1]).not.toContain('token=');
      unsubUntrusted();
    } finally {
      unsubscribeAll();
      resetAuthStateForTests();
      setAuthPolicyForTest(undefined);
      (globalThis as any).EventSource = origEventSource;
      (globalThis as any).location = origLocation;
    }
  });
});
