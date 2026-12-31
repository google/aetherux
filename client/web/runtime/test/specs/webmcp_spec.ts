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

// Agent tools through WebMCP (src/plugins/webmcp.ts): table parsing, the
// AE1098 safety net, input schemas, wire -> author argument mapping, guarded
// registration, form take-over, execution and SPA cleanup, driven through
// fakes of the page and of `document.modelContext`.

import {snapshotEvent} from '../../src/plugins/sandbox';
import {
  fillControl,
  FORM_SUBMIT_TIMEOUT_MS,
  formatResult,
  gatedToolStateKey,
  humanize,
  inputSchemaOf,
  parseToolTable,
  readControl,
  runSandboxedTool,
  SANDBOX_RESULT_MAX_CHARS,
  toAuthorArgs,
  TOOL_MAX_ARGS_BYTES,
  TOOL_RESULT_MAX_CHARS,
  truncateWithHash,
  truncateWords,
  WebMcpController,
  WebMcpDeps,
  webmcpPlugin,
} from '../../src/plugins/webmcp';
import {bootGoldenPage, describeDom, readConformanceJson} from '../harness';

interface RegisteredTool {
  name: string;
  title?: string;
  description: string;
  inputSchema: {required?: string[]};
  annotations: Record<string, boolean>;
  execute(args: unknown, opts: unknown): Promise<string>;
}

interface Registered {
  tool: RegisteredTool;
  options: {signal: {aborted: boolean}; exposedTo?: string[]};
}

class FakeModelContext {
  readonly calls: Registered[] = [];
  refuse = false;
  registerTool(tool: Record<string, unknown>, options: unknown): Promise<void> {
    this.calls.push({
      tool: tool as unknown as RegisteredTool,
      options: options as Registered['options'],
    });
    return this.refuse ? Promise.reject(new Error('dup')) : Promise.resolve();
  }
  /** The tools currently registered (signal not aborted), by name. */
  live(): Map<string, Registered> {
    const m = new Map<string, Registered>();
    for (const c of this.calls) {
      if (!c.options.signal.aborted) m.set(c.tool.name, c);
    }
    return m;
  }
}

class FakeElement {
  readonly attrs = new Map<string, string>();
  readonly events: string[] = [];
  value = '';
  checked = false;
  multiple = false;
  options: Array<{value: string; selected: boolean}> = [];
  constructor(
    readonly tagName: string,
    attrs: Record<string, string> = {},
  ) {
    for (const [k, v] of Object.entries(attrs)) this.attrs.set(k, v);
  }
  getAttribute(n: string): string | null {
    return this.attrs.get(n) ?? null;
  }
  setAttribute(n: string, v: string): void {
    this.attrs.set(n, v);
  }
  removeAttribute(n: string): void {
    this.attrs.delete(n);
  }
  querySelector(): null {
    return null;
  }
  dispatchEvent(e: {type: string}): boolean {
    this.events.push(e.type);
    return true;
  }
}

interface Harness {
  ctl: WebMcpController;
  mc: FakeModelContext;
  hasMc: boolean;
  state: Record<string, unknown>;
  exprs: Record<string, (event?: Record<string, unknown>) => unknown>;
  actions: Array<{
    id: string;
    element: unknown;
    event: Record<string, unknown>;
  }>;
  elements: Record<string, FakeElement>;
  table: {isConnected: boolean; textContent: string};
  focused: unknown[];
  /** Submit listeners by form. */
  submitListeners: Map<unknown, Set<() => void>>;
  timers: Array<{ms: number; cb: () => void; cancelled: boolean}>;
  /** The user submits `form`. */
  submit(form: unknown): void;
  flush(): Promise<void>;
}

function makeHarness(tools: unknown[], extraDeps?: Partial<WebMcpDeps>): Harness {
  const h = {
    mc: new FakeModelContext(),
    hasMc: true,
    state: {},
    exprs: {},
    actions: [],
    elements: {},
    table: {isConnected: true, textContent: JSON.stringify(tools)},
    focused: [],
    submitListeners: new Map(),
    timers: [],
  } as unknown as Harness;
  h.submit = (form) => {
    for (const cb of Array.from(h.submitListeners.get(form) ?? [])) cb();
  };
  const deps: WebMcpDeps = {
    modelContext: () => (h.hasMc ? h.mc : null),
    evalExpr: (id, event) => {
      const fn = h.exprs[id];
      if (!fn) throw new Error(`no expr ${id}`);
      return fn(event);
    },
    runAction: async (id, element, event) => {
      await Promise.resolve();
      if (id === 'a_throws') throw new Error('handler failed');
      h.actions.push({id, element, event});
      return id === 'a_returns' ? {booked: true} : undefined;
    },
    setState: (delta) => Object.assign(h.state, delta),
    findElement: (_table, id) => (h.elements[id] as unknown as Element) ?? null,
    createAbort: () => {
      const signal = {aborted: false};
      return {signal, abort: () => (signal.aborted = true)};
    },
    settle: () => Promise.resolve(),
    readState: (key) => h.state[key],
    focus: (el) => h.focused.push(el),
    onSubmit: (form, cb) => {
      if (!h.submitListeners.has(form)) h.submitListeners.set(form, new Set());
      h.submitListeners.get(form)!.add(cb);
      return () => h.submitListeners.get(form)!.delete(cb);
    },
    after: (ms, cb) => {
      const t = {ms, cb, cancelled: false};
      h.timers.push(t);
      return () => (t.cancelled = true);
    },
    ...extraDeps,
  };
  h.ctl = new WebMcpController(deps);
  h.flush = async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  };
  return h;
}

const SEARCH = {
  name: 'search_flights',
  description: 'Search for flights.',
  params: [
    {
      name: 'origin',
      description: 'Departure airport',
      type: 'string',
      required: true,
      boundNodeId: 'origin_in',
      boundStateKey: 'origin',
    },
    {
      name: 'passengers',
      type: 'object',
      properties: [
        {
          name: 'adults_traveling_on_this_booking_today',
          wireName: 'adults_traveling_on_this__x9Y8',
          type: 'integer',
          required: true,
        },
      ],
    },
  ],
  execute: 'a_search',
  result: 'e_results',
};

describe('webmcp: pure helpers', () => {
  it('drops malformed table entries and fields', () => {
    const specs = parseToolTable(
      JSON.stringify([
        {name: 'ok', description: 'd', params: [{name: 'p', type: 'weird'}]},
        {name: 'bad name'},
        {name: 'x', wireName: 'bad wire'},
        {name: 'y', params: [{name: 'bad p'}, 3], readOnlyHint: 'yes'},
        'z',
      ]),
    );
    expect(specs.map((s) => s.name)).toEqual(['ok', 'y']);
    expect(specs[0].params).toEqual([{name: 'p', type: 'string'}]);
    expect(specs[1].params).toEqual([]);
    expect(specs[1].readOnlyHint).toBeUndefined();
    expect(parseToolTable('not json')).toEqual([]);
    expect(parseToolTable('{}')).toEqual([]);
  });

  it('keeps names within budget and descriptions within words', () => {
    expect(truncateWithHash('short')).toBe('short');
    const long = 'search_flights_between_two_airports_quickly';
    const wire = truncateWithHash(long);
    expect(wire.length).toBe(30);
    expect(wire.startsWith(long.slice(0, 25) + '_')).toBeTrue();
    expect(truncateWithHash(long)).toBe(wire);
    expect(truncateWithHash(long + 'x')).not.toBe(wire);
    expect(truncateWords('one two three four', 12)).toBe('one two…');
    expect(truncateWords('  fits  ', 10)).toBe('fits');
    expect(humanize('search_flights')).toBe('Search flights');
    expect(humanize('searchFlights')).toBe('Search flights');
  });

  it('builds the input schema under the names agents see', () => {
    const [spec] = parseToolTable(
      JSON.stringify([
        {
          ...SEARCH,
          params: [
            ...SEARCH.params,
            {
              name: 'cabin',
              type: 'string',
              enum: ['eco', 'biz'],
              pattern: '^[a-z]+$',
            },
            {name: 'tags', type: 'string_array', enum: ['a']},
            {name: 'direct', type: 'boolean'},
          ],
        },
      ]),
    );
    expect(inputSchemaOf(spec)).toEqual({
      type: 'object',
      properties: {
        origin: {type: 'string', description: 'Departure airport'},
        passengers: {
          type: 'object',
          properties: {
            adults_traveling_on_this__x9Y8: {
              type: 'integer',
              description: 'Adults traveling on this booking today',
            },
          },
          required: ['adults_traveling_on_this__x9Y8'],
          description: 'Passengers',
        },
        cabin: {
          type: 'string',
          enum: ['eco', 'biz'],
          pattern: '^[a-z]+$',
          description: 'Cabin',
        },
        tags: {
          type: 'array',
          items: {type: 'string', enum: ['a']},
          description: 'Tags',
        },
        direct: {type: 'boolean', description: 'Direct'},
      },
      required: ['origin'],
    });
  });

  it('maps wire argument names back to author names, nested too', () => {
    const [spec] = parseToolTable(JSON.stringify([SEARCH]));
    expect(
      toAuthorArgs(spec.params, {
        origin: 'SFO',
        passengers: {adults_traveling_on_this__x9Y8: 2, stray: 1},
        stray: true,
      }),
    ).toEqual({
      origin: 'SFO',
      passengers: {adults_traveling_on_this_booking_today: 2},
    });
    expect(
      toAuthorArgs(spec.params, {
        origin: 'NRT',
        passengers: {adults_traveling_on_this_booking_today: 3},
      }),
    ).toEqual({
      origin: 'NRT',
      passengers: {adults_traveling_on_this_booking_today: 3},
    });
    expect(
      toAuthorArgs(spec.params, {
        origin: 'SFO',
        passengers: {
          adults_traveling_on_this__x9Y8: 2,
          adults_traveling_on_this_booking_today: 9,
        },
      }),
    ).toEqual({
      origin: 'SFO',
      passengers: {adults_traveling_on_this_booking_today: 2},
    });
    expect(toAuthorArgs(spec.params, null)).toEqual({});
    expect(
      toAuthorArgs(spec.params, JSON.parse('{"__proto__": {"x": 1}}')),
    ).toEqual({});
    const [protoSpec] = parseToolTable(
      JSON.stringify([
        {
          name: 't',
          description: 'd',
          params: [{name: '__proto__', type: 'string'}],
        },
      ]),
    );
    const protoMapped = toAuthorArgs(
      protoSpec.params,
      JSON.parse('{"__proto__": "safe"}'),
    );
    expect(Object.getPrototypeOf(protoMapped)).toBe(Object.prototype);
    expect(
      Object.prototype.hasOwnProperty.call(protoMapped, '__proto__'),
    ).toBeTrue();
    expect(protoMapped['__proto__']).toBe('safe');
  });

  it('gates tool state keys across trusted and untrusted screens', () => {
    expect(gatedToolStateKey('origin', false)).toBe('origin');
    expect(gatedToolStateKey('state.origin', false)).toBe('origin');
    expect(gatedToolStateKey('storage.payee', false)).toBe('storage.payee');
    expect(gatedToolStateKey('storage.payee', true)).toBe(
      'sandbox.storage.payee',
    );
    expect(gatedToolStateKey('session.token', true)).toBe(
      'sandbox.session.token',
    );
    expect(gatedToolStateKey('sys.theme', true)).toBeNull();
    expect(gatedToolStateKey('_aether.internal', true)).toBeNull();
    expect(gatedToolStateKey('sys.auth.status', false)).toBeNull();
    expect(gatedToolStateKey('sys.notifications.permission', false)).toBeNull();
    expect(gatedToolStateKey('__proto__', false)).toBeNull();
  });

  it('formats results as strings within the output budget', () => {
    expect(formatResult('hi')).toBe('hi');
    expect(formatResult({a: 1})).toBe('{"a":1}');
    expect(formatResult(undefined)).toBe('');
    expect(formatResult(null)).toBe('');
    const big = formatResult('x'.repeat(5000));
    expect(big.length).toBe(TOOL_RESULT_MAX_CHARS);
    expect(big.endsWith('…')).toBeTrue();
    const emoji = formatResult('😀'.repeat(1501));
    expect(Array.from(emoji).length).toBe(TOOL_RESULT_MAX_CHARS);
    expect(emoji).toBe('😀'.repeat(1499) + '…');
  });

  it('fills controls and fires input and change', () => {
    const text = new FakeElement('INPUT');
    fillControl(text as unknown as Element, 42);
    expect(text.value).toBe('42');
    expect(text.events).toEqual(['input', 'change']);
    const box = new FakeElement('INPUT', {type: 'checkbox'});
    fillControl(box as unknown as Element, true);
    expect(box.checked).toBeTrue();
    const sel = new FakeElement('SELECT');
    sel.multiple = true;
    sel.options = [
      {value: 'a', selected: false},
      {value: 'b', selected: true},
    ];
    fillControl(sel as unknown as Element, ['a']);
    expect(sel.options.map((o) => o.selected)).toEqual([true, false]);
    fillControl(null, 'x');
    // A radio parameter checks the group's radio with that value.
    const form = {querySelectorAll: () => radios};
    const radios = ['eco', 'biz'].map((v) => {
      const r = new FakeElement('INPUT', {type: 'radio', name: 'cabin'});
      r.value = v;
      (r as unknown as {form: unknown}).form = form;
      return r;
    });
    fillControl(radios[0] as unknown as Element, 'biz');
    expect(radios.map((r) => r.checked)).toEqual([false, true]);
    expect(radios[1].events).toEqual(['input', 'change']);
    expect(radios[0].events).toEqual([]);
    expect(readControl(radios[0] as unknown as Element)).toBe('biz');
    expect(readControl(box as unknown as Element)).toBeTrue();
    expect(readControl(sel as unknown as Element)).toEqual(['a']);
    expect(readControl(text as unknown as Element)).toBe('42');
    expect(readControl(null)).toBeUndefined();
  });
});

describe('webmcp: registration', () => {
  it('registers every tool with its schema, annotations and exposure', () => {
    const h = makeHarness([
      {
        ...SEARCH,
        title: 'Search',
        readOnlyHint: true,
        exposedTo: ['https://agent.example'],
      },
      {name: 'clear_search_results_and_reset_filters', description: ''},
    ]);
    h.ctl.addTable(h.table);
    h.ctl.sync();
    const live = h.mc.live();
    expect(Array.from(live.keys())).toEqual([
      'search_flights',
      truncateWithHash('clear_search_results_and_reset_filters'),
    ]);
    const search = live.get('search_flights')!;
    expect(search.tool.title).toBe('Search');
    expect(search.tool.description).toBe('Search for flights.');
    expect(search.tool.annotations).toEqual({
      readOnlyHint: true,
      consequentialHint: false,
      untrustedContentHint: false,
    });
    expect(search.options.exposedTo).toEqual(['https://agent.example']);
    expect(search.tool.inputSchema.required).toEqual(['origin']);
    const clear = Array.from(live.values())[1];
    expect(clear.tool.description).toBe(
      'Clear search results and reset filters',
    );
    expect(clear.options.exposedTo).toBeUndefined();
    h.ctl.sync();
    expect(h.mc.calls.length).toBe(2);
  });

  it('follows the availability guard both ways', () => {
    const h = makeHarness([{...SEARCH, guard: 'e_guard'}]);
    let on = false;
    h.exprs.e_guard = () => on;
    h.ctl.addTable(h.table);
    h.ctl.sync();
    expect(h.mc.live().size).toBe(0);
    on = true;
    h.ctl.sync();
    expect(Array.from(h.mc.live().keys())).toEqual(['search_flights']);
    on = false;
    h.ctl.sync();
    expect(h.mc.live().size).toBe(0);
    expect(h.mc.calls[0].options.signal.aborted).toBeTrue();
    on = true;
    h.ctl.sync();
    expect(h.mc.live().size).toBe(1);
    expect(h.mc.calls.length).toBe(2);
    // A guard that throws counts as false.
    h.exprs.e_guard = () => {
      throw new Error('x');
    };
    h.ctl.sync();
    expect(h.mc.live().size).toBe(0);
  });

  it('takes over the declarative form attributes only with a model context', () => {
    const attrs = {
      toolname: 'search_flights',
      tooldescription: 'd',
      toolautosubmit: '',
      id: 'f',
    };
    const h = makeHarness([{...SEARCH, form: 'f'}]);
    h.elements.f = new FakeElement('FORM', attrs);
    h.hasMc = false;
    h.ctl.addTable(h.table);
    h.ctl.sync();
    expect(h.elements.f.getAttribute('toolname')).toBe('search_flights');
    expect(h.mc.calls.length).toBe(0);

    const h2 = makeHarness([{...SEARCH, form: 'f'}]);
    h2.elements.f = new FakeElement('FORM', attrs);
    h2.ctl.addTable(h2.table);
    h2.ctl.sync();
    for (const a of ['toolname', 'tooldescription', 'toolautosubmit']) {
      expect(h2.elements.f.getAttribute(a)).toBeNull();
    }
    expect(h2.elements.f.getAttribute('id')).toBe('f');
    expect(h2.mc.live().size).toBe(1);
  });

  it('re-stamps declarative form and control attributes after a tree patch without a model context', () => {
    const h = makeHarness([
      {
        ...SEARCH,
        form: 'f',
        autoSubmit: true,
        stamp: true,
        params: [
          {
            name: 'origin',
            description: 'Departure airport code',
            type: 'string',
            boundNodeId: 'origin_in',
            stamp: true,
          },
          {
            name: 'destination',
            description: 'Destination',
            type: 'string',
            boundNodeId: 'dest_in',
          },
        ],
      },
    ]);
    h.hasMc = false;
    h.elements.f = new FakeElement('FORM', {id: 'f'});
    h.elements.origin_in = new FakeElement('INPUT', {id: 'origin_in'});
    h.elements.dest_in = new FakeElement('INPUT', {id: 'dest_in'});
    h.ctl.addTable(h.table);
    h.ctl.sync();
    expect(h.elements.f.getAttribute('toolname')).toBe('search_flights');
    expect(h.elements.f.getAttribute('tooldescription')).toBe(
      'Search for flights.',
    );
    expect(h.elements.f.getAttribute('toolautosubmit')).toBe('');
    expect(h.elements.origin_in.getAttribute('toolparamdescription')).toBe(
      'Departure airport code',
    );
    expect(h.elements.dest_in.getAttribute('toolparamdescription')).toBeNull();

    // Simulate a TreePatch replacing `<form>` and `<input>` with fresh elements
    // lacking declarative WebMCP attributes, followed by re-hydration (`sync`).
    h.elements.f = new FakeElement('FORM', {id: 'f'});
    h.elements.origin_in = new FakeElement('INPUT', {id: 'origin_in'});
    h.ctl.sync();
    expect(h.elements.f.getAttribute('toolname')).toBe('search_flights');
    expect(h.elements.f.getAttribute('tooldescription')).toBe(
      'Search for flights.',
    );
    expect(h.elements.f.getAttribute('toolautosubmit')).toBe('');
    expect(h.elements.origin_in.getAttribute('toolparamdescription')).toBe(
      'Departure airport code',
    );

    // If a model context arrives later, imperative takeover strips form stamps.
    h.hasMc = true;
    h.ctl.sync();
    for (const a of ['toolname', 'tooldescription', 'toolautosubmit']) {
      expect(h.elements.f.getAttribute(a)).toBeNull();
    }
    expect(h.mc.live().size).toBe(1);

    // Untrusted consequential tools never stamp `toolautosubmit`.
    const untrusted = makeHarness([
      {
        ...SEARCH,
        form: 'f',
        autoSubmit: true,
        consequentialHint: true,
        untrusted: true,
        stamp: true,
      },
    ]);
    untrusted.hasMc = false;
    untrusted.elements.f = new FakeElement('FORM', {
      id: 'f',
      toolautosubmit: '',
    });
    untrusted.ctl.addTable(untrusted.table);
    untrusted.ctl.sync();
    expect(untrusted.elements.f.getAttribute('toolname')).toBe(
      'search_flights',
    );
    expect(untrusted.elements.f.getAttribute('toolautosubmit')).toBeNull();
  });

  it("unregisters a table's tools when it leaves the document", () => {
    const h = makeHarness([SEARCH]);
    h.ctl.addTable(h.table);
    h.ctl.sync();
    expect(h.mc.live().size).toBe(1);
    // The next screen declares a tool of the same name: it waits until the
    // outgoing table is gone.
    const next = {isConnected: true, textContent: JSON.stringify([SEARCH])};
    h.ctl.addTable(next);
    h.ctl.sync();
    expect(h.mc.calls.length).toBe(1);
    h.table.isConnected = false;
    h.ctl.sync();
    expect(h.mc.calls.length).toBe(2);
    expect(h.mc.calls[0].options.signal.aborted).toBeTrue();
    expect(h.mc.live().size).toBe(1);
    h.ctl.unregisterAll();
    expect(h.mc.live().size).toBe(0);
    // Restored from the back/forward cache: registered again.
    h.ctl.sync();
    expect(h.mc.live().size).toBe(1);
  });

  it('does not retry a refused registration until the guard flips', async () => {
    const h = makeHarness([{...SEARCH, guard: 'e_guard'}]);
    let on = true;
    h.exprs.e_guard = () => on;
    h.mc.refuse = true;
    h.ctl.addTable(h.table);
    h.ctl.sync();
    await h.flush();
    h.ctl.sync();
    expect(h.mc.calls.length).toBe(1);
    expect(h.ctl.registeredNames()).toEqual([]);
    on = false;
    h.ctl.sync();
    on = true;
    h.mc.refuse = false;
    h.ctl.sync();
    expect(h.mc.calls.length).toBe(2);
    expect(h.ctl.registeredNames()).toEqual(['search_flights']);
  });

  it('keeps the first of two tools with the same wire name', () => {
    const h = makeHarness([SEARCH, {...SEARCH, description: 'second'}]);
    h.ctl.addTable(h.table);
    h.ctl.sync();
    expect(h.mc.calls.length).toBe(1);
    expect(h.mc.calls[0].tool.description).toBe('Search for flights.');
  });
});

describe('webmcp: execution', () => {
  async function run(
    h: Harness,
    args: unknown,
    name = 'search_flights',
  ): Promise<string> {
    h.ctl.addTable(h.table);
    h.ctl.sync();
    const reg = h.mc.live().get(name)!;
    return reg.tool.execute(args, {signal: {aborted: false}});
  }

  it('writes bound state and controls, runs the handler, returns the result', async () => {
    const h = makeHarness([SEARCH]);
    h.elements.origin_in = new FakeElement('INPUT');
    h.exprs.e_results = (event) => ({
      count: 3,
      origin: h.state.origin,
      args: (event as {args: unknown}).args,
    });
    const out = await run(h, {
      origin: 'SFO',
      passengers: {adults_traveling_on_this__x9Y8: 2},
    });
    const args = {
      origin: 'SFO',
      passengers: {adults_traveling_on_this_booking_today: 2},
    };
    expect(h.state).toEqual({origin: 'SFO'});
    expect(h.elements.origin_in.value).toBe('SFO');
    expect(h.elements.origin_in.events).toEqual(['input', 'change']);
    expect(h.actions).toEqual([
      {
        id: 'a_search',
        element: undefined,
        event: {type: 'execute', args, agentInvoked: true},
      },
    ]);
    expect(JSON.parse(out)).toEqual({count: 3, origin: 'SFO', args});
  });

  it("returns the handler's value without a result expression", async () => {
    const h = makeHarness([{...SEARCH, result: undefined}]);
    expect(await run(h, {origin: 'SFO'})).toBe('');
    expect(h.actions.length).toBe(1);
    const h2 = makeHarness([
      {...SEARCH, result: undefined, execute: 'a_returns'},
    ]);
    expect(await run(h2, {origin: 'SFO'})).toBe('{"booked":true}');
  });

  it('fills a form without autoSubmit and resolves when the user submits', async () => {
    const h = makeHarness([{...SEARCH, form: 'f', submits: true}]);
    h.elements.f = new FakeElement('FORM');
    h.elements.origin_in = new FakeElement('INPUT');
    h.exprs.e_results = (event) => ({args: (event as {args: unknown}).args});
    let settled = false;
    const call = run(h, {origin: 'SFO'}).then((r) => {
      settled = true;
      return r;
    });
    await h.flush();
    expect(settled).toBeFalse();
    expect(h.actions).toEqual([]);
    expect(h.elements.origin_in.value).toBe('SFO');
    expect(h.focused).toEqual([h.elements.origin_in]);
    expect(h.timers[0].ms).toBe(FORM_SUBMIT_TIMEOUT_MS);
    // The user edits the field, then submits: the result reflects it, and
    // the form's own onSubmit (already run by the page) is not run again.
    h.state.origin = 'OAK';
    h.submit(h.elements.f);
    expect(JSON.parse(await call)).toEqual({args: {origin: 'OAK'}});
    expect(settled).toBeTrue();
    expect(h.actions).toEqual([]);
    expect(h.timers[0].cancelled).toBeTrue();
    expect(h.submitListeners.get(h.elements.f)!.size).toBe(0);
  });

  it("runs the tool's own execute on the user's submit", async () => {
    const h = makeHarness([
      {...SEARCH, form: 'f', result: undefined, execute: 'a_returns'},
    ]);
    h.elements.f = new FakeElement('FORM');
    const call = run(h, {origin: 'SFO'});
    await h.flush();
    h.submit(h.elements.f);
    expect(await call).toBe('{"booked":true}');
    expect(h.actions.length).toBe(1);
    expect(h.actions[0].event).toEqual({
      type: 'execute',
      args: {origin: 'SFO'},
      agentInvoked: false,
    });
    expect(h.actions[0].element).toBe(h.elements.f);
  });

  it('describes the submission when nothing else is returned', async () => {
    const h = makeHarness([
      {...SEARCH, form: 'f', submits: true, result: undefined},
    ]);
    h.elements.f = new FakeElement('FORM');
    const call = run(h, {origin: 'SFO'});
    await h.flush();
    h.submit(h.elements.f);
    expect(await call).toBe(
      'The user submitted the form with {"origin":"SFO"}.',
    );
  });

  it('cancels a pending submit on timeout, a newer call, or the form leaving', async () => {
    const h = makeHarness([{...SEARCH, form: 'f', submits: true}]);
    h.elements.f = new FakeElement('FORM');
    const first = run(h, {origin: 'SFO'});
    await h.flush();
    h.timers[0].cb();
    await expectAsync(first).toBeRejectedWithError(/in time/);

    const reg = h.mc.live().get('search_flights')!;
    const a = reg.tool.execute({origin: 'A'}, {});
    await h.flush();
    const b = reg.tool.execute({origin: 'B'}, {});
    await expectAsync(a).toBeRejectedWithError(/Superseded/);
    await h.flush();
    h.table.isConnected = false;
    h.ctl.sync();
    await expectAsync(b).toBeRejectedWithError(/left the page/);
  });

  it('cancels a pending submit when the agent aborts', async () => {
    const h = makeHarness([{...SEARCH, form: 'f', submits: true}]);
    h.elements.f = new FakeElement('FORM');
    h.ctl.addTable(h.table);
    h.ctl.sync();
    const listeners: Array<() => void> = [];
    const signal = {
      aborted: false,
      addEventListener: (_t: string, cb: () => void) => listeners.push(cb),
      removeEventListener: () => {},
    };
    const call = h.mc
      .live()
      .get('search_flights')!
      .tool.execute({origin: 'SFO'}, {signal});
    await h.flush();
    listeners.forEach((cb) => cb());
    await expectAsync(call).toBeRejectedWithError('Aborted.');
  });

  it('submits a form-linked tool with autoSubmit, with the form as element', async () => {
    const h = makeHarness([{...SEARCH, form: 'f', autoSubmit: true}]);
    h.elements.f = new FakeElement('FORM');
    h.exprs.e_results = () => 'ok';
    expect(await run(h, {origin: 'SFO'})).toBe('ok');
    expect(h.actions.length).toBe(1);
    expect(h.actions[0].element).toBe(h.elements.f);
  });

  it('rejects when the handler fails or the tool left', async () => {
    const h = makeHarness([{...SEARCH, execute: 'a_throws'}]);
    await expectAsync(run(h, {origin: 'SFO'})).toBeRejectedWithError(
      'handler failed',
    );
    const reg = h.mc.live().get('search_flights')!;
    h.table.isConnected = false;
    await expectAsync(reg.tool.execute({}, {})).toBeRejected();
  });

  it('enforces argument byte limits and tool-resolution precedence in invokeJson', async () => {
    const h = makeHarness([{...SEARCH}]);
    h.ctl.addTable(h.table);
    h.ctl.sync();
    await expectAsync(
      h.ctl.invokeJson('unknown_tool', 'not-json'),
    ).toBeRejectedWithError('Unknown tool: unknown_tool');
    const huge = JSON.stringify({origin: 'x'.repeat(TOOL_MAX_ARGS_BYTES)});
    await expectAsync(
      h.ctl.invokeJson('search_flights', huge),
    ).toBeRejectedWithError('The arguments are too large.');
  });
});

describe('webmcp: untrusted routes', () => {
  it("hands a sandboxed handler the tool's args and returns its result", async () => {
    const calls: unknown[][] = [];
    const form = {tagName: 'FORM', id: 'f'};
    const out = await runSandboxedTool(
      'h_1',
      form as unknown as Element,
      {type: 'execute', args: {origin: 'SFO'}, agentInvoked: true},
      async (...a) => {
        calls.push(a);
        return {result: {booked: true, fn: undefined}};
      },
    );
    expect(out).toEqual({booked: true});
    expect(calls[0][0]).toBe('h_1');
    expect((calls[0][4] as {currentTarget: unknown}).currentTarget).toBe(form);
  });

  it('rejects when the handler fails or the result is too large', async () => {
    await expectAsync(
      runSandboxedTool('h', undefined, {}, async () => ({error: 'boom'})),
    ).toBeRejectedWithError('boom');
    await expectAsync(
      runSandboxedTool('h', undefined, {}, async () => ({
        result: 'x'.repeat(SANDBOX_RESULT_MAX_CHARS + 1),
      })),
    ).toBeRejectedWithError(/larger than/);
    expect(
      await runSandboxedTool('h', undefined, {}, async () => undefined),
    ).toBeUndefined();
  });

  it('delivers args and agentInvoked of a synthetic event to the sandbox', () => {
    const snap = snapshotEvent({
      type: 'execute',
      args: JSON.parse('{"origin":"SFO","nested":{"n":2},"__proto__":{"x":1}}'),
      agentInvoked: true,
      other: {secret: 1},
    })!;
    expect(snap['type']).toBe('execute');
    expect(snap['args']).toEqual({origin: 'SFO', nested: {n: 2}});
    expect(snap['agentInvoked']).toBeTrue();
    expect(snap['other']).toBeUndefined();
    // A DOM event carries only its allowlisted fields.
    const dom = snapshotEvent({
      type: 'click',
      args: {a: 1},
      preventDefault() {},
    })!;
    expect(dom['args']).toBeUndefined();
  });

  it('refuses consequential execute-only tools and forces fill-and-wait on untrusted screens', async () => {
    const h = makeHarness([
      {...SEARCH, consequentialHint: true, untrusted: true},
      {
        ...SEARCH,
        name: 'pay_invoice',
        consequentialHint: true,
        untrusted: true,
        form: 'f',
        autoSubmit: true,
        submits: true,
      },
    ]);
    h.elements.f = new FakeElement('FORM');
    h.elements.origin_in = new FakeElement('INPUT');
    h.exprs.e_results = (event) => ({args: (event as {args: unknown}).args});
    h.ctl.addTable(h.table);
    h.ctl.sync();

    const execOnly = h.mc.live().get('search_flights')!;
    await expectAsync(
      execOnly.tool.execute({origin: 'SFO'}, {}),
    ).toBeRejectedWithError('This tool needs a trusted screen.');
    expect(h.state).toEqual({});
    expect(h.elements.origin_in.value).toBe('');

    const formTool = h.mc.live().get('pay_invoice')!;
    let settled = false;
    const call = formTool.tool.execute({origin: 'SFO'}, {}).then((r) => {
      settled = true;
      return r;
    });
    await h.flush();
    expect(settled).toBeFalse();
    expect(h.elements.origin_in.value).toBe('SFO');
    h.submit(h.elements.f);
    expect(JSON.parse(await call)).toEqual({args: {origin: 'SFO'}});
  });

  it('forces untrustedContentHint on untrusted tools even when omitted', () => {
    const bySpec = makeHarness([
      {...SEARCH, untrusted: true, untrustedContentHint: false},
    ]);
    bySpec.ctl.addTable(bySpec.table);
    bySpec.ctl.sync();
    expect(
      bySpec.mc.live().get('search_flights')!.tool.annotations
        .untrustedContentHint,
    ).toBeTrue();

    const byHost = makeHarness([{...SEARCH}], {isUntrusted: () => true});
    byHost.ctl.addTable(byHost.table);
    byHost.ctl.sync();
    expect(
      byHost.mc.live().get('search_flights')!.tool.annotations
        .untrustedContentHint,
    ).toBeTrue();
  });

  it('hooks afterUpdate so remove-only tree patches schedule a sync', async () => {
    expect(typeof webmcpPlugin.afterUpdate).toBe('function');
    expect(() => webmcpPlugin.afterUpdate()).not.toThrow();
    await Promise.resolve();

    const h = makeHarness([{...SEARCH}]);
    h.ctl.addTable(h.table);
    h.ctl.sync();
    expect(h.mc.live().has('search_flights')).toBeTrue();
    h.table.isConnected = false;
    h.ctl.sync();
    expect(h.mc.live().has('search_flights')).toBeFalse();
  });
});

interface CorpusSubScreen {
  screen_pb_base64: string;
  ssr_html: string;
  ssr_page_js: string;
  ssr_state_json: string;
}

interface CorpusStep {
  op: string;
  all_wire_names?: string[];
  available_wire_names?: string[];
  expected_tools?: Array<{
    name: string;
    wire_name: string;
    description: string;
    available: boolean;
    consequential_hint?: boolean;
    read_only_hint?: boolean;
  }>;
  key?: string;
  value?: string;
  is_json?: boolean;
  viewport?: string;
  form_id?: string;
  node_id?: string;
  expected?: Record<string, string>;
  tool?: string;
  args_json?: string;
  expected_result?: string;
  expected_error_substring?: string;
  call_id?: string;
  slot?: string;
  sub_screen_id?: string;
}

interface CorpusCase {
  id: string;
  description: string;
  is_trusted: boolean;
  initial_state: Record<string, string>;
  ssr_html: string;
  ssr_page_js: string;
  ssr_state_json: string;
  sub_screens?: Record<string, CorpusSubScreen>;
  steps: CorpusStep[];
}

function parseStateLiteral(raw: string): unknown {
  try {
    const v: unknown = JSON.parse(raw);
    if (
      typeof v === 'number' ||
      typeof v === 'boolean' ||
      v === null ||
      Array.isArray(v) ||
      (typeof v === 'object' && v !== null)
    ) {
      return v;
    }
    if (typeof v === 'string') return v;
  } catch {}
  return raw;
}

function extractShellInnerHtml(ssrHtml: string, doc: Document): string {
  const tpl = doc.createElement('template');
  tpl.innerHTML = ssrHtml;
  const main = tpl.content.querySelector('main');
  return main ? main.innerHTML : ssrHtml;
}

function stateValueToAssertString(val: unknown): string {
  if (val === undefined) return '__ABSENT__';
  if (typeof val === 'string') return val;
  if (typeof val === 'number' || typeof val === 'boolean') return String(val);
  return JSON.stringify(val);
}

describeDom('webmcp: cross-client conformance corpus', () => {
  const corpus = readConformanceJson<{cases: CorpusCase[]}>(
    'agent_tools_corpus.json',
  );

  for (const c of corpus.cases) {
    it(`replays ${c.id}`, async () => {
      const mc = new FakeModelContext();
      const page = bootGoldenPage('blank/index', {
        plugins: ['webmcp'],
        beforeBoot(window) {
          window.navigator.modelContext = mc;
          window.document
            .querySelectorAll('script[ae-route-script]')
            .forEach((s: Element) => s.remove());
          const root = window.document.getElementById('ae-root');
          root.outerHTML = c.ssr_html;
          const newRoot = window.document.getElementById('ae-root');
          newRoot.setAttribute('ae-trusted', c.is_trusted ? 'true' : 'false');
          const sysEl = window.document.getElementById('__AE_SYSTEM__');
          if (sysEl?.textContent) {
            const sys = JSON.parse(sysEl.textContent);
            sys.is_trusted = c.is_trusted;
            sysEl.textContent = JSON.stringify(sys);
          }
          const baseState: Record<string, unknown> = JSON.parse(
            c.ssr_state_json || '{}',
          );
          const stateEl = window.document.getElementById('__AE_STATE__');
          if (stateEl) {
            stateEl.textContent = JSON.stringify(baseState);
          }
        },
        afterRuntime(window) {
          if (c.ssr_page_js.trim()) {
            window.eval(c.ssr_page_js);
          }
          // Pre-existing host state (`c.initial_state`) sits outside the screen's
          // own `__AE_STATE__`, mirroring native `StateStore.setState` before mount.
          const live = window.Aether?._liveState as
            | Record<string, unknown>
            | undefined;
          if (live) {
            for (const [k, v] of Object.entries(c.initial_state ?? {})) {
              live[k] = parseStateLiteral(v);
            }
          }
        },
      });

      try {
        await page.settle();
        const ctl = page.window.AetherPlugins.webmcp.getController();
        interface TrackedCall {
          settled: boolean;
          result?: string;
          error?: string;
          promise: Promise<void>;
        }
        const pendingCalls = new Map<string, TrackedCall>();

        const hydrateSubtree = (
          container: HTMLElement,
          sub: CorpusSubScreen,
        ) => {
          container.innerHTML = extractShellInnerHtml(
            sub.ssr_html,
            page.document,
          );
          const subState: Record<string, unknown> = JSON.parse(
            sub.ssr_state_json || '{}',
          );
          const live = page.Aether._liveState as Record<string, unknown>;
          for (const [k, v] of Object.entries(subState)) {
            const dest =
              !c.is_trusted &&
              (k.startsWith('storage.') || k.startsWith('session.'))
                ? `sandbox.${k}`
                : k;
            if (
              (dest.startsWith('storage.') ||
                dest.startsWith('session.') ||
                dest.startsWith('sandbox.storage.') ||
                dest.startsWith('sandbox.session.')) &&
              dest in live
            ) {
              continue;
            }
            if (!(dest in live)) {
              live[dest] = v;
            }
          }
          if (sub.ssr_page_js.trim()) {
            page.window.eval(sub.ssr_page_js);
          }
          page.Aether.init(container, live, 0, true);
          page.window.AetherPlugins.webmcp.hydrate();
        };

        for (let idx = 0; idx < c.steps.length; idx++) {
          const step = c.steps[idx];
          const ctx = `[${c.id} step ${idx} ${step.op}]`;
          switch (step.op) {
            case 'assert_catalog': {
              const cat = ctl.catalog() as Array<{
                name: string;
                wireName: string;
                description: string;
                available: boolean;
                consequentialHint: boolean;
                readOnlyHint: boolean;
              }>;
              expect(cat.map((t) => t.wireName))
                .withContext(`${ctx} all_wire_names`)
                .toEqual(step.all_wire_names ?? []);
              const avail = cat
                .filter((t) => t.available)
                .map((t) => t.wireName);
              expect(avail)
                .withContext(`${ctx} available_wire_names`)
                .toEqual(step.available_wire_names ?? []);
              expect(Array.from(mc.live().keys()))
                .withContext(`${ctx} navigator.modelContext live`)
                .toEqual(step.available_wire_names ?? []);
              if (step.expected_tools && step.expected_tools.length > 0) {
                expect(cat)
                  .withContext(`${ctx} expected_tools`)
                  .toEqual(
                    step.expected_tools.map((et) => ({
                      name: et.name,
                      wireName: et.wire_name,
                      description: et.description,
                      available: et.available,
                      consequentialHint: Boolean(et.consequential_hint),
                      readOnlyHint: Boolean(et.read_only_hint),
                    })),
                  );
              }
              break;
            }
            case 'set_state': {
              const val = step.is_json ? JSON.parse(step.value!) : step.value!;
              page.Aether.applyStateUpdateImmediate({[step.key!]: val});
              await page.settle();
              break;
            }
            case 'edit_control': {
              const container =
                step.viewport === 'root'
                  ? page.document.getElementById('ae-root')
                  : page.document.getElementById(step.viewport!);
              const escaped = page.window.CSS.escape(step.node_id!);
              const el = container?.querySelector(
                `#${escaped}`,
              ) as Element | null;
              expect(el)
                .withContext(`${ctx} control ${step.node_id}`)
                .not.toBeNull();
              fillControl(el, step.value!);
              await page.settle();
              break;
            }
            case 'assert_state': {
              const live = page.Aether._liveState as Record<string, unknown>;
              for (const [k, exp] of Object.entries(step.expected ?? {})) {
                expect(stateValueToAssertString(live[k]))
                  .withContext(`${ctx} state[${k}]`)
                  .toBe(exp);
              }
              break;
            }
            case 'invoke_ok': {
              const res = await ctl.invokeJson(step.tool!, step.args_json!);
              await page.settle();
              expect(res).withContext(ctx).toBe(step.expected_result!);
              break;
            }
            case 'invoke_err': {
              let errStr: string | null = null;
              try {
                await ctl.invokeJson(step.tool!, step.args_json!);
              } catch (err: unknown) {
                errStr = err instanceof Error ? err.message : String(err);
              }
              await page.settle();
              expect(errStr).withContext(ctx).not.toBeNull();
              expect(errStr!)
                .withContext(ctx)
                .toContain(step.expected_error_substring!);
              break;
            }
            case 'start_pending_invoke': {
              const tracked: TrackedCall = {
                settled: false,
                promise: Promise.resolve(),
              };
              tracked.promise = ctl
                .invokeJson(step.tool!, step.args_json!)
                .then(
                  (r: string) => {
                    tracked.settled = true;
                    tracked.result = r;
                  },
                  (err: unknown) => {
                    tracked.settled = true;
                    tracked.error =
                      err instanceof Error ? err.message : String(err);
                  },
                );
              pendingCalls.set(step.call_id!, tracked);
              await page.settle();
              break;
            }
            case 'assert_pending': {
              const tracked = pendingCalls.get(step.call_id!)!;
              expect(tracked).withContext(ctx).toBeDefined();
              expect(tracked.settled).withContext(ctx).toBeFalse();
              break;
            }
            case 'submit_form': {
              const container =
                step.viewport === 'root'
                  ? page.document.getElementById('ae-root')
                  : page.document.getElementById(step.viewport!);
              const escaped = page.window.CSS.escape(step.form_id!);
              const formEl = container?.querySelector(
                `#${escaped}`,
              ) as HTMLElement | null;
              if (formEl) {
                formEl.dispatchEvent(
                  new page.window.Event('submit', {
                    bubbles: true,
                    cancelable: true,
                  }),
                );
              }
              await page.settle();
              break;
            }
            case 'await_call_ok': {
              const tracked = pendingCalls.get(step.call_id!)!;
              await tracked.promise;
              await page.settle();
              expect(tracked.error).withContext(ctx).toBeUndefined();
              expect(tracked.result)
                .withContext(ctx)
                .toBe(step.expected_result!);
              break;
            }
            case 'await_call_err': {
              const tracked = pendingCalls.get(step.call_id!)!;
              await tracked.promise;
              await page.settle();
              expect(tracked.error).withContext(ctx).toBeDefined();
              expect(tracked.error!)
                .withContext(ctx)
                .toContain(step.expected_error_substring!);
              break;
            }
            case 'mount_sub_screen': {
              const slotEl = page.document.getElementById(
                step.slot!,
              ) as HTMLElement | null;
              expect(slotEl).withContext(ctx).not.toBeNull();
              const sub = c.sub_screens![step.sub_screen_id!];
              hydrateSubtree(slotEl!, sub);
              await page.settle();
              break;
            }
            case 'unmount_sub_screen': {
              const slotEl = page.document.getElementById(
                step.slot!,
              ) as HTMLElement | null;
              if (slotEl) {
                slotEl.innerHTML = '';
              }
              page.window.AetherPlugins.webmcp.hydrate();
              await page.settle();
              break;
            }
            case 'replace_root_screen': {
              const rootEl = page.document.getElementById(
                'ae-root',
              ) as HTMLElement;
              const sub = c.sub_screens![step.sub_screen_id!];
              hydrateSubtree(rootEl, sub);
              await page.settle();
              break;
            }
            default:
              throw new Error(`${ctx} unknown op`);
          }
        }
      } finally {
        page.close();
      }
    });
  }
});
