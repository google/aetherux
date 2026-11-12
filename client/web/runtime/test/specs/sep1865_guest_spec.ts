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

// The MCP App guest bridge (src/plugins/mcp_app_guest.ts, SEP-1865): the
// handshake, the reserved `mcp.*` state writes, `Aether.mcpApp`, size reports,
// teardown, and the message hygiene (only the parent, only at its origin,
// never a wildcard target). The node tier drives the bridge with a fake
// window; the DOM tier applies a host context to a real document and writes
// through a booted page's real state plugin.

import {
  MCP_APP_PROTOCOL_VERSION,
  MCP_REQUEST_TIMEOUT_MS,
  McpAppError,
  McpAppGuest,
  applyHostContext,
  createMcpAppApi,
  isMcpAppGuest,
  resetMcpAppGuestForTests,
  resolveHostOrigin,
  startMcpAppGuest,
  toPlainJson,
  type GuestWindow,
} from '../../src/plugins/mcp_app_guest';
import {bootGoldenPage, describeDom, type BootedPage} from '../harness';

const HOST = 'https://host.example';

interface RpcMsg {
  jsonrpc?: string;
  id?: string | number;
  method?: string;
  params?: Record<string, unknown> & {
    protocolVersion?: string;
    appInfo?: {name?: string};
    appCapabilities?: {availableDisplayModes?: string[]};
    height?: number;
  };
  result?: unknown;
  error?: {code: number; message: string};
}

interface Posted {
  msg: RpcMsg;
  origin: string;
}

class FakeResizeObserver {
  static instances: FakeResizeObserver[] = [];
  observed: unknown[] = [];
  disconnected = false;
  constructor(readonly cb: () => void) {
    FakeResizeObserver.instances.push(this);
  }
  observe(el: unknown): void {
    this.observed.push(el);
  }
  disconnect(): void {
    this.disconnected = true;
  }
}

function fakeElement() {
  const props: Record<string, string> = {};
  const attrs: Record<string, string> = {};
  const classes = new Set<string>();
  let height = 300;
  return {
    props,
    attrs,
    classes,
    setHeight(h: number) {
      height = h;
    },
    style: {
      height: '',
      colorScheme: '',
      setProperty(k: string, v: string) {
        props[k] = v;
      },
      removeProperty(k: string) {
        delete props[k];
      },
    },
    setAttribute(k: string, v: string) {
      attrs[k] = v;
    },
    classList: {
      toggle(c: string, on: boolean) {
        if (on) classes.add(c);
        else classes.delete(c);
      },
    },
    getBoundingClientRect() {
      return {width: 400, height};
    },
    appendChild(_: unknown) {},
  };
}

function fakeWindow(
  options: {ancestor?: string | null; referrer?: string} = {},
) {
  const posted: Posted[] = [];
  const listeners = new Set<
    (e: {data: unknown; source: unknown; origin: string}) => void
  >();
  const timers = new Map<number, () => void>();
  let nextTimer = 0;
  const state: Record<string, unknown> = {};
  const html = fakeElement();
  const styleEls: Record<string, {id: string; textContent: string}> = {};
  const parent = {
    postMessage(msg: unknown, origin: string) {
      posted.push({msg: JSON.parse(JSON.stringify(msg)) as RpcMsg, origin});
    },
  };
  const hostFns = new Map<
    string,
    {
      fn: (callInfo: {args?: Record<string, unknown>}) => unknown;
      opts: unknown;
    }
  >();
  const dispatched: string[] = [];
  const raw = {
    parent,
    location: {
      search: '',
      ancestorOrigins:
        options.ancestor === null ? undefined : [options.ancestor ?? HOST],
    },
    document: {
      referrer: options.referrer ?? '',
      documentElement: html,
      body: fakeElement(),
      head: {
        appendChild(el: {id: string; textContent: string}) {
          styleEls[el.id] = el;
        },
      },
      getElementById: (id: string) => styleEls[id] ?? null,
      createElement: () => ({id: '', textContent: ''}),
    },
    addEventListener: (
      _: string,
      fn: (e: {data: unknown; source: unknown; origin: string}) => void,
    ) => listeners.add(fn),
    removeEventListener: (
      _: string,
      fn: (e: {data: unknown; source: unknown; origin: string}) => void,
    ) => listeners.delete(fn),
    setTimeout: (fn: () => void) => {
      timers.set(++nextTimer, fn);
      return nextTimer;
    },
    clearTimeout: (id: unknown) => timers.delete(id as number),
    requestAnimationFrame: (fn: () => void) => fn(),
    ResizeObserver: FakeResizeObserver,
    CustomEvent: class {
      constructor(readonly type: string) {}
    },
    dispatched,
    dispatchEvent(e: {type: string}) {
      dispatched.push(e.type);
      return true;
    },
    innerWidth: 400,
    __AE_MCP_APP__: true as unknown,
    Aether: {
      applyStateUpdateImmediate(delta: Record<string, unknown>) {
        Object.assign(state, delta);
      },
      host: {
        register(
          id: string,
          fn: (callInfo: {args?: Record<string, unknown>}) => unknown,
          opts?: unknown,
        ) {
          hostFns.set(id, {fn, opts});
        },
        isRegistered: (id: string) => hostFns.has(id),
      },
    },
  };
  const w = raw as unknown as GuestWindow & typeof raw;
  return {
    w,
    posted,
    state,
    html,
    styleEls,
    hostFns,
    /** Delivers a message as if posted by `source` from `origin`. */
    deliver(data: unknown, source: unknown = parent, origin = HOST) {
      for (const fn of Array.from(listeners)) fn({data, source, origin});
    },
    /** Fires every pending timer (timeouts, the teardown cap). */
    fireTimers() {
      const due = Array.from(timers.values());
      timers.clear();
      for (const fn of due) fn();
    },
    listenerCount: () => listeners.size,
  };
}

function flush(): Promise<void> {
  return new Promise<void>((resolve) => setTimeout(resolve, 0));
}

/** Starts a guest and completes its handshake with `hostContext`. */
async function connected(
  hostContext: Record<string, unknown> = {theme: 'dark'},
  f = fakeWindow(),
) {
  const guest = new McpAppGuest(f.w, HOST);
  const ready = guest.start();
  const init = f.posted[0].msg;
  f.deliver({
    jsonrpc: '2.0',
    id: init.id,
    result: {
      protocolVersion: MCP_APP_PROTOCOL_VERSION,
      hostInfo: {name: 'host', version: '1'},
      hostCapabilities: {},
      hostContext,
    },
  });
  await ready;
  return {guest, ...f};
}

describe('mcp_app_guest activation and origin', () => {
  it('is active only in a frame, with the flag or ?aether_mcp_app=1', () => {
    const f = fakeWindow();
    expect(isMcpAppGuest(f.w)).toBeTrue();
    f.w.__AE_MCP_APP__ = undefined;
    expect(isMcpAppGuest(f.w)).toBeFalse();
    f.w.location.search = '?x=1&aether_mcp_app=1';
    expect(isMcpAppGuest(f.w)).toBeTrue();
    f.w.location.search = '?aether_mcp_app=0';
    expect(isMcpAppGuest(f.w)).toBeFalse();
    const top: Record<string, unknown> = {
      __AE_MCP_APP__: true,
      location: {search: ''},
    };
    top.parent = top;
    expect(isMcpAppGuest(top as unknown as GuestWindow)).toBeFalse();
    top.__AE_MCP_NATIVE_HOST__ = true;
    expect(isMcpAppGuest(top as unknown as GuestWindow)).toBeTrue();
    expect(resolveHostOrigin(top as unknown as GuestWindow)).toBe('*');
  });

  it('pins the parent origin from ancestorOrigins, else the referrer', () => {
    expect(resolveHostOrigin(fakeWindow().w)).toBe(HOST);
    expect(
      resolveHostOrigin(
        fakeWindow({ancestor: null, referrer: 'https://chat.example/c/1?q=2'})
          .w,
      ),
    ).toBe('https://chat.example');
    // An opaque parent is not rescued by a referrer naming someone else.
    expect(
      resolveHostOrigin(
        fakeWindow({ancestor: 'null', referrer: 'https://chat.example/'}).w,
      ),
    ).toBeNull();
    expect(resolveHostOrigin(fakeWindow({ancestor: null}).w)).toBeNull();
    expect(
      resolveHostOrigin(
        fakeWindow({ancestor: null, referrer: 'about:srcdoc'}).w,
      ),
    ).toBeNull();
    expect(
      resolveHostOrigin(fakeWindow({ancestor: 'file:///tmp/x.html'}).w),
    ).toBeNull();
  });

  it('copies host values into plain JSON without prototype keys', () => {
    const hostile = JSON.parse(
      '{"a":1,"__proto__":{"polluted":true},"nested":{"constructor":{"x":1},"ok":[1,"two",null]}}',
    ) as Record<string, unknown>;
    const out = toPlainJson({...hostile, fn: () => 1, n: Infinity}) as Record<
      string,
      unknown
    >;
    expect(out).toEqual({a: 1, nested: {ok: [1, 'two', null]}});
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    expect(Object.getPrototypeOf(out)).toBe(Object.prototype);
    let deep: Record<string, unknown> = {};
    const root = deep;
    for (let i = 0; i < 100; i++) {
      const next: Record<string, unknown> = {};
      deep.next = next;
      deep = next;
    }
    expect(JSON.stringify(toPlainJson(root)).length).toBeLessThan(400);
    expect(toPlainJson(new Date(0)) as unknown).toBe(
      '1970-01-01T00:00:00.000Z',
    );
  });
});

describe('mcp_app_guest handshake', () => {
  beforeEach(() => {
    FakeResizeObserver.instances = [];
  });

  it('sends ui/initialize to the parent at its origin, never "*"', () => {
    const f = fakeWindow();
    void new McpAppGuest(f.w, HOST).start();
    expect(f.posted.length).toBe(1);
    const {msg, origin} = f.posted[0];
    expect(origin).toBe(HOST);
    expect(msg.jsonrpc).toBe('2.0');
    expect(msg.method).toBe('ui/initialize');
    expect(msg.params!.protocolVersion).toBe('2026-01-26');
    expect(msg.params!.appInfo!.name).toBe('aetherux');
    expect(msg.params!.appCapabilities!.availableDisplayModes).toEqual([
      'inline',
    ]);
  });

  it('applies the host context, then sends initialized, then sizes', async () => {
    const {posted, state, html, guest} = await connected({
      theme: 'dark',
      displayMode: 'inline',
      styles: {
        variables: {
          '--color-text-primary': '#111',
          'color': 'red',
          '--bad name': 'x',
          '--font-sans': 'Inter',
        },
        css: {fonts: '@font-face { font-family: Inter; }'},
      },
    });
    expect(guest.isInitialized).toBeTrue();
    expect(html.attrs['data-theme']).toBe('dark');
    expect(html.props).toEqual({
      '--color-text-primary': '#111',
      '--font-sans': 'Inter',
    });
    expect(state['sys.theme']).toBe('dark');
    expect(
      (state['mcp.hostContext'] as Record<string, unknown>).displayMode,
    ).toBe('inline');
    const methods = posted.map((p) => p.msg.method);
    expect(methods).toEqual([
      'ui/initialize',
      'ui/notifications/initialized',
      'ui/notifications/size-changed',
    ]);
    expect(posted[2].msg.params).toEqual({width: 400, height: 300});
    expect(posted.every((p) => p.origin === HOST)).toBeTrue();
    expect(FakeResizeObserver.instances.length).toBe(1);
  });

  it('reports a size only when it changed', async () => {
    const {posted, html} = await connected();
    const ro = FakeResizeObserver.instances[0];
    ro.cb();
    expect(
      posted.filter((p) => p.msg.method === 'ui/notifications/size-changed')
        .length,
    ).toBe(1);
    html.setHeight(512);
    ro.cb();
    const sizes = posted.filter(
      (p) => p.msg.method === 'ui/notifications/size-changed',
    );
    expect(sizes.length).toBe(2);
    expect(sizes[1].msg.params!.height).toBe(512);
  });

  it('ignores messages from other windows, other origins and non-JSON-RPC', async () => {
    const f = fakeWindow();
    const guest = new McpAppGuest(f.w, HOST);
    const ready = guest.start();
    const id = f.posted[0].msg.id;
    const reply = {
      jsonrpc: '2.0',
      id,
      result: {
        protocolVersion: MCP_APP_PROTOCOL_VERSION,
        hostContext: {theme: 'dark'},
      },
    };
    f.deliver(reply, {} /* another window */);
    f.deliver(reply, f.w.parent, 'https://evil.example');
    f.deliver({id, result: {}}); // not JSON-RPC
    f.deliver('{"jsonrpc":"2.0"}');
    await flush();
    expect(guest.isInitialized).toBeFalse();
    f.deliver(reply);
    await ready;
    expect(guest.isInitialized).toBeTrue();
  });

  it('holds requests until the handshake, then sends them in order', async () => {
    const f = fakeWindow();
    const guest = new McpAppGuest(f.w, HOST);
    const ready = guest.start();
    const pending = guest.request('tools/call', {name: 'a', arguments: {}});
    expect(f.posted.map((p) => p.msg.method)).toEqual(['ui/initialize']);
    f.deliver({
      jsonrpc: '2.0',
      id: f.posted[0].msg.id,
      result: {protocolVersion: MCP_APP_PROTOCOL_VERSION, hostContext: {}},
    });
    await ready;
    const call = f.posted.find((p) => p.msg.method === 'tools/call')!;
    expect(call).toBeDefined();
    f.deliver({jsonrpc: '2.0', id: call.msg.id, result: {content: []}});
    expect(await pending).toEqual({content: []});
  });

  it('fails waiting calls when ui/initialize is never answered', async () => {
    const f = fakeWindow();
    const guest = new McpAppGuest(f.w, HOST);
    const ready = guest.start().catch((e) => e);
    const pending = guest.request('ui/message', {}).catch((e) => e);
    f.fireTimers(); // MCP_REQUEST_TIMEOUT_MS elapses
    expect(MCP_REQUEST_TIMEOUT_MS).toBeGreaterThan(0);
    expect(await ready).toEqual(jasmine.any(McpAppError));
    expect(await pending).toEqual(jasmine.any(McpAppError));
    expect(f.listenerCount()).toBe(0);
  });
});

describe('mcp_app_guest state and requests', () => {
  it('writes the reserved mcp.* keys from the host notifications', async () => {
    const {deliver, state} = await connected();
    const note = (method: string, params: unknown) =>
      deliver({jsonrpc: '2.0', method, params});

    note('ui/notifications/tool-input-partial', {arguments: {flight: 'UA'}});
    expect(state['mcp.input']).toEqual({flight: 'UA'});
    expect(state['mcp.isStreaming']).toBeTrue();
    expect(state['mcp.cancelled']).toBeFalse();

    note('ui/notifications/tool-input', {arguments: {flight: 'UA123'}});
    expect(state['mcp.input']).toEqual({flight: 'UA123'});
    expect(state['mcp.isStreaming']).toBeFalse();

    note('ui/notifications/tool-result', {
      content: [{type: 'text', text: 'ok'}],
      structuredContent: {seats: 3},
    });
    expect(state['mcp.result']).toEqual({
      content: [{type: 'text', text: 'ok'}],
      structuredContent: {seats: 3},
    });

    note('ui/notifications/tool-cancelled', {reason: 'user'});
    expect(state['mcp.cancelled']).toBeTrue();
    expect(state['mcp.isStreaming']).toBeFalse();

    note('ui/notifications/host-context-changed', {theme: 'light'});
    expect(state['sys.theme']).toBe('light');
    expect(state['mcp.hostContext']).toEqual({theme: 'light'});

    // A malformed payload writes an empty input, never a prototype key.
    note('ui/notifications/tool-input', {
      arguments: JSON.parse('{"__proto__":{"x":1}}'),
    });
    expect(state['mcp.input']).toEqual({});
  });

  it('merges host-context-changed into the context it had', async () => {
    const {deliver, state, guest} = await connected({
      theme: 'dark',
      displayMode: 'inline',
    });
    deliver({
      jsonrpc: '2.0',
      method: 'ui/notifications/host-context-changed',
      params: {locale: 'fr-FR'},
    });
    expect(guest.hostContext).toEqual({
      theme: 'dark',
      displayMode: 'inline',
      locale: 'fr-FR',
    });
    expect(state['mcp.hostContext']).toEqual(guest.hostContext);
  });

  it('answers ping, and -32601 for any other host request', async () => {
    const {deliver, posted} = await connected();
    deliver({jsonrpc: '2.0', id: 'p1', method: 'ping', params: {}});
    deliver({jsonrpc: '2.0', id: 7, method: 'ui/unknown', params: {}});
    const replies = posted.filter((p) => p.msg.id === 'p1' || p.msg.id === 7);
    expect(replies[0].msg).toEqual({jsonrpc: '2.0', id: 'p1', result: {}});
    expect(replies[1].msg.error!.code).toBe(-32601);
    expect(replies.every((p) => p.origin === HOST)).toBeTrue();
  });

  it('resolves and rejects Aether.mcpApp calls from the host replies', async () => {
    const {guest, deliver, posted} = await connected();
    const api = createMcpAppApi(() => guest);
    expect(api.isActive).toBeTrue();

    const ok = api.callTool('get_seats', {flight: 'UA123'});
    const call = posted[posted.length - 1].msg;
    expect(call.method).toBe('tools/call');
    expect(call.params).toEqual({
      name: 'get_seats',
      arguments: {flight: 'UA123'},
    });
    deliver({
      jsonrpc: '2.0',
      id: call.id,
      result: {content: [], isError: false},
    });
    expect(await ok).toEqual({content: [], isError: false});

    const bad = api.sendMessage('hello').catch((e) => e);
    const msg = posted[posted.length - 1].msg;
    expect(msg.method).toBe('ui/message');
    expect(msg.params).toEqual({
      role: 'user',
      content: [{type: 'text', text: 'hello'}],
    });
    deliver({
      jsonrpc: '2.0',
      id: msg.id,
      error: {code: -32000, message: 'denied'},
    });
    const err = (await bad) as McpAppError;
    expect(err).toEqual(jasmine.any(McpAppError));
    expect(err.message).toBe('denied');
    expect(err.code).toBe(-32000);

    void api.updateModelContext({structuredContent: {selected: '12A'}});
    expect(posted[posted.length - 1].msg.method).toBe(
      'ui/update-model-context',
    );
    void api.requestDisplayMode('fullscreen');
    expect(posted[posted.length - 1].msg.params).toEqual({mode: 'fullscreen'});
    void api.openLink('https://example.com/a b');
    expect(posted[posted.length - 1].msg.params).toEqual({
      url: 'https://example.com/a%20b',
    });
    api.requestTeardown();
    expect(posted[posted.length - 1].msg).toEqual({
      jsonrpc: '2.0',
      method: 'ui/notifications/request-teardown',
      params: {},
    });
  });

  it('validates arguments before anything reaches the host', async () => {
    const {guest, posted} = await connected();
    const api = createMcpAppApi(() => guest);
    const before = posted.length;
    await expectAsync(
      api.openLink('javascript:alert(1)'),
    ).toBeRejectedWithError(McpAppError);
    await expectAsync(api.openLink('/relative')).toBeRejectedWithError(
      McpAppError,
    );
    await expectAsync(
      api.requestDisplayMode('maximized' as unknown as 'inline'),
    ).toBeRejectedWithError(McpAppError);
    await expectAsync(api.callTool('')).toBeRejectedWithError(McpAppError);
    await expectAsync(
      api.sendMessage(42 as unknown as string),
    ).toBeRejectedWithError(McpAppError);
    expect(posted.length).toBe(before);
  });

  it('rejects every call when the page is not an MCP App', async () => {
    const api = createMcpAppApi(() => null);
    expect(api.isActive).toBeFalse();
    expect(api.hostContext).toBeNull();
    await expectAsync(api.callTool('x')).toBeRejectedWithError(McpAppError);
    expect(() => api.requestTeardown()).not.toThrow();
  });

  it('runs teardown callbacks, answers ui/resource-teardown, then stops', async () => {
    const f = fakeWindow();
    const {guest, deliver, posted, w} = await connected({}, f);
    const api = createMcpAppApi(() => guest);
    const order: string[] = [];
    api.onTeardown(async () => {
      await flush();
      order.push('saved');
    });
    const inflight = api.callTool('slow').catch((e) => e);
    deliver({
      jsonrpc: '2.0',
      id: 'td',
      method: 'ui/resource-teardown',
      params: {},
    });
    expect(posted.some((p) => p.msg.id === 'td')).toBeFalse();
    await flush();
    await flush();
    const reply = posted.find((p) => p.msg.id === 'td');
    expect(order).toEqual(['saved']);
    expect(reply!.msg).toEqual({jsonrpc: '2.0', id: 'td', result: {}});
    expect(reply!.origin).toBe(HOST);
    expect(w.dispatched).toEqual(['aether:mcp-app-teardown']);
    expect(await inflight).toEqual(jasmine.any(McpAppError));
    expect(FakeResizeObserver.instances.pop()!.disconnected).toBeTrue();
    expect(api.isActive).toBeFalse();
    await expectAsync(api.callTool('later')).toBeRejectedWithError(McpAppError);
    expect(f.listenerCount()).toBe(0);
  });

  it('answers teardown even when a callback never settles', async () => {
    const f = fakeWindow();
    const {guest, deliver, posted} = await connected({}, f);
    guest.onTeardown(() => new Promise(() => {}));
    deliver({
      jsonrpc: '2.0',
      id: 9,
      method: 'ui/resource-teardown',
      params: {},
    });
    await flush();
    expect(posted.some((p) => p.msg.id === 9)).toBeFalse();
    f.fireTimers(); // MCP_TEARDOWN_TIMEOUT_MS elapses
    await flush();
    expect(posted.some((p) => p.msg.id === 9)).toBeTrue();
  });
});

describe('startMcpAppGuest', () => {
  afterEach(() => resetMcpAppGuestForTests());

  it('stays off when the host origin is unknown', () => {
    const f = fakeWindow({ancestor: null});
    spyOn(console, 'warn');
    expect(startMcpAppGuest(f.w)).toBeNull();
    expect(f.posted.length).toBe(0);
  });

  it('starts once and registers the callTool host function', async () => {
    const f = fakeWindow();
    const g = startMcpAppGuest(f.w)!;
    expect(g).not.toBeNull();
    expect(startMcpAppGuest(f.w)).toBe(g);
    expect(f.posted.length).toBe(1);
    const entry = f.hostFns.get('callTool')!;
    expect(entry.opts).toEqual({allowUntrusted: true});
    f.deliver({
      jsonrpc: '2.0',
      id: f.posted[0].msg.id,
      result: {protocolVersion: MCP_APP_PROTOCOL_VERSION, hostContext: {}},
    });
    await flush();
    const res = entry.fn({args: {name: 'pick', arguments: {seat: '1A'}}});
    const call = f.posted[f.posted.length - 1].msg;
    expect(call.params).toEqual({name: 'pick', arguments: {seat: '1A'}});
    f.deliver({jsonrpc: '2.0', id: call.id, result: {content: []}});
    expect(await res).toEqual({content: []});
    expect(entry.fn({args: {}})).toBeUndefined();
  });

  it('keeps an app-registered callTool', () => {
    const f = fakeWindow();
    const mine = () => 'mine';
    f.w.Aether.host.register('callTool', mine, {});
    startMcpAppGuest(f.w);
    expect(f.hostFns.get('callTool')!.fn).toBe(mine);
  });

  it('starts in a top-level native WebView host and accepts synthetic MessageEvents', async () => {
    const f = fakeWindow({ancestor: null});
    (f.w as unknown as {parent: unknown}).parent = f.w;
    f.w.__AE_MCP_NATIVE_HOST__ = true;
    (
      f.w as unknown as {postMessage: (m: unknown, o: string) => void}
    ).postMessage = (msg: unknown, origin: string) => {
      f.posted.push({msg: JSON.parse(JSON.stringify(msg)) as RpcMsg, origin});
    };
    const g = startMcpAppGuest(f.w)!;
    expect(g).not.toBeNull();
    expect(f.posted.length).toBe(1);
    expect(f.posted[0].origin).toBe('*');
    expect(f.posted[0].msg.method).toBe('ui/initialize');
    f.deliver(
      {
        jsonrpc: '2.0',
        id: f.posted[0].msg.id,
        result: {
          protocolVersion: MCP_APP_PROTOCOL_VERSION,
          hostContext: {theme: 'dark'},
        },
      },
      f.w,
      '',
    );
    await flush();
    expect(g.isInitialized).toBeTrue();
    expect(f.state['sys.theme']).toBe('dark');
  });
});

describeDom('mcp_app_guest in a document', () => {
  it('accepts plain objects of another realm, not class instances', () => {
    const page = bootGoldenPage('blank/index');
    const foreign = page.window.eval('({a: {b: [1, new Date(0)]}})');
    expect(toPlainJson(foreign) as unknown).toEqual({
      a: {b: [1, '1970-01-01T00:00:00.000Z']},
    });
    class Thing {
      x = 1;
    }
    expect(toPlainJson({t: new Thing(), m: new Map()}) as unknown).toEqual({});
    page.close();
  });

  it('applies variables, theme and fonts to a real document', () => {
    const page = bootGoldenPage('blank/index');
    const document = page.document;
    const delta = applyHostContext({document} as unknown as GuestWindow, {
      theme: 'dark',
      styles: {
        variables: {'--color-background-primary': '#000', '--x;y': 'z'},
        css: {fonts: '@font-face{font-family:A}'},
      },
    });
    const root = document.documentElement;
    expect(delta).toEqual({'sys.theme': 'dark'});
    expect(root.getAttribute('data-theme')).toBe('dark');
    expect(root.classList.contains('theme-dark')).toBeTrue();
    expect(root.style.getPropertyValue('--color-background-primary')).toBe(
      '#000',
    );
    const fonts = document.getElementById('__AE_MCP_HOST_FONTS__');
    expect(fonts.tagName).toBe('STYLE');
    expect(fonts.textContent).toBe('@font-face{font-family:A}');
    applyHostContext({document} as unknown as GuestWindow, {
      theme: 'sepia',
      styles: {variables: {'--color-background-primary': null}},
    });
    expect(root.getAttribute('data-theme')).toBe('dark');
    expect(root.style.getPropertyValue('--color-background-primary')).toBe('');
    page.close();
  });

  describe('on a booted page', () => {
    let page: BootedPage;
    afterEach(() => page?.close());

    it('writes mcp.* through the runtime state plugin', async () => {
      page = bootGoldenPage('blank/index');
      const posted: Posted[] = [];
      const listeners: Array<
        (e: {data: unknown; source: unknown; origin: string}) => void
      > = [];
      const parent = {
        postMessage: (msg: unknown, origin: string) =>
          posted.push({msg: JSON.parse(JSON.stringify(msg)) as RpcMsg, origin}),
      };
      const w = {
        parent,
        location: {search: '', ancestorOrigins: [HOST]},
        document: page.document,
        addEventListener: (
          _: string,
          fn: (e: {data: unknown; source: unknown; origin: string}) => void,
        ) => listeners.push(fn),
        removeEventListener() {},
        setTimeout: (fn: () => void, ms: number) =>
          page.window.setTimeout(fn, ms),
        clearTimeout: (id: unknown) => page.window.clearTimeout(id as number),
        Aether: page.Aether,
      } as unknown as GuestWindow;
      const deliver = (data: unknown) =>
        listeners.forEach((fn) => fn({data, source: parent, origin: HOST}));
      const guest = new McpAppGuest(w, HOST);
      const ready = guest.start();
      deliver({
        jsonrpc: '2.0',
        id: posted[0].msg.id,
        result: {
          protocolVersion: MCP_APP_PROTOCOL_VERSION,
          hostContext: {theme: 'dark'},
        },
      });
      await ready;
      deliver({
        jsonrpc: '2.0',
        method: 'ui/notifications/tool-input',
        params: {arguments: {flight: 'UA123'}},
      });
      await page.settle();
      const live = page.Aether._liveState;
      expect(live['mcp.input']).toEqual({flight: 'UA123'});
      expect(live['mcp.isStreaming']).toBeFalse();
      expect(live['mcp.hostContext']).toEqual({theme: 'dark'});
      expect(page.document.documentElement.getAttribute('data-theme')).toBe(
        'dark',
      );
      guest.stop();
      expect(page.errors).toEqual([]);
    });
  });
});
