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

// A gRPC-Web server-action backend with no dependencies (Node.js 18+).
//
//   node server.js [port]      # default 8082
//
// It serves `aetherux.protocol.AetherActionService/SubmitAction`
// (protocol/action_service.proto): one method for every action, dispatched on
// `FormData.action`, the action URL. Requests are `FormData`, responses
// `ActionResponse` (protocol/layout.proto), in gRPC-Web framing with the status
// in a trailer frame, which is what browsers and the Android / iOS SDKs send
// when no native gRPC transport is registered.
//
// Actions:
//   /api/notes/add     {title}  -> state_delta appending to `notes`
//   /api/notes/count   {}       -> result: the number of notes
//   anything else               -> NOT_FOUND (5)
//
// The protobuf codec is hand-written to keep the sample dependency-free; a
// real service would generate it from the .proto files (protoc, buf).

'use strict';

const http = require('http');

const SUBMIT_ACTION = '/aetherux.protocol.AetherActionService/SubmitAction';
const ALLOWED_ORIGIN = process.env.ALLOWED_ORIGIN || '*';
const PATCH_OP = {
  replace: 0,
  add: 1,
  remove: 2,
  move: 3
};

// --- protobuf wire helpers ---------------------------------------------------

function varint(n) {
  const out = [];
  while (n > 0x7f) {
    out.push((n & 0x7f) | 0x80);
    n = Math.floor(n / 128);
  }
  out.push(n);
  return Buffer.from(out);
}
const tag = (no, wire) => varint((no << 3) | wire);
const lenField = (no, buf) =>
    Buffer.concat([tag(no, 2), varint(buf.length), buf]);
const strField = (no, s) =>
    (s ? lenField(no, Buffer.from(s, 'utf8')) : Buffer.alloc(0));

/** Encodes a JS value as a `LiteralValue`. */
function literal(v) {
  if (typeof v === 'string') return lenField(1, Buffer.from(v, 'utf8'));
  if (typeof v === 'boolean')
    return Buffer.concat([tag(3, 0), varint(v ? 1 : 0)]);
  if (typeof v === 'number' && Number.isSafeInteger(v) && v >= 0) {
    return Buffer.concat([tag(4, 0), varint(v)]);
  }
  if (typeof v === 'number') {
    const b = Buffer.alloc(8);
    b.writeDoubleLE(v);
    return Buffer.concat([tag(2, 1), b]);
  }
  if (Array.isArray(v))
    return lenField(5, Buffer.concat(v.map((x) => lenField(1, literal(x)))));
  if (v && typeof v === 'object') {
    const entries = Object.entries(v).map(
        ([k, x]) => lenField(
            1, Buffer.concat([strField(1, k), lenField(2, literal(x))])));
    return lenField(6, Buffer.concat(entries));
  }
  return Buffer.alloc(0);  // null: an unset LiteralValue
}

/**
 * Encodes `ActionResponse {state_delta=1, result=2}`; `ops` like the JSON
 * envelope.
 */
function actionResponse({ops = [], result} = {}) {
  const operations =
      ops.map((op) => lenField(3, Buffer.concat([
                op.op ? Buffer.concat([tag(1, 0), varint(PATCH_OP[op.op])]) :
                        Buffer.alloc(0),
                lenField(3, literal(op.value)),
                strField(5, op.state_path),
              ])));
  return Buffer.concat([
    operations.length ? lenField(1, Buffer.concat(operations)) :
                        Buffer.alloc(0),
    result === undefined ? Buffer.alloc(0) : lenField(2, literal(result)),
  ]);
}

/**
 * Decodes `FormData {fields=1 (map<string, LiteralValue>), action=2,
 * rollback_id=3}`.
 */
function decodeFormData(buf) {
  const out = {fields: {}, action: '', rollbackId: ''};
  let pos = 0;
  const readVarint = () => {
    let n = 0;
    let mul = 1;
    for (;;) {
      const b = buf[pos++];
      n += (b & 0x7f) * mul;
      if (b < 0x80) return n;
      mul *= 128;
    }
  };
  const readBytes = () => {
    const n = readVarint();
    const b = buf.subarray(pos, pos + n);
    pos += n;
    return b;
  };
  while (pos < buf.length) {
    const t = readVarint();
    if ((t & 7) !== 2) throw new Error(`unexpected wire type in FormData`);
    const field = t >>> 3;
    const bytes = readBytes();
    if (field === 2)
      out.action = bytes.toString('utf8');
    else if (field === 3)
      out.rollbackId = bytes.toString('utf8');
    else if (field === 1) {
      // Map entry: key=1 (string), value=2 (LiteralValue whose string_value=1).
      const entry = decodeFormData.entry(bytes);
      out.fields[entry.key] = entry.value;
    }
  }
  return out;
}
decodeFormData.entry = (buf) => {
  // Every client sends string values only, so a tiny reader is enough.
  const sub = (b, want) => {
    let pos = 0;
    while (pos < b.length) {
      const t = b[pos++];
      let n = 0;
      let mul = 1;
      for (;;) {
        const x = b[pos++];
        n += (x & 0x7f) * mul;
        if (x < 0x80) break;
        mul *= 128;
      }
      const v = b.subarray(pos, pos + n);
      pos += n;
      if (t >>> 3 === want) return v;
    }
    return Buffer.alloc(0);
  };
  return {
    key: sub(buf, 1).toString('utf8'),
    value: sub(sub(buf, 2), 1).toString('utf8')
  };
};

// --- gRPC-Web framing
// ----------------------------------------------------------

function frame(flags, payload) {
  const header = Buffer.alloc(5);
  header[0] = flags;
  header.writeUInt32BE(payload.length, 1);
  return Buffer.concat([header, payload]);
}
function trailers(status, message) {
  const text = `grpc-status: ${status}\r\ngrpc-message: ${
      encodeURIComponent(message || '')}\r\n`;
  return frame(0x80, Buffer.from(text, 'utf8'));
}

// --- the service
// ---------------------------------------------------------------

const notes = [];

/** Returns `{ops, result}` or throws `{code, message}`. */
function submitAction({action, fields}) {
  switch (action) {
    case '/api/notes/add': {
      const title = (fields.title || '').trim();
      if (!title)
        throw {code: 3, message: 'title is required'};  // INVALID_ARGUMENT
      const note = {id: `n${notes.length + 1}`, title};
      notes.push(note);
      return {ops: [{op: 'add', state_path: 'notes', value: note}]};
    }
    case '/api/notes/count':
      return {result: notes.length};
    default:
      throw {code: 5, message: `no action ${action}`};  // NOT_FOUND
  }
}

const CORS = {
  'Access-Control-Allow-Origin': ALLOWED_ORIGIN,
  'Access-Control-Allow-Methods': 'POST',
  'Access-Control-Allow-Headers':
      'content-type, x-grpc-web, x-aether-rollback-id, x-aether-platform, grpc-timeout',
  'Access-Control-Expose-Headers': 'grpc-status, grpc-message',
};

const server = http.createServer((req, res) => {
  if (req.method === 'OPTIONS') {
    res.writeHead(204, CORS);
    return res.end();
  }
  if (req.method !== 'POST' || req.url.split('?')[0] !== SUBMIT_ACTION) {
    res.writeHead(404, CORS);
    return res.end();
  }
  const chunks = [];
  req.on('data', (c) => chunks.push(c));
  req.on('end', () => {
    const body = Buffer.concat(chunks);
    res.writeHead(200, {...CORS, 'Content-Type': 'application/grpc-web+proto'});
    try {
      if (body.length < 5 || body[0] !== 0)
        throw {code: 13, message: 'expected one uncompressed frame'};
      const form = decodeFormData(body.subarray(5, 5 + body.readUInt32BE(1)));
      res.end(Buffer.concat(
          [frame(0, actionResponse(submitAction(form))), trailers(0)]));
    } catch (e) {
      const code = typeof e.code === 'number' ? e.code : 13;
      res.end(trailers(code, e.message || String(e)));
    }
  });
});

if (require.main === module) {
  const port = Number(process.argv[2] || process.env.PORT || 8082);
  server.listen(
      port,
      () => console.log(
          `gRPC-Web actions on http://localhost:${port}${SUBMIT_ACTION}`));
}

module.exports = {
  server,
  actionResponse,
  decodeFormData
};
