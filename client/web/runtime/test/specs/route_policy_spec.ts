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

// Node tier: the route, RPC and navigation policy helpers in
// src/plugins/common.ts and src/plugins/spa.ts, which are pure functions when
// given their inputs explicitly. The trust-key mirror of the server's matcher
// is exercised against the shared vectors in route_trust_spec.ts; this file
// pins the runtime-only policy around it.

import {
  applyStateDeltaViaStatePlugin,
  effectiveOrigin,
  isRouteBlocked,
  isRpcAllowed,
  matchesRoutePattern,
  navigateSafe,
  normalizeRouteKey,
} from '../../src/plugins/common';
import {parseNavAction} from '../../src/plugins/spa';
import {initStorage, safeLocalStorage} from '../../src/plugins/storage';
import {sameOriginScriptURL} from '../../src/trusted_types';

describe('normalizeRouteKey', () => {
  it('maps the empty and root routes to /index', () => {
    expect(normalizeRouteKey('')).toBe('/index');
    expect(normalizeRouteKey('/')).toBe('/index');
    expect(normalizeRouteKey('   ')).toBe('/index');
  });

  it('strips query, hash and known extensions', () => {
    expect(normalizeRouteKey('/jsx/02_interactive_states.json?x=1#top')).toBe(
      '/jsx/02_interactive_states',
    );
    expect(normalizeRouteKey('/index.html')).toBe('/index');
    expect(normalizeRouteKey('/docs/readme.md')).toBe('/docs/readme');
  });

  it('collapses dot segments without escaping the root', () => {
    expect(normalizeRouteKey('/a/./b/../c')).toBe('/a/c');
    expect(normalizeRouteKey('/../../etc/passwd')).toBe('/etc/passwd');
    expect(normalizeRouteKey('a/b')).toBe('/a/b');
  });

  it('yields the empty key for input that is not a same-origin route', () => {
    // `//evil.example/x` is a cross-origin URL to a browser; folding it into
    // `/evil.example/x` hid that. Anything with a scheme, a protocol-relative
    // prefix, a backslash or a control character is unroutable, and the empty
    // key makes every caller bail.
    expect(normalizeRouteKey('//evil.example/x')).toBe('');
    expect(normalizeRouteKey('https://evil.example/x')).toBe('');
    expect(normalizeRouteKey('javascript:alert(1)')).toBe('');
    expect(normalizeRouteKey('/a\\b')).toBe('');
    expect(normalizeRouteKey('/a\u0000b')).toBe('');
    expect(normalizeRouteKey('/a\nb')).toBe('');
  });
});

describe('matchesRoutePattern', () => {
  it('matches exact routes with or without a leading slash or extension', () => {
    expect(matchesRoutePattern('/index', 'index')).toBe(true);
    expect(matchesRoutePattern('/index.tsx', '/index')).toBe(true);
    expect(matchesRoutePattern('/index', '/dev_menu')).toBe(false);
  });

  it('matches prefix patterns only at a segment boundary', () => {
    expect(matchesRoutePattern('/jsx/00_overview_hub', '/jsx/*')).toBe(true);
    expect(matchesRoutePattern('/jsx', '/jsx/*')).toBe(true);
    expect(matchesRoutePattern('/jsxfoo', '/jsx/*')).toBe(false);
  });

  it('treats a bare trailing star like `/*`: still a segment boundary', () => {
    // A trailing `*` marks a prefix pattern; the prefix is stemmed to a trust
    // key and matches that key or a descendant of it, never `/indexer`. The
    // server applies the same rule (`route_pattern_matches` in route.rs); the
    // shared vectors cover both.
    expect(matchesRoutePattern('/index', 'index*')).toBe(true);
    expect(matchesRoutePattern('/index/x', 'index*')).toBe(true);
    expect(matchesRoutePattern('/indexer', 'index*')).toBe(false);
  });

  it('rejects empty inputs', () => {
    expect(matchesRoutePattern('', '/x')).toBe(false);
    expect(matchesRoutePattern('/x', '')).toBe(false);
  });
});

describe('isRpcAllowed', () => {
  const list = ['/resources/delta_append.json', '/api/*', 'relative/path'];

  it('fails closed without an allowlist', () => {
    expect(isRpcAllowed('/api/x', [])).toBe(false);
    expect(isRpcAllowed('/api/x', undefined)).toBe(false);
    expect(isRpcAllowed('', list)).toBe(false);
  });

  it('matches exact entries, normalising the leading slash', () => {
    expect(isRpcAllowed('/resources/delta_append.json', list)).toBe(true);
    expect(isRpcAllowed('resources/delta_append.json', list)).toBe(true);
    expect(isRpcAllowed('/relative/path', list)).toBe(true);
    expect(isRpcAllowed('/resources/other.json', list)).toBe(false);
  });

  it('matches wildcard entries and ignores the query string', () => {
    expect(isRpcAllowed('/api/users?limit=5', list)).toBe(true);
    expect(isRpcAllowed('/apix/users', list)).toBe(false);
  });

  it('reads `*` and `/*` as every path on this origin, not every origin', () => {
    // A foreign origin needs an origin-qualified entry; the bare wildcard
    // never lets an untrusted route call out. Without a window every absolute
    // URL and every protocol-relative URL is foreign.
    expect(isRpcAllowed('/anything', ['*'])).toBe(true);
    expect(isRpcAllowed('anything?x=1', ['/*'])).toBe(true);
    expect(isRpcAllowed('https://other.example/anything', ['/*'])).toBe(false);
    expect(isRpcAllowed('https://other.example/anything', ['*'])).toBe(false);
    expect(isRpcAllowed('//other.example/anything', ['*'])).toBe(false);
    expect(isRpcAllowed('javascript:alert(1)', ['*'])).toBe(false);
  });

  it('never matches a cross-origin absolute URL against a path pattern', () => {
    // Only a same-origin URL is reduced to its path (and without a window
    // nothing is); `https://other.example/api/x` keeps its scheme and host, so
    // `/api/*` cannot match it. An origin-qualified pattern still can.
    expect(isRpcAllowed('https://other.example/api/x', list)).toBe(false);
    expect(
      isRpcAllowed('https://other.example/api/x', [
        'https://other.example/api/*',
      ]),
    ).toBe(true);
    expect(isRpcAllowed('https://evil.com/api/leak', ['*/api/*'])).toBe(false);
  });

  it('canonicalizes dot segments and percent-encoding and rejects userinfo', () => {
    expect(isRpcAllowed('/api/../admin', ['/api/*'])).toBe(false);
    expect(isRpcAllowed('/api/%2e%2e/admin', ['/api/*'])).toBe(false);
    expect(isRpcAllowed('/api/%ZZ/%2e%2e/%2e%2e/admin', ['/api/*'])).toBe(false);
    expect(isRpcAllowed('/other?next=/api/leak', ['*/api/*'])).toBe(false);
    expect(isRpcAllowed('/\\evil.com/api', ['*'])).toBe(false);
    expect(isRpcAllowed('\\\\evil.com/api', ['*'])).toBe(false);
    expect(isRpcAllowed('/api\\..\\admin', ['/api/*'])).toBe(false);
    expect(
      isRpcAllowed('https://other.example/api/../admin', [
        'https://other.example/api/*',
      ]),
    ).toBe(false);
    expect(
      isRpcAllowed('https://user@other.example/api/x', [
        'https://other.example/api/*',
      ]),
    ).toBe(false);
    expect(
      isRpcAllowed('http://[::1]:8080/api/x', ['http://[::1]:8080/api/*']),
    ).toBe(true);
    expect(
      isRpcAllowed('http://[::1]:9090/api/x', ['http://[::1]:8080/api/*']),
    ).toBe(false);
  });
});

describe('isRouteBlocked', () => {
  it('uses the explicit pattern list', () => {
    expect(isRouteBlocked('/admin/users', ['/admin*'])).toBe(true);
    expect(isRouteBlocked('/settings', ['/admin*'])).toBe(false);
    expect(isRouteBlocked('', ['/admin*'])).toBe(false);
  });

  it('defaults to the privileged host routes when no list is given', () => {
    expect(isRouteBlocked('/settings/profile')).toBe(true);
    expect(isRouteBlocked('/debug')).toBe(true);
    expect(isRouteBlocked('/jsx/00_overview_hub')).toBe(false);
    expect(isRouteBlocked('//admin')).toBe(true);
    expect(isRouteBlocked('/%2561dmin')).toBe(true);
  });
});

describe('navigateSafe (policy only; no window in this tier)', () => {
  function run(target: string, trusted: boolean) {
    const internal: Array<string | number> = [];
    const ok = navigateSafe(
      target,
      undefined,
      (route) => internal.push(route),
      trusted,
    );
    return {ok, internal};
  }

  it('hands relative routes and hashes to the SPA router, including colons after / or ?', () => {
    expect(run('/jsx/00_overview_hub', true)).toEqual({
      ok: true,
      internal: ['/jsx/00_overview_hub'],
    });
    expect(run('/items/id:123?filter=a:b', false)).toEqual({
      ok: true,
      internal: ['/items/id:123?filter=a:b'],
    });
    expect(run('#section', false)).toEqual({ok: true, internal: ['#section']});
  });

  it('blocks privileged host routes on untrusted routes only', () => {
    expect(run('/admin', false)).toEqual({ok: false, internal: []});
    expect(run('/admin', true)).toEqual({ok: true, internal: ['/admin']});
  });

  it('rejects dangerous schemes, protocol-relative URLs, and malformed paths', () => {
    for (const bad of [
      'javascript:alert(1)',
      'data:text/html,x',
      'vbscript:x',
      'blob:x',
      'file:///etc/passwd',
      '//evil.example/x',
      'x:y',
      '/%2561dmin',
      '/a\\b',
    ]) {
      expect(run(bad, true))
        .withContext(bad)
        .toEqual({ok: false, internal: []});
    }
  });

  it('passes history deltas straight through', () => {
    const {ok, internal} = run('', true);
    expect(ok).toBe(false);
    expect(internal).toEqual([]);
    const r: Array<string | number> = [];
    expect(navigateSafe(-1, undefined, (x) => r.push(x), false)).toBe(true);
    expect(r).toEqual([-1]);
  });
});

describe('parseNavAction', () => {
  it('accepts internal targets and records the inline prefetch mode', () => {
    expect(parseNavAction('/jsx/00_overview_hub', 'hover')).toEqual({
      target: '/jsx/00_overview_hub',
      prefetch: 'hover',
    });
    expect(parseNavAction('  /x  ')).toEqual({target: '/x', prefetch: 'none'});
  });

  it('rejects absolute URLs, hashes and JSON/expression payloads', () => {
    expect(parseNavAction('https://example.com/')).toBeNull();
    expect(parseNavAction('#top')).toBeNull();
    expect(parseNavAction('{"action":"navigate"}')).toBeNull();
    expect(parseNavAction('[{"a":1}]')).toBeNull();
    expect(parseNavAction('')).toBeNull();
  });

  it('rejects protocol-relative URLs, every scheme, backslashes and control characters', () => {
    // Before U4 only `https?://` was excluded and `//evil.example` passed as a
    // route; this is closed together with normalizeRouteKey.
    expect(parseNavAction('//evil.example/x')).toBeNull();
    expect(parseNavAction('javascript:alert(1)')).toBeNull();
    expect(parseNavAction('mailto:a@example.com')).toBeNull();
    expect(parseNavAction('/a\\b')).toBeNull();
    expect(parseNavAction('/a\u0000b')).toBeNull();
  });
});

describe('applyStateDeltaViaStatePlugin', () => {
  const win = globalThis as unknown as {
    window?: unknown;
    Aether?: unknown;
    AetherPlugins?: unknown;
  };
  let installedWindow = false;
  let savedAether: unknown;
  let savedPlugins: unknown;

  beforeEach(() => {
    if (typeof win.window === 'undefined') {
      win.window = globalThis;
      installedWindow = true;
    }
    savedAether = win.Aether;
    savedPlugins = win.AetherPlugins;
  });

  afterEach(() => {
    win.Aether = savedAether;
    win.AetherPlugins = savedPlugins;
    if (installedWindow) {
      delete win.window;
      installedWindow = false;
    }
  });

  it('drops StateDelta operations without the state plugin', () => {
    const applied: unknown[] = [];
    win.AetherPlugins = {};
    win.Aether = {applyStateDelta: (d: unknown) => applied.push(d)};
    spyOn(console, 'error');
    applyStateDeltaViaStatePlugin({operations: [{op: 'add', path: 'todos'}]});
    applyStateDeltaViaStatePlugin({stateDelta: {}});
    expect(applied).toEqual([]);
    expect(console.error).toHaveBeenCalledTimes(2);
    applyStateDeltaViaStatePlugin({count: 1});
    expect(applied).toEqual([{count: 1}]);
  });

  it('hands every delta to the state plugin when it is loaded', () => {
    const applied: unknown[] = [];
    win.AetherPlugins = {
      state: {applyStateDelta: (d: unknown) => applied.push(d)},
    };
    win.Aether = {};
    applyStateDeltaViaStatePlugin({operations: []});
    expect(applied).toEqual([{operations: []}]);
  });
});

describe('opaque-origin fallbacks', () => {
  const g = globalThis as unknown as {
    window?: {
      origin?: string;
      name?: string;
      location?: {origin: string; href: string};
      parent?: unknown;
      addEventListener?: (type: string, fn: (e: unknown) => void) => void;
    };
    location?: {origin: string; href: string};
  };
  let savedWindow: unknown;
  let savedLocation: unknown;

  beforeEach(() => {
    savedWindow = g.window;
    savedLocation = g.location;
  });

  afterEach(() => {
    if (savedWindow === undefined) delete g.window;
    else g.window = savedWindow as typeof g.window;
    if (savedLocation === undefined) delete g.location;
    else g.location = savedLocation as typeof g.location;
  });

  it('derives effectiveOrigin and sameOriginScriptURL from location.href when location.origin is "null"', () => {
    const loc = {
      origin: 'null',
      href: 'https://static-host.example.test/sub/index.html',
    };
    g.location = loc;
    g.window = {origin: 'null', name: '', location: loc};
    expect(effectiveOrigin()).toBe('https://static-host.example.test');
    expect(
      normalizeRouteKey('https://static-host.example.test/studio.html'),
    ).toBe('/studio');
    expect(sameOriginScriptURL('/_aether/scripts/plugins/canvas2d.js')).toBe(
      '/_aether/scripts/plugins/canvas2d.js',
    );
  });

  it('falls back to window.name storage when origin is opaque ("null")', () => {
    const loc = {
      origin: 'null',
      href: 'https://static-host.example.test/index.html',
    };
    g.location = loc;
    g.window = {origin: 'null', name: '', location: loc};
    const st = safeLocalStorage();
    expect(st).toBeDefined();
    st!.setItem('storage.theme', '"dark"');
    expect(st!.getItem('storage.theme')).toBe('"dark"');
    expect(g.window.name).toContain('__ae_storage__:');
  });

  it('clears opaque-origin window.name storage on parent storageResetEpoch increment', () => {
    let reloadCount = 0;
    const listeners: Array<(e: unknown) => void> = [];
    const parentWin = {id: 'studio-parent'};
    const loc = {
      origin: 'null',
      href: 'https://static-host.example.test/index.html',
      reload: () => {
        reloadCount += 1;
      },
    };
    g.location = loc;
    g.window = {
      origin: 'null',
      name: '',
      location: loc,
      parent: parentWin,
      addEventListener: (type: string, fn: (e: unknown) => void) => {
        if (type === 'message') listeners.push(fn);
      },
    };
    initStorage();
    expect(listeners.length).toBe(1);

    const st = safeLocalStorage()!;
    st.setItem('storage.tutorialLanguage', '"compose"');
    expect(st.getItem('storage.tutorialLanguage')).toBe('"compose"');

    // Initial params message establishes the baseline epoch without clearing.
    listeners[0]({
      source: parentWin,
      data: {type: 'aether:params', params: {storageResetEpoch: 0}},
    });
    expect(reloadCount).toBe(0);
    expect(st.getItem('storage.tutorialLanguage')).toBe('"compose"');

    // Non-parent messages are ignored.
    listeners[0]({
      source: {id: 'other-frame'},
      data: {type: 'aether:params', params: {storageResetEpoch: 1}},
    });
    expect(reloadCount).toBe(0);
    expect(st.getItem('storage.tutorialLanguage')).toBe('"compose"');

    // Parent increment clears storage.* and reloads the frame.
    listeners[0]({
      source: parentWin,
      data: {type: 'aether:params', params: {storageResetEpoch: 1}},
    });
    expect(reloadCount).toBe(1);
    expect(st.getItem('storage.tutorialLanguage')).toBeNull();
    expect(g.window?.name).not.toContain('tutorialLanguage');
  });

  it('does not bind opaque-origin storageResetEpoch listener on normal origins', () => {
    const listeners: Array<(e: unknown) => void> = [];
    const loc = {
      origin: 'https://aetherux.dev',
      href: 'https://aetherux.dev/index.html',
    };
    g.location = loc;
    g.window = {
      origin: 'https://aetherux.dev',
      name: '',
      location: loc,
      parent: {id: 'other'},
      addEventListener: (type: string, fn: (e: unknown) => void) => {
        if (type === 'message') listeners.push(fn);
      },
    };
    initStorage();
    expect(listeners.length).toBe(0);
  });
});
