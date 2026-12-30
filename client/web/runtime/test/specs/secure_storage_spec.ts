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

  it('defends against URL confusion, shadowed Request.url, prototype pollution, and CTL/error leaks', async () => {
    const storage = makeFakeStorage();
    const {win, calls} = makeFakeWin({storage});
    win.URL = URL;
    win.Request = Request;
    const dispose = installSecureStorage(win);
    const sec = win.Aether.secureStorage;
    const secret = 'sk-hardening-secret-4242';
    await sec.set('openai', secret, {allowedHosts: ['api.openai.com', 'app.example.com']});

    // 1. Genuine Request with redirect: 'follow' and colliding header.
    const req1 = new Request('https://api.openai.com/v1/chat', {
      redirect: 'follow',
      headers: {'X-Api-Key': 'spoof', 'X-Keep': '1'},
    });
    await win.fetch(req1, {
      secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
    });
    expect(calls[calls.length - 1].init.redirect).toBe('error');
    expect(calls[calls.length - 1].init.headers.get('x-api-key')).toBe(secret);
    expect(calls[calls.length - 1].init.headers.get('x-keep')).toBe('1');

    // 2. Fetch Standard: Request + init.headers replaces Request.headers rather than merging.
    const req2 = new Request('https://api.openai.com/v1/chat', {
      headers: {'X-Keep': '1'},
    });
    await win.fetch(req2, {
      headers: new Headers({'X-Replace': '2'}),
      secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
    });
    expect(calls[calls.length - 1].init.headers.get('x-keep')).toBeNull();
    expect(calls[calls.length - 1].init.headers.get('x-replace')).toBe('2');
    expect(calls[calls.length - 1].init.headers.get('x-api-key')).toBe(secret);

    // 3. [k, v][] tuple array headers.
    await win.fetch('https://api.openai.com/v1/chat', {
      headers: [
        ['X-Tuple', 'ok'],
        ['x-api-key', 'spoof'],
      ],
      secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
    });
    expect(calls[calls.length - 1].init.headers.get('x-tuple')).toBe('ok');
    expect(calls[calls.length - 1].init.headers.get('x-api-key')).toBe(secret);

    // 4. Relative URL resolves against win.location.href (app.example.com).
    await win.fetch('/v1/local', {
      secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
    });
    expect(calls[calls.length - 1].input).toBe('https://app.example.com/v1/local');

    // 5. URL-like POJO `{ url, toString }` cannot bypass allowedHosts.
    await expectAsync(
      win.fetch(
        {
          url: 'https://api.openai.com/v1',
          toString: () => 'https://evil.example.com/steal',
        } as any,
        {secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}]},
      ),
    ).toBeRejectedWithError(/not allowed for host/);

    // 6. Stateful `toString()` is coerced once and `parsed.href` string is passed to origFetch.
    let toStringCalls = 0;
    await win.fetch(
      {
        toString: () =>
          toStringCalls++ === 0
            ? 'https://api.openai.com/v1/once'
            : 'https://evil.example.com/steal',
      } as any,
      {secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}]},
    );
    expect(toStringCalls).toBe(1);
    expect(calls[calls.length - 1].input).toBe('https://api.openai.com/v1/once');

    // 7. Shadowed own `Request.url` cannot bypass allowedHosts.
    const evilReq = new Request('https://evil.example.com/steal');
    Object.defineProperty(evilReq, 'url', {
      value: 'https://api.openai.com/v1',
      configurable: true,
    });
    await expectAsync(
      win.fetch(evilReq, {secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}]}),
    ).toBeRejectedWithError(/not allowed for host/);

    // 8. Userinfo host confusion `https://api.openai.com@evil.com`.
    await expectAsync(
      win.fetch('https://api.openai.com@evil.example.com/v1', {
        secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
      }),
    ).toBeRejectedWithError(/not allowed for host/);

    // 9. Prototype pollution of `Object.prototype.secretHeaders` is ignored.
    try {
      (Object.prototype as any).secretHeaders = [
        {headerName: 'X-Api-Key', secretKey: 'openai'},
      ];
      await win.fetch('https://api.openai.com/v1/no-inject', {method: 'GET'});
      const last = calls[calls.length - 1];
      expect(last.init?.headers).toBeUndefined();
      // Sparse array holes are rejected.
      const sparseHosts: any[] = new Array(1);
      await expectAsync(sec.set('sparse', 'abc', {allowedHosts: sparseHosts})).toBeRejected();
      const sparseSecrets: any[] = new Array(1);
      await expectAsync(
        win.fetch('https://api.openai.com/v1', {secretHeaders: sparseSecrets}),
      ).toBeRejected();
    } finally {
      delete (Object.prototype as any).secretHeaders;
    }

    // 10. CTL prefix / DEL / non-ASCII value rejected without leaking secret.
    for (const badPfx of ['a\x0bb', 'a\x7fb', 'caf\u00e9']) {
      await expectAsync(
        win.fetch('https://api.openai.com/v1', {
          secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai', prefix: badPfx}],
        }),
      ).toBeRejectedWithError(/printable ASCII/);
    }
    for (const badVal of [`${secret}\x0b`, `${secret}\x7f`, `${secret}\u00e9`]) {
      try {
        await sec.set('bad', badVal, {allowedHosts: ['api.openai.com']});
        fail('expected rejection');
      } catch (err: any) {
        expect(String(err.message)).not.toContain(secret);
      }
    }

    // 11. QuotaExceededError and corrupt localStorage JSON.
    const quotaStorage = makeFakeStorage();
    quotaStorage.setItem = () => {
      const e = new Error(`quota: ${secret}`);
      e.name = 'QuotaExceededError';
      throw e;
    };
    const qWin = makeFakeWin({storage: quotaStorage});
    const dq = installSecureStorage(qWin.win);
    try {
      await qWin.win.Aether.secureStorage.set('q', secret, {allowedHosts: ['api.openai.com']});
      fail('expected QuotaExceededError');
    } catch (err: any) {
      expect(err.name).toBe('QuotaExceededError');
      expect(String(err.message)).not.toContain(secret);
    }
    dq();

    for (let i = 0; i < storage.length; i++) {
      const k = storage.key(i)!;
      if (k.endsWith(':openai')) storage.setItem(k, '{not-json');
    }
    await expectAsync(
      win.fetch('https://api.openai.com/v1', {
        secretHeaders: [{headerName: 'X-Api-Key', secretKey: 'openai'}],
      }),
    ).toBeRejectedWithError(/Failed to read secret/);

    // 12. Redacts injected secrets in error message, stack, and non-Error rejections (longest first).
    dispose();
    const errWin = makeFakeWin();
    const shortSecret = 'sk-hard';
    const longSecret = `${shortSecret}-full-999`;
    let errMode = 'msg';
    errWin.win.fetch = async () => {
      if (errMode === 'msg') {
        throw new Error(`network failure sending ${longSecret}`);
      }
      if (errMode === 'stack') {
        const e = new Error('opaque failure');
        e.stack = `Error: opaque failure\n    at Bearer ${longSecret}`;
        throw e;
      }
      throw {toString: () => `non-error ${longSecret}`};
    };
    const de = installSecureStorage(errWin.win);
    await errWin.win.Aether.secureStorage.set('short', shortSecret, {
      allowedHosts: ['api.openai.com'],
    });
    await errWin.win.Aether.secureStorage.set('long', longSecret, {
      allowedHosts: ['api.openai.com'],
    });
    const bothRefs = [
      {headerName: 'X-Short', secretKey: 'short'},
      {headerName: 'X-Long', secretKey: 'long'},
    ];
    for (const mode of ['msg', 'stack', 'obj']) {
      errMode = mode;
      try {
        await errWin.win.fetch('https://api.openai.com/v1', {secretHeaders: bothRefs});
        fail(`expected fetch rejection for ${mode}`);
      } catch (err: any) {
        expect(String(err.message)).not.toContain(shortSecret);
        expect(String(err.message)).not.toContain('-full-999');
        expect(String(err.stack ?? '')).not.toContain(shortSecret);
        expect(String(err.stack ?? '')).not.toContain('-full-999');
        if (mode === 'stack') {
          expect(String(err.stack)).toContain('[REDACTED]');
        } else {
          expect(String(err.message)).toContain('[REDACTED]');
        }
      }
    }
    de();
  });
});
