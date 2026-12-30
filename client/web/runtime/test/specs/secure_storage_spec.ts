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

import {installSecureStorage} from '../../src/plugins/secure_storage';

function makeFakeStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(k: string) {
      return map.has(k) ? (map.get(k) ?? null) : null;
    },
    key(i: number) {
      return Array.from(map.keys())[i] ?? null;
    },
    removeItem(k: string) {
      map.delete(k);
    },
    setItem(k: string, v: string) {
      map.set(k, v);
    },
  };
}

function makeFakeWin(opts?: {
  origin?: string;
  trusted?: boolean;
  mcpGuest?: boolean;
  storage?: Storage;
}) {
  const origin = opts?.origin ?? 'https://app.example.com';
  const calls: Array<{input: any; init: any}> = [];
  const origFetch = async (input: any, init?: any) => {
    calls.push({input, init});
    return {ok: true, status: 200, headers: new Headers(), text: async () => 'ok'} as any;
  };
  const win: any = {
    location: {origin, href: origin === 'null' ? 'about:srcdoc' : `${origin}/`},
    localStorage: opts?.storage ?? makeFakeStorage(),
    Headers,
    fetch: origFetch,
    parent: undefined,
    Aether: {
      isCurrentRouteTrusted: () => opts?.trusted ?? true,
    },
    AetherPlugins: opts?.mcpGuest ? {mcp_app_guest: {}} : {},
  };
  win.parent = win;
  return {win, calls, origFetch};
}

describe('Aether.secureStorage and secretHeaders', () => {
  it('supports set/has/remove without get, injects headers, and forces redirect: error', async () => {
    const {win, calls, origFetch} = makeFakeWin();
    const dispose = installSecureStorage(win);
    const sec = win.Aether.secureStorage;
    expect(sec.get).toBeUndefined();

    const secret = 'sk-web-secret-12345';
    expect(await sec.has('openai')).toBe(false);
    await sec.set('openai', secret, {allowedHosts: ['API.OpenAI.COM', '[::1]']});
    expect(await sec.has('openai')).toBe(true);

    // Colliding script header is stripped and replaced; redirect: 'follow' is forced to 'error'.
    await win.fetch('https://api.openai.com/v1/models', {
      method: 'GET',
      redirect: 'follow',
      credentials: 'omit',
      headers: {'x-api-key': 'spoof', Accept: 'application/json'},
      secretHeaders: [
        {headerName: 'Authorization', secretKey: 'openai', prefix: 'Bearer '},
        {headerName: 'X-Api-Key', secretKey: 'openai'},
      ],
    });
    expect(calls.length).toBe(1);
    const init = calls[0].init;
    expect(init.secretHeaders).toBeUndefined();
    expect(init.redirect).toBe('error');
    expect(init.credentials).toBe('omit');
    expect(init.headers.get('authorization')).toBe(`Bearer ${secret}`);
    expect(init.headers.get('x-api-key')).toBe(secret);
    expect(init.headers.get('accept')).toBe('application/json');

    // Loopback http is allowed when host matches ::1.
    await win.fetch('http://[::1]:4311/v1', {
      secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
    });
    expect(calls.length).toBe(2);

    // Wrong host fails with SecurityError and never leaks the secret value.
    await expectAsync(
      win.fetch('https://evil.example.com/v1', {
        secretHeaders: [{headerName: 'Authorization', secretKey: 'openai', prefix: 'Bearer '}],
      }),
    ).toBeRejectedWithError(/not allowed for host/);
    try {
      await win.fetch('https://evil.example.com/v1', {
        secretHeaders: [{headerName: 'Authorization', secretKey: 'openai'}],
      });
      fail('expected rejection');
    } catch (err: any) {
      expect(err.name).toBe('SecurityError');
      expect(String(err.message)).not.toContain(secret);
    }

    // Non-loopback http is rejected even if host is listed.
    await sec.set('plain', secret, {allowedHosts: ['api.example.com']});
    await expectAsync(
      win.fetch('http://api.example.com/v1', {
        secretHeaders: [{headerName: 'X-Key', secretKey: 'plain'}],
      }),
    ).toBeRejectedWithError(/require https/);

    // Forbidden headers, duplicates, wildcards, ports, schemes, CR/LF are rejected.
    await expectAsync(
      sec.set('bad', secret, {allowedHosts: ['*.openai.com']}),
    ).toBeRejected();
    await expectAsync(
      sec.set('bad', secret, {allowedHosts: ['api.openai.com:443']}),
    ).toBeRejected();
    await expectAsync(
      sec.set('bad', 'a\r\nb', {allowedHosts: ['api.openai.com']}),
    ).toBeRejected();
    await expectAsync(
      win.fetch('https://api.openai.com/v1', {
        secretHeaders: [{headerName: 'Cookie', secretKey: 'openai'}],
      }),
    ).toBeRejectedWithError(/SecurityError/);
    await expectAsync(
      win.fetch('https://api.openai.com/v1', {
        secretHeaders: [
          {headerName: 'X-Key', secretKey: 'openai'},
          {headerName: 'x-key', secretKey: 'openai'},
        ],
      }),
    ).toBeRejectedWithError(/duplicate/);

    await sec.remove('openai');
    expect(await sec.has('openai')).toBe(false);
    dispose();
    expect(win.Aether.secureStorage).toBeUndefined();
    expect(win.fetch).toBe(origFetch);
  });

  it('isolates origins and blocks untrusted routes, MCP guests, and opaque origins', async () => {
    const shared = makeFakeStorage();
    const a = makeFakeWin({origin: 'https://a.example.com', storage: shared});
    const b = makeFakeWin({origin: 'https://b.example.com', storage: shared});
    const da = installSecureStorage(a.win);
    const db = installSecureStorage(b.win);
    await a.win.Aether.secureStorage.set('tok', 'secret-a', {allowedHosts: ['api.example.com']});
    expect(await a.win.Aether.secureStorage.has('tok')).toBe(true);
    expect(await b.win.Aether.secureStorage.has('tok')).toBe(false);
    da();
    db();

    for (const cfg of [
      {trusted: false},
      {trusted: true, mcpGuest: true},
      {trusted: true, origin: 'null'},
    ]) {
      const f = makeFakeWin(cfg);
      const d = installSecureStorage(f.win);
      await expectAsync(
        f.win.Aether.secureStorage.set('k', 'v', {allowedHosts: ['api.example.com']}),
      ).toBeRejectedWithError(/SecurityError/);
      await expectAsync(
        f.win.fetch('https://api.example.com', {
          secretHeaders: [{headerName: 'Authorization', secretKey: 'k'}],
        }),
      ).toBeRejectedWithError(/SecurityError/);
      d();
    }
  });
});
