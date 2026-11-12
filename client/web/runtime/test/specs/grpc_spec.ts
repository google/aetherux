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

// The gRPC-Web transport of server actions (src/plugins/grpc.ts). The framing
// and status rules mirror core/src/entity_arena.rs
// (`decode_grpc_response_body`) and core/src/lib.rs
// (`apply_grpc_action_response`), which the native clients use, so a server
// sees one contract on every platform.

import {normalizeCommandList} from '../../src/plugins/actions';
import {
  decodeActionResponse,
  encodeFormData,
  executeGrpcAction,
  fieldString,
  frame,
  httpStatusToGrpc,
  parseGrpcWebResponse,
} from '../../src/plugins/grpc';

// --- A minimal protobuf writer for building responses -----------------------

function varint(v: number): number[] {
  const out: number[] = [];
  while (v > 0x7f) {
    out.push((v & 0x7f) | 0x80);
    v = Math.floor(v / 128);
  }
  out.push(v);
  return out;
}
function len(no: number, data: number[]): number[] {
  return [...varint((no << 3) | 2), ...varint(data.length), ...data];
}
function str(no: number, s: string): number[] {
  return len(no, Array.from(new TextEncoder().encode(s)));
}
function vint(no: number, v: number): number[] {
  return [...varint(no << 3), ...varint(v)];
}
function dbl(no: number, v: number): number[] {
  const b = new Uint8Array(8);
  new DataView(b.buffer).setFloat64(0, v, true);
  return [...varint((no << 3) | 1), ...Array.from(b)];
}
const lvString = (s: string) => str(1, s);
const lvInt = (v: number) => vint(4, v);

function trailers(text: string): Uint8Array {
  const payload = new TextEncoder().encode(text);
  const out = frame(payload);
  out[0] = 0x80;
  return out;
}
function concat(...parts: Uint8Array[]): Uint8Array {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let pos = 0;
  for (const p of parts) {
    out.set(p, pos);
    pos += p.length;
  }
  return out;
}
const noHeaders = () => null;
function headers(map: Record<string, string>) {
  return (n: string) => map[n.toLowerCase()] ?? null;
}
function codeOf(fn: () => unknown): number | undefined {
  try {
    fn();
  } catch (e: any) {
    expect(e.name).toBe('GrpcError');
    return e.code;
  }
  return undefined;
}

describe('grpc FormData encoding', () => {
  it('matches the canonical protobuf serialization the native clients send', () => {
    // FormData {fields: {k: {string_value: "v"}}, action: "a", rollback_id: "r"}
    expect(Array.from(encodeFormData('a', {k: 'v'}, 'r'))).toEqual([
      0x0a, 0x08, 0x0a, 0x01, 0x6b, 0x12, 0x03, 0x0a, 0x01, 0x76, 0x12, 0x01,
      0x61, 0x1a, 0x01, 0x72,
    ]);
    expect(Array.from(encodeFormData('', {}, ''))).toEqual([]);
  });

  it('sends every field as a string, as mobile does', () => {
    expect(fieldString('x')).toBe('x');
    expect(fieldString(3)).toBe('3');
    expect(fieldString(1.5)).toBe('1.5');
    expect(fieldString(true)).toBe('true');
    expect(fieldString(null)).toBe('');
    expect(fieldString(undefined)).toBe('');
    expect(fieldString({a: [1]})).toBe('{"a":[1]}');
  });

  it('prefixes one uncompressed frame', () => {
    expect(Array.from(frame(new Uint8Array([7, 8])))).toEqual([
      0, 0, 0, 0, 2, 7, 8,
    ]);
  });
});

describe('grpc-web response parsing', () => {
  const msg = new Uint8Array([1, 2, 3]);

  it('returns the data frame when the trailers say OK', () => {
    const body = concat(
      frame(msg),
      trailers('grpc-status: 0\r\ngrpc-message: \r\n'),
    );
    expect(Array.from(parseGrpcWebResponse(200, noHeaders, body))).toEqual([
      1, 2, 3,
    ]);
  });

  it('reports a trailer status and its percent-decoded message', () => {
    try {
      parseGrpcWebResponse(
        200,
        noHeaders,
        trailers('grpc-status: 5\r\ngrpc-message: no%20such%20note\r\n'),
      );
      fail('expected a GrpcError');
    } catch (e: any) {
      expect(e.code).toBe(5);
      expect(e.message).toBe('no such note');
      expect(e.network).toBeUndefined();
    }
  });

  it('lets a grpc-status header (trailers-only response) win over the body', () => {
    const body = concat(frame(msg), trailers('grpc-status: 0\r\n'));
    expect(
      codeOf(() =>
        parseGrpcWebResponse(200, headers({'grpc-status': '9'}), body),
      ),
    ).toBe(9);
    expect(
      codeOf(() =>
        parseGrpcWebResponse(
          500,
          headers({'grpc-status': '3'}),
          new Uint8Array(),
        ),
      ),
    ).toBe(3);
  });

  it('names a non-OK status with no message after its code', () => {
    try {
      parseGrpcWebResponse(200, noHeaders, trailers('grpc-status: 8\r\n'));
      fail('expected a GrpcError');
    } catch (e: any) {
      expect(e.message).toBe('gRPC error 8');
    }
  });

  it('maps an HTTP failure without grpc-status like the native clients', () => {
    expect(httpStatusToGrpc(401)).toBe(16);
    expect(httpStatusToGrpc(403)).toBe(7);
    expect(httpStatusToGrpc(404)).toBe(12);
    for (const s of [429, 502, 503, 504]) expect(httpStatusToGrpc(s)).toBe(14);
    expect(httpStatusToGrpc(500)).toBe(2);
    expect(
      codeOf(() => parseGrpcWebResponse(503, noHeaders, new Uint8Array())),
    ).toBe(14);
  });

  it('refuses malformed bodies', () => {
    const ok = trailers('grpc-status: 0\r\n');
    // No status anywhere.
    expect(codeOf(() => parseGrpcWebResponse(200, noHeaders, frame(msg)))).toBe(
      2,
    );
    // OK without a message.
    expect(codeOf(() => parseGrpcWebResponse(200, noHeaders, ok))).toBe(13);
    // Two data frames.
    expect(
      codeOf(() =>
        parseGrpcWebResponse(
          200,
          noHeaders,
          concat(frame(msg), frame(msg), ok),
        ),
      ),
    ).toBe(13);
    // Data after the trailers.
    expect(
      codeOf(() =>
        parseGrpcWebResponse(200, noHeaders, concat(ok, frame(msg))),
      ),
    ).toBe(13);
    // Truncated header and payload.
    expect(
      codeOf(() =>
        parseGrpcWebResponse(200, noHeaders, new Uint8Array([0, 0])),
      ),
    ).toBe(13);
    expect(
      codeOf(() =>
        parseGrpcWebResponse(
          200,
          noHeaders,
          new Uint8Array([0, 0, 0, 0, 9, 1]),
        ),
      ),
    ).toBe(13);
    // Compressed.
    const compressed = frame(msg);
    compressed[0] = 1;
    expect(
      codeOf(() =>
        parseGrpcWebResponse(200, noHeaders, concat(compressed, ok)),
      ),
    ).toBe(13);
  });
});

describe('grpc ActionResponse decoding', () => {
  it('decodes state_delta, result and entities into applyStateDelta shapes', () => {
    const op = [
      ...vint(1, 1), // PATCH_OP_ADD
      ...str(5, 'notes'),
      ...len(
        3,
        len(6, len(1, [...str(1, 'title'), ...len(2, lvString('hi'))])),
      ),
    ];
    const entityOp = [
      ...str(8, '1'),
      ...str(16, 'note'),
      ...len(11, [...str(1, 'done'), ...len(2, vint(3, 1))]),
      ...len(11, [...str(1, 'score'), ...len(2, dbl(2, 2.5))]),
    ];
    const result = len(5, [
      ...len(1, lvInt(7)),
      ...len(1, lvString('x')),
      ...len(
        1,
        [0x20, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
      ),
    ]);
    const bytes = new Uint8Array([
      ...len(1, [...str(1, 'v1'), ...len(3, op)]),
      ...len(2, result),
      ...len(3, len(3, entityOp)),
      ...str(99, 'unknown fields are skipped'),
    ]);
    const decoded = decodeActionResponse(bytes);
    expect(decoded.stateDelta).toEqual({
      operations: [{op: 'add', state_path: 'notes', value: {title: 'hi'}}],
    });
    expect(decoded.hasResult).toBe(true);
    expect(decoded.result).toEqual([7, 'x', -1]);
    expect(decoded.entities).toEqual({
      operations: [
        {
          op: 'replace',
          entity_id: '1',
          entity_type: 'note',
          entity_properties: {done: true, score: 2.5},
        },
      ],
    });
  });

  it('leaves result unset when the server sent none', () => {
    const decoded = decodeActionResponse(new Uint8Array());
    expect(decoded.hasResult).toBe(false);
    expect(decoded.result).toBeUndefined();
  });

  it('decodes command_key and CommandList in state_delta operations', () => {
    const cmd = [...vint(1, 1), ...len(3, str(1, 'flag'))];
    const cmdOp = [
      ...vint(1, 1), // PATCH_OP_ADD
      ...str(17, 'cmd_1'),
      ...len(18, len(1, cmd)),
    ];
    const bytes = new Uint8Array(len(1, len(3, cmdOp)));
    const decoded = decodeActionResponse(bytes);
    expect(decoded.stateDelta).toEqual({
      operations: [
        {
          op: 'add',
          command_key: 'cmd_1',
          commands: {
            commands: [
              {
                __wire: true,
                type: 1,
                toggle_state_params: {key: 'flag'},
              },
            ],
          },
        },
      ],
    });
  });

  it('keeps wire-decoded literal values and enum params intact through normalization', () => {
    // SET_STATE k = {a: "x"}: a struct whose decoded value is already a JS object.
    const struct = len(6, len(1, [...str(1, 'a'), ...len(2, str(1, 'x'))]));
    const setState = [
      ...vint(1, 2),
      ...len(2, [...str(1, 'k'), ...len(2, struct)]),
    ];
    // CLIPBOARD WRITE: `action` is the enum 1, not the command kind.
    const clipboard = [
      ...vint(1, 19),
      ...len(19, [...vint(1, 1), ...str(2, 'hi')]),
    ];
    const cmdOp = [
      ...vint(1, 0),
      ...str(17, 'cmds'),
      ...len(18, [...len(1, setState), ...len(1, clipboard)]),
    ];
    const decoded = decodeActionResponse(new Uint8Array(len(1, len(3, cmdOp))));
    const [setCmd, clipCmd] = normalizeCommandList(
      (decoded.stateDelta as any).operations[0].commands,
    );
    expect(setCmd.__action_type).toBe('setState');
    expect(setCmd.value).toEqual({a: 'x'});
    expect(clipCmd.__action_type).toBe('clipboard');
    expect(clipCmd.action).toBe(1);
    expect(clipCmd.text).toBe('hi');
  });

  it('decodes timers and entity patches with fixed values, as the native clients do', () => {
    // SET_TIMER "poll" every 500 ms, repeating, toggling `flag`.
    const toggle = [...vint(1, 1), ...len(3, str(1, 'flag'))];
    const setTimer = [
      ...vint(1, 26),
      ...len(30, [
        ...str(1, 'poll'),
        ...vint(3, 500),
        ...vint(5, 1),
        ...len(6, toggle),
      ]),
    ];
    const cancelTimer = [...vint(1, 27), ...len(31, str(1, 'poll'))];
    // PATCH_ENTITIES: delete Todo:7 under rollback "r1".
    const patch = [
      ...vint(1, 2),
      ...str(2, 'Todo'),
      ...str(3, '7'),
      ...str(7, 'r1'),
    ];
    const patchEntities = [...vint(1, 24), ...len(25, len(1, patch))];
    const cmdOp = [
      ...vint(1, 0),
      ...str(17, 'cmds'),
      ...len(18, [
        ...len(1, setTimer),
        ...len(1, cancelTimer),
        ...len(1, patchEntities),
      ]),
    ];
    const decoded = decodeActionResponse(new Uint8Array(len(1, len(3, cmdOp))));
    const [timer, cancel, entities] = normalizeCommandList(
      (decoded.stateDelta as any).operations[0].commands,
    );
    expect(timer.__action_type).toBe('setTimer');
    expect(timer.timer_id).toBe('poll');
    expect(timer.interval_ms).toBe(500);
    expect(timer.repeat).toBe(true);
    expect(timer.commands.map((c: any) => c.__action_type)).toEqual([
      'toggleState',
    ]);
    expect(cancel.__action_type).toBe('cancelTimer');
    expect(cancel.timer_id).toBe('poll');
    expect(entities.__action_type).toBe('patchEntities');
    expect(entities.patches).toEqual([
      {kind: 'delete', entityType: 'Todo', id: '7', rollbackId: 'r1'},
    ]);
  });

  it('drops a wire timer or entity patch that carries an expression', () => {
    const expr = len(2, str(1, 'x')); // an `Expr` with an ident
    const dynamicTimer = [
      ...vint(1, 26),
      ...len(30, [...str(1, 'poll'), ...len(4, expr)]),
    ];
    const field = [...str(1, 'title'), ...len(2, expr)];
    const mergePatch = [
      ...vint(1, 1),
      ...str(2, 'Todo'),
      ...str(3, '7'),
      ...len(5, field),
    ];
    const dynamicPatch = [...vint(1, 24), ...len(25, len(1, mergePatch))];
    const cmdOp = [
      ...vint(1, 0),
      ...str(17, 'cmds'),
      ...len(18, [...len(1, dynamicTimer), ...len(1, dynamicPatch)]),
    ];
    const decoded = decodeActionResponse(new Uint8Array(len(1, len(3, cmdOp))));
    const out = normalizeCommandList(
      (decoded.stateDelta as any).operations[0].commands,
    );
    expect(out.map((c) => c.__action_type)).not.toContain('patchEntities');
  });
});

describe('executeGrpcAction', () => {
  const g = globalThis as any;
  let savedWindow: any;
  let calls: Array<{url: string; opts: any}>;
  let applied: any[];
  let respond: () => any;

  beforeEach(() => {
    savedWindow = g.window;
    calls = [];
    applied = [];
    respond = () => {
      throw new Error('no response configured');
    };
    g.window = {
      Aether: {
        isCurrentRouteTrusted: () => true,
        allowedRpc: [] as string[],
        fetch: async (url: string, opts: any) => {
          calls.push({url, opts});
          return respond();
        },
      },
      AetherPlugins: {state: {applyStateDelta: (d: any) => applied.push(d)}},
    };
  });
  afterEach(() => {
    g.window = savedWindow;
  });

  function response(
    status: number,
    body: Uint8Array,
    hdrs: Record<string, string> = {},
  ) {
    return {
      status,
      headers: {get: (n: string) => hdrs[n.toLowerCase()] ?? null},
      arrayBuffer: async () =>
        body.buffer.slice(body.byteOffset, body.byteOffset + body.byteLength),
    };
  }

  it('posts a framed FormData to the endpoint and applies the response', async () => {
    const message = new Uint8Array([
      ...len(1, len(3, [...str(5, 'saved'), ...len(3, vint(3, 1))])),
      ...len(2, lvString('ok')),
    ]);
    respond = () =>
      response(200, concat(frame(message), trailers('grpc-status: 0\r\n')));
    const result = await executeGrpcAction({
      url: '/api/notes/save',
      grpcPath: '/notes.v1.Notes/Save',
      endpointOrigin: 'https://api.example.com/',
      timeoutMs: 1500,
      params: {id: 4},
      rollbackId: 'rb',
    });
    expect(result).toBe('ok');
    expect(calls.length).toBe(1);
    expect(calls[0].url).toBe('https://api.example.com/notes.v1.Notes/Save');
    const h = calls[0].opts.headers;
    expect(h['Content-Type']).toBe('application/grpc-web+proto');
    expect(h['X-Grpc-Web']).toBe('1');
    expect(h['X-Aether-Platform']).toBe('web');
    expect(h['grpc-timeout']).toBe('1500m');
    expect(h['X-Aether-Rollback-Id']).toBe('rb');
    expect(calls[0].opts.credentials).toBeUndefined();
    expect(Array.from(calls[0].opts.body)).toEqual(
      Array.from(frame(encodeFormData('/api/notes/save', {id: 4}, 'rb'))),
    );
    expect(applied).toEqual([
      {operations: [{op: 'replace', state_path: 'saved', value: true}]},
    ]);
  });

  it('rejects with the server status and applies nothing', async () => {
    respond = () =>
      response(200, trailers('grpc-status: 7\r\ngrpc-message: nope\r\n'));
    await expectAsync(
      executeGrpcAction({url: 'a', grpcPath: '/s.S/M'}),
    ).toBeRejectedWith(
      jasmine.objectContaining({name: 'GrpcError', code: 7, message: 'nope'}),
    );
    expect(applied).toEqual([]);
  });

  it('marks a transport failure as a network UNAVAILABLE', async () => {
    respond = () => {
      throw new TypeError('Failed to fetch');
    };
    await expectAsync(
      executeGrpcAction({url: 'a', grpcPath: '/s.S/M'}),
    ).toBeRejectedWith(jasmine.objectContaining({code: 14, network: true}));
  });

  it('holds untrusted routes to the RPC allowlist (URL and method) and omits credentials', async () => {
    g.window.Aether.isCurrentRouteTrusted = () => false;
    const req = {
      url: '/api/a',
      grpcPath: '/s.S/M',
      endpointOrigin: 'https://api.example.com',
    };
    for (const allowed of [[], ['/api/a'], ['/s.S/*']]) {
      g.window.Aether.allowedRpc = allowed;
      await expectAsync(executeGrpcAction(req))
        .withContext(JSON.stringify(allowed))
        .toBeRejectedWith(jasmine.objectContaining({code: 7}));
    }
    expect(calls.length).toBe(0);

    g.window.Aether.allowedRpc = ['/api/a', '/s.S/*'];
    respond = () =>
      response(
        200,
        concat(frame(new Uint8Array()), trailers('grpc-status: 0\r\n')),
      );
    expect(await executeGrpcAction(req)).toBeUndefined();
    expect(calls[0].opts.credentials).toBe('omit');
  });

  it('calls SubmitAction when the endpoint names no method, and refuses a bad one', async () => {
    respond = () =>
      response(
        200,
        concat(frame(new Uint8Array()), trailers('grpc-status: 0\r\n')),
      );
    await executeGrpcAction({url: '/api/a', grpcPath: ''});
    expect(calls[0].url).toBe(
      '/aetherux.protocol.AetherActionService/SubmitAction',
    );
    await expectAsync(
      executeGrpcAction({url: '/api/a', grpcPath: 'no-slash'}),
    ).toBeRejectedWith(jasmine.objectContaining({code: 13}));
    expect(calls.length).toBe(1);
  });
});
