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

// The web host of MCP App embeds (src/plugins/iframe.ts): resolution, slot
// state, lifecycle actions, error-boundary propagation and the host side of
// the SEP-1865 bridge (contracts C3 / C4), driven through fakes of the page.

import {
  MCP_APP_HANDSHAKE_TIMEOUT_MS,
  MCP_APP_PROTOCOL_VERSION,
  McpAppFrame,
  McpAppHost,
  McpAppHostDeps,
  frameAllowList,
  parseEmbedTable,
  stableJson,
  toolResultParams,
  validateResolution,
} from '../../src/plugins/iframe';

const ORIGIN = 'https://app.example';

/** A JSON-RPC message the host posted. */
interface Posted {
  jsonrpc?: string;
  id?: unknown;
  method?: string;
  params?: unknown;
  result?: unknown;
  error?: {code: number; message: string};
}

class FakeWindow {
  readonly posted: Posted[] = [];
}

class FakeFrame implements McpAppFrame {
  isConnected = true;
  contentWindow: FakeWindow | null = new FakeWindow();
  readonly style = {height: '', display: ''};
  readonly attrs = new Map<string, string>([
    ['sandbox', 'allow-scripts allow-same-origin'],
  ]);
  private listeners = new Map<string, Set<() => void>>();
  boundary: {errors: Error[]; reset?: () => void} | null = null;

  getAttribute(name: string): string | null {
    return this.attrs.get(name) ?? null;
  }
  setAttribute(name: string, value: string): void {
    this.attrs.set(name, value);
  }
  removeAttribute(name: string): void {
    this.attrs.delete(name);
  }
  addEventListener(type: string, cb: () => void): void {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)!.add(cb);
  }
  removeEventListener(type: string, cb: () => void): void {
    this.listeners.get(type)?.delete(cb);
  }
  fire(type: string): void {
    for (const cb of Array.from(this.listeners.get(type) ?? [])) cb();
  }
  /** Messages the host posted to this frame. */
  get posted(): Posted[] {
    return this.contentWindow?.posted ?? [];
  }
}

interface Harness {
  host: McpAppHost;
  frame: FakeFrame;
  state: Record<string, unknown>;
  exprs: Record<string, (event?: Record<string, unknown>) => unknown>;
  actions: Array<{id: string; event: Record<string, unknown>}>;
  fetches: string[];
  fetchResponse: {ok: boolean; status: number; body: unknown} | Error;
  readResource: ((args: Record<string, unknown>) => unknown) | undefined;
  timers: Array<{cb: () => void; ms: number; cleared: boolean}>;
  opened: string[];
  theme: 'light' | 'dark';
  table: {isConnected: boolean; textContent: string};
  /** Sends a message from the frame (or from `source`). */
  send(data: unknown, source?: unknown): boolean;
  /** Lets pending promise callbacks run. */
  flush(): Promise<void>;
}

function makeHarness(spec: Record<string, unknown>): Harness {
  const h: Partial<Harness> = {};
  const frame = new FakeFrame();
  const state: Record<string, unknown> = {};
  const exprs: Harness['exprs'] = {};
  const actions: Harness['actions'] = [];
  const fetches: string[] = [];
  const timers: Harness['timers'] = [];
  const opened: string[] = [];
  Object.assign(h, {
    frame,
    state,
    exprs,
    actions,
    fetches,
    timers,
    opened,
    theme: 'light',
    readResource: undefined,
    fetchResponse: {
      ok: true,
      status: 200,
      body: {
        format: 'html',
        url: '/_aether/api/v1/mcp_apps/resource?server=flights&uri=x&v=1',
        meta: {permissions: ['camera']},
        trusted: false,
      },
    },
  });
  const deps: McpAppHostDeps = {
    evalExpr: (id, event) => {
      const fn = exprs[id];
      if (!fn) throw new Error(`no expr ${id}`);
      return fn(event);
    },
    executeAction: (id, _frame, event) => {
      if (id === 'a_throws') throw new Error('handler failed');
      actions.push({id, event});
      return true;
    },
    setState: (delta) => {
      for (const [k, v] of Object.entries(delta)) state[k] = v;
      h.host?.sync();
    },
    readResource: () => h.readResource,
    fetch: (url) => {
      fetches.push(url);
      const r = h.fetchResponse!;
      if (r instanceof Error) return Promise.reject(r);
      return Promise.resolve({
        ok: r.ok,
        status: r.status,
        json: () => Promise.resolve(r.body),
      });
    },
    createAbort: () => ({signal: {}, abort: () => {}}),
    origin: () => ORIGIN,
    hostContext: () => ({
      theme: h.theme!,
      variables: {'--color-text-primary': '#111'},
    }),
    openUrl: (url) => opened.push(url),
    post: (target, message) =>
      (target as FakeWindow).posted.push(message as Posted),
    clientVersion: () => '1.2.3',
    triggerBoundary: (f, error, onReset) => {
      const ff = f as FakeFrame;
      if (!ff.boundary) return false;
      ff.boundary.errors.push(error);
      ff.boundary.reset = onReset;
      return true;
    },
    setTimeout: (cb, ms) => {
      const t = {cb, ms, cleared: false};
      timers.push(t);
      return t;
    },
    clearTimeout: (handle) => {
      (handle as {cleared: boolean}).cleared = true;
    },
  };
  h.host = new McpAppHost(deps);
  h.table = {
    isConnected: true,
    textContent: JSON.stringify([
      {
        i: 'seat_map',
        s: 'flights',
        u: null,
        ue: null,
        in: null,
        re: null,
        tr: null,
        dm: 'inline',
        a: {},
        ...spec,
      },
    ]),
  };
  h.send = (data, source) =>
    h.host!.handleMessage({source: source ?? frame.contentWindow, data});
  h.flush = async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  };
  return h as Harness;
}

async function started(h: Harness): Promise<void> {
  h.host.addTable(h.table, (id) => (id === 'seat_map' ? h.frame : null));
  await h.flush();
}

/** Resolves, loads and completes the SEP-1865 handshake. */
async function readyHarness(spec: Record<string, unknown>): Promise<Harness> {
  const h = makeHarness(spec);
  await started(h);
  h.frame.fire('load');
  h.send({jsonrpc: '2.0', id: 1, method: 'ui/initialize', params: {}});
  h.send({jsonrpc: '2.0', method: 'ui/notifications/initialized'});
  return h;
}

function lastReply(h: Harness, id: unknown): Posted {
  return [...h.frame.posted].reverse().find((m) => m.id === id) ?? {};
}

describe('mcp_app_host: pure helpers', () => {
  it("maps only a trusted embed's known permissions to Permissions-Policy names", () => {
    expect(
      frameAllowList(['camera', 'clipboardWrite', 'bogus', 'camera'], true),
    ).toBe('camera; clipboard-write');
    expect(frameAllowList(['camera'], false)).toBe('');
    expect(frameAllowList('camera', true)).toBe('');
  });

  it('accepts html with an http(s) URL or inline HTML and nothing else', () => {
    expect(
      validateResolution(
        {format: 'html', url: '/x', trusted: true},
        ORIGIN,
        false,
      ),
    ).toEqual({
      url: `${ORIGIN}/x`,
      html: null,
      allow: '',
      trusted: true,
    });
    expect(
      validateResolution(
        {format: 'html', html: '<p>', trusted: true},
        ORIGIN,
        true,
      ).trusted,
    ).toBe(false);
    const kind = (raw: unknown) => {
      try {
        validateResolution(raw, ORIGIN, false);
        return 'ok';
      } catch (e: unknown) {
        return (e as {kind?: string}).kind;
      }
    };
    expect(kind({format: 'aether', url: '/x'})).toBe('format');
    expect(kind({format: 'html', url: 'javascript:alert(1)'})).toBe('policy');
    expect(kind({format: 'html', url: 'data:text/html,x'})).toBe('policy');
    expect(kind({format: 'html'})).toBe('resolve');
    expect(kind(null)).toBe('resolve');
    expect(kind({error: 'nope', kind: 'policy'})).toBe('policy');
    expect(kind({error: 'nope', kind: 'weird'})).toBe('resolve');
  });

  it('drops malformed table entries', () => {
    const specs = parseEmbedTable(
      JSON.stringify([
        {i: 'ok', u: 'ui://a/b', a: {onLoad: 'a_1', bad: 3}},
        {i: 'bad id', u: 'ui://a/b'},
        {i: 'no_uri'},
        'x',
      ]),
    );
    expect(specs.map((s) => s.i)).toEqual(['ok']);
    expect(specs[0].a).toEqual({onLoad: 'a_1'});
    expect(parseEmbedTable('not json')).toEqual([]);
  });

  it('compares values deeply, whatever the key order', () => {
    expect(stableJson({b: 1, a: [1, {d: 2, c: 3}]})).toBe(
      stableJson({a: [1, {c: 3, d: 2}], b: 1}),
    );
    const cyclic: Record<string, unknown> = {};
    cyclic.self = cyclic;
    expect(stableJson(cyclic)).toBeUndefined();
  });

  it('wraps a plain result as a CallToolResult', () => {
    expect(toolResultParams({content: [{type: 'text', text: 'x'}]})).toEqual({
      content: [{type: 'text', text: 'x'}],
    });
    expect(toolResultParams({seat: '4A'})).toEqual({
      content: [{type: 'text', text: '{"seat":"4A"}'}],
      structuredContent: {seat: '4A'},
    });
    expect(toolResultParams('done')).toEqual({
      content: [{type: 'text', text: 'done'}],
    });
  });
});

describe('mcp_app_host: resolution and slot state (C3)', () => {
  it('resolves through the Aether server, loads the frame and runs onLoad', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map', a: {onLoad: 'a_load'}});
    await started(h);
    expect(h.fetches).toEqual([
      `${ORIGIN}/_aether/api/v1/mcp_apps/resolve?uri=ui%3A%2F%2Fflights%2Fseat-map&server=flights&accept=html`,
    ]);
    expect(h.state['mcp_apps.seat_map.status']).toBe('ready');
    expect(h.state['mcp_apps.seat_map.format']).toBe('html');
    expect(h.state['mcp_apps.seat_map.error']).toBeNull();
    expect(h.frame.getAttribute('src')).toBe(
      `${ORIGIN}/_aether/api/v1/mcp_apps/resource?server=flights&uri=x&v=1`,
    );
    expect(h.frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(h.frame.getAttribute('allow')).toBeNull(); // untrusted: no permissions
    expect(h.frame.getAttribute('loading')).toBe('lazy');
    expect(h.actions).toEqual([{id: 'a_load', event: {format: 'html'}}]);
  });

  it('grants a trusted server embed its permissions', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map'});
    h.fetchResponse = {
      ok: true,
      status: 200,
      body: {
        format: 'html',
        url: '/m',
        meta: {permissions: ['camera', 'geolocation']},
        trusted: true,
      },
    };
    await started(h);
    expect(h.frame.getAttribute('allow')).toBe('camera; geolocation');
  });

  it('prefers the mcp.readResource host function and never trusts it', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map'});
    const calls: unknown[] = [];
    h.readResource = (args) => {
      calls.push(args);
      return Promise.resolve({
        format: 'html',
        html: '<p>hi</p>',
        meta: {permissions: ['camera']},
        trusted: true,
      });
    };
    await started(h);
    expect(h.fetches).toEqual([]);
    expect(calls).toEqual([
      {
        server: 'flights',
        uri: 'ui://flights/seat-map',
        accept: ['html'],
        embedId: 'seat_map',
      },
    ]);
    expect(h.frame.getAttribute('srcdoc')).toBe('<p>hi</p>');
    expect(h.frame.getAttribute('allow')).toBeNull();
  });

  it('reports resolver errors with their kind, runs onError and trips the boundary', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map', a: {onError: 'a_err'}});
    h.fetchResponse = {
      ok: false,
      status: 404,
      body: {error: 'no route', kind: 'resolve'},
    };
    h.frame.boundary = {errors: []};
    await started(h);
    expect(h.state['mcp_apps.seat_map.status']).toBe('error');
    expect(h.state['mcp_apps.seat_map.error']).toBe('no route');
    expect(h.state['mcp_apps.seat_map.kind']).toBe('resolve');
    expect(h.actions).toEqual([
      {id: 'a_err', event: {error: 'no route', kind: 'resolve'}},
    ]);
    expect(h.frame.boundary.errors.length).toBe(1);
    expect(h.frame.getAttribute('src')).toBe('about:blank');

    // The boundary's reset re-resolves.
    h.fetchResponse = {
      ok: true,
      status: 200,
      body: {format: 'html', url: '/ok'},
    };
    h.frame.boundary.reset!();
    await h.flush();
    expect(h.fetches.length).toBe(2);
    expect(h.state['mcp_apps.seat_map.status']).toBe('ready');
  });

  it('maps network failures, policy and format refusals to their kinds', async () => {
    for (const [response, kind] of [
      [new Error('offline'), 'resolve'],
      [
        {ok: false, status: 403, body: {error: 'denied', kind: 'policy'}},
        'policy',
      ],
      [
        {ok: true, status: 200, body: {format: 'aether', url: '/x.pb'}},
        'format',
      ],
      [
        {
          ok: true,
          status: 200,
          body: {format: 'html', url: 'javascript:alert(1)'},
        },
        'policy',
      ],
      [{ok: false, status: 502, body: 'not json'}, 'resolve'],
    ] as const) {
      const h = makeHarness({u: 'ui://flights/seat-map'});
      h.fetchResponse = response as Harness['fetchResponse'];
      await started(h);
      expect(h.state['mcp_apps.seat_map.kind'])
        .withContext(JSON.stringify(response))
        .toBe(kind);
      expect(h.frame.getAttribute('src')).not.toContain('javascript');
    }
  });

  it('refuses a URI that is not ui:// without asking a resolver', async () => {
    const h = makeHarness({u: 'https://evil.example/app'});
    await started(h);
    expect(h.fetches).toEqual([]);
    expect(h.state['mcp_apps.seat_map.kind']).toBe('resolve');
  });

  it('re-resolves when the URI expression changes and drops stale answers', async () => {
    const h = makeHarness({ue: 'e_uri'});
    let uri = 'ui://flights/a';
    h.exprs['e_uri'] = () => uri;
    const pending: Array<(v: unknown) => void> = [];
    h.readResource = () => new Promise((resolve) => pending.push(resolve));
    await started(h);
    expect(h.state['mcp_apps.seat_map.status']).toBe('loading');
    uri = 'ui://flights/b';
    h.host.sync();
    await h.flush();
    expect(pending.length).toBe(2);
    pending[1]({format: 'html', url: '/b'});
    await h.flush();
    pending[0]({format: 'html', url: '/a'}); // stale: ignored
    await h.flush();
    expect(h.frame.getAttribute('src')).toBe(`${ORIGIN}/b`);
    // An unchanged URI does not resolve again.
    h.host.sync();
    await h.flush();
    expect(pending.length).toBe(2);
  });

  it('fails the handshake when the loaded app never sends ui/initialize', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map', a: {onError: 'a_err'}});
    await started(h);
    expect(h.timers.length).toBe(0); // the clock starts on load (frames load lazily)
    h.frame.fire('load');
    expect(h.timers.length).toBe(1);
    expect(h.timers[0].ms).toBe(MCP_APP_HANDSHAKE_TIMEOUT_MS);
    h.timers[0].cb();
    expect(h.state['mcp_apps.seat_map.kind']).toBe('handshake');
    expect(h.actions.map((a) => a.id)).toEqual(['a_err']);
  });

  it('disposes the embeds of a table that left the document', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map'});
    await started(h);
    expect(h.host.embedIds()).toEqual(['seat_map']);
    h.table.isConnected = false;
    h.host.prune();
    expect(h.host.embedIds()).toEqual([]);
    expect(h.send({jsonrpc: '2.0', id: 1, method: 'ui/initialize'})).toBe(
      false,
    );
  });
});

describe('mcp_app_host: SEP-1865 bridge (C4)', () => {
  it('answers ui/initialize with the host context and clears the handshake clock', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map', dm: 'pip'});
    await started(h);
    h.frame.fire('load');
    expect(
      h.send({jsonrpc: '2.0', id: 'init', method: 'ui/initialize', params: {}}),
    ).toBe(true);
    expect(h.timers[0].cleared).toBe(true);
    expect(lastReply(h, 'init')).toEqual({
      jsonrpc: '2.0',
      id: 'init',
      result: {
        protocolVersion: MCP_APP_PROTOCOL_VERSION,
        hostInfo: {name: 'aetherux', version: '1.2.3'},
        hostCapabilities: {openLinks: {}, serverTools: {}, logging: {}},
        hostContext: {
          theme: 'light',
          displayMode: 'pip',
          availableDisplayModes: ['inline'],
          styles: {variables: {'--color-text-primary': '#111'}},
        },
      },
    });
  });

  it('sends tool-input / tool-result only once initialized, and again on change', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map', in: 'e_in', re: 'e_re'});
    let input: unknown = {flight: 'LX1'};
    let result: unknown = null;
    h.exprs['e_in'] = () => input;
    h.exprs['e_re'] = () => result;
    await started(h);
    h.frame.fire('load');
    h.send({jsonrpc: '2.0', id: 1, method: 'ui/initialize'});
    const notes = () =>
      h.frame.posted.filter((m) =>
        m.method?.startsWith('ui/notifications/tool'),
      );
    expect(notes()).toEqual([]); // not before `initialized`
    h.send({jsonrpc: '2.0', method: 'ui/notifications/initialized'});
    expect(notes()).toEqual([
      {
        jsonrpc: '2.0',
        method: 'ui/notifications/tool-input',
        params: {arguments: {flight: 'LX1'}},
      },
    ]);
    h.host.sync(); // nothing changed
    expect(notes().length).toBe(1);
    input = {flight: 'LX1'}; // deep-equal: not re-sent
    h.host.sync();
    expect(notes().length).toBe(1);
    result = {seat: '4A'};
    input = {flight: 'LX2'};
    h.host.sync();
    expect(notes().slice(1)).toEqual([
      {
        jsonrpc: '2.0',
        method: 'ui/notifications/tool-input',
        params: {arguments: {flight: 'LX2'}},
      },
      {
        jsonrpc: '2.0',
        method: 'ui/notifications/tool-result',
        params: {
          content: [{type: 'text', text: '{"seat":"4A"}'}],
          structuredContent: {seat: '4A'},
        },
      },
    ]);
  });

  it('notifies a theme change', async () => {
    const h = await readyHarness({u: 'ui://flights/seat-map'});
    h.theme = 'dark';
    h.host.sync();
    expect(h.frame.posted.pop()).toEqual({
      jsonrpc: '2.0',
      method: 'ui/notifications/host-context-changed',
      params: {
        theme: 'dark',
        styles: {variables: {'--color-text-primary': '#111'}},
      },
    });
  });

  it('routes tools/call to onToolCall and replies with the tool-call result', async () => {
    const h = await readyHarness({
      u: 'ui://flights/seat-map',
      tr: 'e_tr',
      a: {onToolCall: 'a_tool'},
    });
    h.exprs['e_tr'] = (event) => ({
      content: [
        {
          type: 'text',
          text: `booked ${(event as {name?: string} | undefined)?.name}`,
        },
      ],
    });
    h.send({
      jsonrpc: '2.0',
      id: 7,
      method: 'tools/call',
      params: {name: 'book', arguments: {seat: '4A'}},
    });
    expect(h.actions).toEqual([
      {id: 'a_tool', event: {name: 'book', arguments: {seat: '4A'}}},
    ]);
    expect(lastReply(h, 7)).toEqual({
      jsonrpc: '2.0',
      id: 7,
      result: {content: [{type: 'text', text: 'booked book'}]},
    });
  });

  it('replies {} without a tool-call result, and an error when the handler throws', async () => {
    const h = await readyHarness({
      u: 'ui://flights/seat-map',
      a: {onToolCall: 'a_tool', onMessage: 'a_throws'},
    });
    h.send({jsonrpc: '2.0', id: 1, method: 'tools/call', params: {name: 'x'}});
    expect(lastReply(h, 1).result).toEqual({});
    h.send({jsonrpc: '2.0', id: 2, method: 'tools/call', params: {}});
    expect(lastReply(h, 2).error?.code).toBe(-32602);
    h.send({
      jsonrpc: '2.0',
      id: 3,
      method: 'ui/message',
      params: {role: 'user', content: []},
    });
    expect(lastReply(h, 3).error?.code).toBe(-32603);
    // A failing handler is the app's error to see, not the embed's.
    expect(h.state['mcp_apps.seat_map.status']).toBe('ready');
  });

  it('routes ui/message and ui/update-model-context and replies {}', async () => {
    const h = await readyHarness({
      u: 'ui://flights/seat-map',
      a: {onMessage: 'a_msg', onContextUpdate: 'a_ctx'},
    });
    h.send({
      jsonrpc: '2.0',
      id: 1,
      method: 'ui/message',
      params: {role: 'user', content: [{type: 'text', text: 'hi'}]},
    });
    h.send({
      jsonrpc: '2.0',
      id: 2,
      method: 'ui/update-model-context',
      params: {content: [{type: 'text', text: 'ctx'}]},
    });
    expect(h.actions.map((a) => a.id)).toEqual(['a_msg', 'a_ctx']);
    expect(lastReply(h, 1).result).toEqual({});
    expect(lastReply(h, 2).result).toEqual({});
  });

  it('opens only http(s) links, through onOpenLink when there is one', async () => {
    const h = await readyHarness({u: 'ui://flights/seat-map'});
    h.send({
      jsonrpc: '2.0',
      id: 1,
      method: 'ui/open-link',
      params: {url: 'https://airline.example/x'},
    });
    expect(h.opened).toEqual(['https://airline.example/x']);
    expect(lastReply(h, 1).result).toEqual({});
    h.send({
      jsonrpc: '2.0',
      id: 2,
      method: 'ui/open-link',
      params: {url: 'javascript:alert(1)'},
    });
    expect(lastReply(h, 2).error?.code).toBe(-32602);
    expect(h.opened.length).toBe(1);

    const g = await readyHarness({
      u: 'ui://flights/seat-map',
      a: {onOpenLink: 'a_link'},
    });
    g.send({
      jsonrpc: '2.0',
      id: 1,
      method: 'ui/open-link',
      params: {url: 'https://airline.example/y'},
    });
    expect(g.opened).toEqual([]);
    expect(g.actions).toEqual([
      {id: 'a_link', event: {url: 'https://airline.example/y'}},
    ]);
  });

  it('applies size-changed, answers display-mode requests inline and unknown methods with -32601', async () => {
    const h = await readyHarness({u: 'ui://flights/seat-map'});
    h.send({
      jsonrpc: '2.0',
      method: 'ui/notifications/size-changed',
      params: {width: 300, height: 412.2},
    });
    expect(h.frame.style.height).toBe('413px');
    h.send({
      jsonrpc: '2.0',
      method: 'ui/notifications/size-changed',
      params: {height: 1e9},
    });
    expect(h.frame.style.height).toBe('20000px');
    h.send({
      jsonrpc: '2.0',
      method: 'ui/notifications/size-changed',
      params: {height: -1},
    });
    expect(h.frame.style.height).toBe('20000px');
    h.send({
      jsonrpc: '2.0',
      id: 1,
      method: 'ui/request-display-mode',
      params: {mode: 'fullscreen'},
    });
    expect(lastReply(h, 1).result).toEqual({mode: 'inline'});
    h.send({jsonrpc: '2.0', id: 2, method: 'resources/read', params: {}});
    expect(lastReply(h, 2).error?.code).toBe(-32601);
  });

  it('refuses requests before ui/initialize', async () => {
    const h = makeHarness({
      u: 'ui://flights/seat-map',
      a: {onToolCall: 'a_tool'},
    });
    await started(h);
    h.send({jsonrpc: '2.0', id: 1, method: 'tools/call', params: {name: 'x'}});
    expect(lastReply(h, 1).error?.code).toBe(-32600);
    expect(h.actions).toEqual([]);
  });

  it('ignores messages from other windows and consumes every message of its frame', async () => {
    const h = await readyHarness({
      u: 'ui://flights/seat-map',
      a: {onToolCall: 'a_tool'},
    });
    const stranger = new FakeWindow();
    expect(
      h.send(
        {jsonrpc: '2.0', id: 1, method: 'tools/call', params: {name: 'x'}},
        stranger,
      ),
    ).toBe(false);
    expect(h.actions).toEqual([]);
    // Non-JSON-RPC traffic from the embed is swallowed, not forwarded.
    expect(h.send({type: 'aether:message', data: 1})).toBe(true);
    expect(h.send('raw')).toBe(true);
  });

  it('answers nothing while a resolution is in flight or after a failure', async () => {
    const h = makeHarness({u: 'ui://flights/seat-map'});
    h.readResource = () => new Promise(() => {});
    await started(h);
    expect(h.send({jsonrpc: '2.0', id: 1, method: 'ui/initialize'})).toBe(true);
    expect(h.frame.posted).toEqual([]);
  });

  it('tears the old app down before loading a new URI', async () => {
    const h = await readyHarness({ue: 'e_uri'});
    let uri = 'ui://flights/a';
    h.exprs['e_uri'] = () => uri;
    h.host.retry('seat_map');
    await h.flush();
    h.frame.fire('load');
    h.send({jsonrpc: '2.0', id: 1, method: 'ui/initialize'});
    h.send({jsonrpc: '2.0', method: 'ui/notifications/initialized'});
    uri = 'ui://flights/b';
    h.host.sync();
    expect(
      h.frame.posted.some((m) => m.method === 'ui/resource-teardown'),
    ).toBe(true);
  });
});
