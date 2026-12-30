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

// client/web/runtime/src/plugins/grpc.ts
// gRPC-Web transport for server actions whose endpoint says `"web": "grpc"`
// in aether_app_config.json (the `ServerActionParams.web_transport` stamp).
//
// A lazy chunk: the SSR preloads it only on pages with such an action
// (`required_plugins`), and the server action / `rpc.ts` import it on demand
// otherwise, so apps that only speak HTTP+JSON never download it.
//
// It speaks the same contract as the native clients (core/src/entity_arena.rs):
//
//  * request: one `FormData {fields, action, rollback_id}` message (every
//    field a `string_value`), POSTed as `application/grpc-web+proto` to
//    `endpointOrigin + grpcPath`;
//  * response: one `ActionResponse {state_delta, result, entities}` data frame
//    plus a trailer frame carrying `grpc-status` / `grpc-message` (a
//    `grpc-status` response header, e.g. a trailers-only error, wins);
//  * errors reject with `GrpcError` (`err.code` = the gRPC status code).
//
// A hand-written codec for the handful of messages involved, rather than a
// protobuf library, keeps the chunk a few KB.

import {StateWriteSource} from '../constants';
import {applyStateDeltaViaStatePlugin, isRpcAllowed} from './common';

declare const HAS_BLOBS: boolean;

/** gRPC status codes this module produces itself. */
export const GRPC_UNKNOWN = 2;
export const GRPC_DEADLINE_EXCEEDED = 4;
export const GRPC_PERMISSION_DENIED = 7;
export const GRPC_UNIMPLEMENTED = 12;
export const GRPC_INTERNAL = 13;
export const GRPC_UNAVAILABLE = 14;
export const GRPC_UNAUTHENTICATED = 16;

const CONTENT_TYPE = 'application/grpc-web+proto';
/** Method of an endpoint without `grpc_service` / `grpc_method` (action_service.proto). */
export const DEFAULT_GRPC_PATH =
  '/aetherux.protocol.AetherActionService/SubmitAction';
const FLAG_COMPRESSED = 0x01;
const FLAG_TRAILERS = 0x80;
const PATCH_OPS = ['replace', 'add', 'remove', 'move'];

/** A failed gRPC call. `network` marks a transport failure (no response). */
export interface GrpcError extends Error {
  code: number;
  network?: boolean;
}

export function grpcError(
  code: number,
  message: string,
  network = false,
): GrpcError {
  const err = new Error(message || `gRPC error ${code}`) as GrpcError;
  err.name = 'GrpcError';
  err.code = code;
  if (network) err.network = true;
  return err;
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

const textEncoder = new TextEncoder();

class Writer {
  bytes: number[] = [];
  varint(v: number): void {
    while (v > 0x7f) {
      this.bytes.push((v & 0x7f) | 0x80);
      v = Math.floor(v / 128);
    }
    this.bytes.push(v);
  }
  /** A length-delimited field (wire type 2). */
  field(no: number, data: Uint8Array | number[]): void {
    this.varint((no << 3) | 2);
    this.varint(data.length);
    for (let i = 0; i < data.length; i++) this.bytes.push(data[i]);
  }
  str(no: number, s: string): void {
    if (s) this.field(no, textEncoder.encode(s));
  }
}

/**
 * A param as the string the native clients send: strings as-is, numbers and
 * booleans in their JS spelling, `null` / `undefined` empty, lists and
 * objects as JSON text.
 */
export function fieldString(v: unknown): string {
  if (v === null || v === undefined) return '';
  if (typeof v === 'string') return v;
  if (typeof v === 'object') return JSON.stringify(v);
  return String(v);
}

/** Serializes `FormData {fields=1, action=2, rollback_id=3}`. */
export function encodeFormData(
  action: string,
  params: Record<string, unknown> | undefined,
  rollbackId = '',
): Uint8Array {
  const w = new Writer();
  for (const k of Object.keys(params || {}).sort()) {
    const value = new Writer();
    value.field(1, textEncoder.encode(fieldString(params![k])));
    const entry = new Writer();
    entry.str(1, k);
    entry.field(2, value.bytes);
    w.field(1, entry.bytes);
  }
  w.str(2, action);
  w.str(3, rollbackId);
  return new Uint8Array(w.bytes);
}

/** Wraps a message in the 5-byte gRPC length prefix (uncompressed). */
export function frame(message: Uint8Array): Uint8Array {
  const out = new Uint8Array(5 + message.length);
  new DataView(out.buffer).setUint32(1, message.length);
  out.set(message, 5);
  return out;
}

// ---------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------

const textDecoder = new TextDecoder();

class Reader {
  pos = 0;
  constructor(readonly buf: Uint8Array) {}
  get done(): boolean {
    return this.pos >= this.buf.length;
  }
  varint(): bigint {
    let result = BigInt(0);
    let shift = BigInt(0);
    for (;;) {
      if (this.pos >= this.buf.length) throw new Error('truncated varint');
      const b = this.buf[this.pos++];
      result |= BigInt(b & 0x7f) << shift;
      if (b < 0x80) return result;
      shift += BigInt(7);
    }
  }
  int(): number {
    return Number(this.varint());
  }
  bytes(): Uint8Array {
    const len = this.int();
    const end = this.pos + len;
    if (end > this.buf.length) throw new Error('truncated field');
    const out = this.buf.subarray(this.pos, end);
    this.pos = end;
    return out;
  }
  /** Calls `fn(fieldNo, wireType)` per field; `fn` returns false to skip it. */
  each(fn: (no: number, wire: number) => boolean): void {
    while (!this.done) {
      const tag = this.int();
      const no = tag >>> 3;
      const wire = tag & 7;
      if (!fn(no, wire)) this.skip(wire);
    }
  }
  skip(wire: number): void {
    if (wire === 0) this.varint();
    else if (wire === 1) this.pos += 8;
    else if (wire === 2) this.bytes();
    else if (wire === 5) this.pos += 4;
    else throw new Error(`unsupported wire type ${wire}`);
  }
}

/** A `LiteralValue` as a JS value (unset is `null`, as in core). */
export function decodeLiteralValue(buf: Uint8Array): unknown {
  let out: unknown = null;
  const r = new Reader(buf);
  r.each((no, wire) => {
    if (no === 1 && wire === 2) out = textDecoder.decode(r.bytes());
    else if (no === 2 && wire === 1) {
      out = new DataView(r.buf.buffer, r.buf.byteOffset + r.pos, 8).getFloat64(
        0,
        true,
      );
      r.pos += 8;
    } else if (no === 3 && wire === 0) out = r.int() !== 0;
    else if (no === 4 && wire === 0)
      out = Number(BigInt.asIntN(64, r.varint()));
    else if (no === 5 && wire === 2) {
      const items: unknown[] = [];
      const lr = new Reader(r.bytes());
      lr.each(
        (n, w) =>
          n === 1 &&
          w === 2 &&
          (items.push(decodeLiteralValue(lr.bytes())), true),
      );
      out = items;
    } else if (no === 6 && wire === 2) {
      const sr = new Reader(r.bytes());
      const fields: Record<string, unknown> = {};
      sr.each(
        (n, w) =>
          n === 1 && w === 2 && (decodeMapEntry(sr.bytes(), fields), true),
      );
      out = fields;
    } else return false;
    return true;
  });
  return out;
}

/** One `map<string, LiteralValue>` entry, into `into`. */
function decodeMapEntry(buf: Uint8Array, into: Record<string, unknown>): void {
  let key = '';
  let value: unknown = null;
  const r = new Reader(buf);
  r.each((no, wire) => {
    if (wire !== 2) return false;
    if (no === 1) key = textDecoder.decode(r.bytes());
    else if (no === 2) value = decodeLiteralValue(r.bytes());
    else return false;
    return true;
  });
  // Server data: `__proto__` must not become a prototype assignment.
  if (key === '__proto__') return;
  into[key] = value;
}

const OP_STRING_FIELDS: Record<number, string> = {
  2: 'path',
  5: 'state_path',
  6: 'session_path',
  7: 'storage_path',
  8: 'entity_id',
  9: 'set_id',
  10: 'from_path',
  14: 'rollback_id',
  16: 'entity_type',
  17: 'command_key',
};

function decodeFloat32(r: Reader): number {
  const v = new DataView(r.buf.buffer, r.buf.byteOffset + r.pos, 4).getFloat32(
    0,
    true,
  );
  r.pos += 4;
  return v;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  if (typeof btoa !== 'function') {
    throw new Error('[Aether gRPC] base64 encoding requires btoa');
  }
  return btoa(binary);
}

/**
 * Consumes an embedded `google.api.expr.v1alpha1.Expr`. The web runtime runs
 * compiled manifest entries, not ASTs, so the AST itself is not decoded; the
 * returned (non-null object) marker lets `normalizeProtoCommand` report it.
 */
function skipExpr(r: Reader): Record<string, never> {
  r.bytes();
  return {};
}

/** Decodes a wire `Command` message into a proto-shaped object for `normalizeProtoCommand`. */
function decodeCommand(buf: Uint8Array): Record<string, unknown> {
  // `LiteralValue`s below are already JS values (`decodeLiteralValue`), not
  // proto-JSON; `__wire` tells `normalizeProtoCommand` not to unwrap them.
  const cmd: Record<string, unknown> = {__wire: true};
  const r = new Reader(buf);
  r.each((no, wire) => {
    if (no === 1 && wire === 0) {
      cmd.type = r.int();
      return true;
    }
    if (wire !== 2) return false;
    const sub = new Reader(r.bytes());
    switch (no) {
      case 2: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.key = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2)
            p.value = decodeLiteralValue(sub.bytes());
          else if (n === 3 && w === 2) p.value_expr = skipExpr(sub);
          else if (n === 4 && w === 2) p.key_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.set_state_params = p;
        return true;
      }
      case 3: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.key = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.toggle_state_params = p;
        return true;
      }
      case 4: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.screen_id = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 0) p.replace = sub.int() !== 0;
          else if (n === 4 && w === 0)
            p.history_delta = Number(BigInt.asIntN(32, sub.varint()));
          else if (n === 5 && w === 0) p.prefetch_strategy = sub.int();
          else if (n === 2 && w === 2) p.screen_id_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.navigate_params = p;
        return true;
      }
      case 5: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0)
            p.delay_ms = Number(BigInt.asIntN(32, sub.varint()));
          else if (n === 2 && w === 2) p.command = decodeCommand(sub.bytes());
          else if (n === 3 && w === 2) p.delay_ms_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.delayed_command_params = p;
        return true;
      }
      case 6: {
        const commands: Array<Record<string, unknown>> = [];
        const p: Record<string, unknown> = {commands};
        sub.each((n, w) => {
          if (n === 1 && w === 2) commands.push(decodeCommand(sub.bytes()));
          else if (n === 2 && w === 2)
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 3 && w === 2)
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 4 && w === 2)
            p.error_state_key = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.parallel_command_params = p;
        return true;
      }
      case 7: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.url = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2)
            decodeMapEntry(
              sub.bytes(),
              (p.params ||= {}) as Record<string, unknown>,
            );
          else if (n === 3 && w === 2)
            p.target_state_key = textDecoder.decode(sub.bytes());
          else if (n === 4 && w === 2)
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 5 && w === 2)
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 6 && w === 2)
            p.error_state_key = textDecoder.decode(sub.bytes());
          else if (n === 8 && w === 0) p.rollback_on_error = sub.int() !== 0;
          else if (n === 9 && w === 2)
            p.rollback_id = textDecoder.decode(sub.bytes());
          else if (n === 10 && w === 2)
            p.target_binding = textDecoder.decode(sub.bytes());
          else if (n === 7 && w === 2) p.optimistic_state = skipExpr(sub);
          else if (n === 11 && w === 0) p.enc_type = sub.int();
          else if (n === 12 && w === 0) p.mobile_transport = sub.int();
          else if (n === 13 && w === 0) p.web_transport = sub.int();
          else if (n === 14 && w === 2)
            p.grpc_path = textDecoder.decode(sub.bytes());
          else if (n === 15 && w === 2)
            p.endpoint_origin = textDecoder.decode(sub.bytes());
          else if (n === 16 && w === 0) p.timeout_ms = Number(sub.varint());
          else if (n === 17 && w === 0) p.response_mode = sub.int();
          else if (n === 18 && w === 0) p.method = sub.int();
          else if (n === 19 && w === 2) p.url_expr = skipExpr(sub);
          else if (n === 20 && w === 2) p.params_expr = skipExpr(sub);
          else if (n === 21 && w === 2) p.headers_expr = skipExpr(sub);
          else if (n === 22 && w === 2) p.body_expr = skipExpr(sub);
          else if (n === 23 && w === 2)
            p.response_binding = textDecoder.decode(sub.bytes());
          else if (n === 24 && w === 0) p.http_errors_succeed = sub.int() !== 0;
          else if (n === 25 && w === 0) p.response_as_text = sub.int() !== 0;
          else return false;
          return true;
        });
        cmd.server_action_params = p;
        return true;
      }
      case 8: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.resource_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.url = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 0) p.force_refetch = sub.int() !== 0;
          else if (n === 4 && w === 2) p.url_expr = skipExpr(sub);
          else if (n === 5 && w === 2)
            p.target_binding = textDecoder.decode(sub.bytes());
          else if (n === 6 && w === 2)
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 7 && w === 2)
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 8 && w === 2)
            p.error_state_key = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.fetch_resource_params = p;
        return true;
      }
      case 9: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.tag_pattern = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.tag_pattern_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.invalidate_resources_params = p;
        return true;
      }
      case 10: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 0) p.select_all = sub.int() !== 0;
          else if (n === 3 && w === 2) p.target_node_id_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.focus_node_params = p;
        return true;
      }
      case 11: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.target_node_id_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.blur_node_params = p;
        return true;
      }
      case 12: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 0) p.animated = sub.int() !== 0;
          else if (n === 3 && w === 2)
            p.align_block = textDecoder.decode(sub.bytes());
          else if (n === 4 && w === 2) p.target_node_id_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.scroll_into_view_params = p;
        return true;
      }
      case 13: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 5) p.x = decodeFloat32(sub);
          else if (n === 3 && w === 5) p.y = decodeFloat32(sub);
          else if (n === 4 && w === 5) p.delta_x = decodeFloat32(sub);
          else if (n === 5 && w === 5) p.delta_y = decodeFloat32(sub);
          else if (n === 6 && w === 0) p.relative = sub.int() !== 0;
          else if (n === 7 && w === 0) p.animated = sub.int() !== 0;
          else if (n === 9 && w === 2) p.item_index_expr = skipExpr(sub);
          else if (n === 15 && w === 2) p.target_node_id_expr = skipExpr(sub);
          else if (n === 16 && w === 2) p.x_expr = skipExpr(sub);
          else if (n === 17 && w === 2) p.y_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.scroll_node_params = p;
        return true;
      }
      case 14: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 0) p.command = sub.int();
          else if (n === 3 && w === 5) p.seek_time_seconds = decodeFloat32(sub);
          else if (n === 4 && w === 0) p.muted = sub.int() !== 0;
          else if (n === 5 && w === 5) p.volume = decodeFloat32(sub);
          else if (n === 6 && w === 5) p.playback_rate = decodeFloat32(sub);
          else if (n === 7 && w === 2) p.target_node_id_expr = skipExpr(sub);
          else if (n === 8 && w === 2) p.seek_time_seconds_expr = skipExpr(sub);
          else if (n === 9 && w === 2) p.muted_expr = skipExpr(sub);
          else if (n === 10 && w === 2) p.volume_expr = skipExpr(sub);
          else if (n === 11 && w === 2) p.playback_rate_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.media_control_params = p;
        return true;
      }
      case 15: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0) p.dialog_type = sub.int();
          else if (n === 2 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 0) p.open = sub.int() !== 0;
          else if (n === 4 && w === 0) p.modal = sub.int() !== 0;
          else if (n === 5 && w === 2)
            p.message = textDecoder.decode(sub.bytes());
          else if (n === 6 && w === 2)
            p.title = textDecoder.decode(sub.bytes());
          else if (n === 7 && w === 2)
            p.target_state_key = textDecoder.decode(sub.bytes());
          else if (n === 8 && w === 2)
            p.target_binding = textDecoder.decode(sub.bytes());
          else if (n === 9 && w === 2)
            p.confirm_label = textDecoder.decode(sub.bytes());
          else if (n === 10 && w === 2)
            p.cancel_label = textDecoder.decode(sub.bytes());
          else if (n === 11 && w === 2)
            ((p.on_confirm ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 12 && w === 2)
            ((p.on_cancel ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 13 && w === 0) p.presentation = sub.int();
          else if (n === 14 && w === 2) p.message_expr = skipExpr(sub);
          else if (n === 15 && w === 2) p.title_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.dialog_params = p;
        return true;
      }
      case 16: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.target_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2)
            p.class_name = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 0) p.toggle = sub.int() !== 0;
          else if (n === 4 && w === 2) p.target_node_id_expr = skipExpr(sub);
          else if (n === 5 && w === 2) p.class_name_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.toggle_class_params = p;
        return true;
      }
      case 17: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.title = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.title_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.set_metadata_params = p;
        return true;
      }
      case 18: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0) p.pattern = sub.int();
          else if (n === 2 && w === 0)
            p.duration_ms = Number(BigInt.asIntN(32, sub.varint()));
          else if (n === 3 && w === 5) p.intensity = decodeFloat32(sub);
          else return false;
          return true;
        });
        cmd.haptic_params = p;
        return true;
      }
      case 19: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0) p.action = sub.int();
          else if (n === 2 && w === 2) p.text = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 2)
            p.target_state_key = textDecoder.decode(sub.bytes());
          else if (n === 4 && w === 2)
            p.target_binding = textDecoder.decode(sub.bytes());
          else if (n === 5 && w === 2) p.text_expr = skipExpr(sub);
          else if (n === 6 && w === 2)
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 7 && w === 2)
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 8 && w === 2)
            p.error_state_key = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.clipboard_params = p;
        return true;
      }
      case 20: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.title = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.text = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 2) p.url = textDecoder.decode(sub.bytes());
          else if (n === 4 && w === 2)
            p.dialog_title = textDecoder.decode(sub.bytes());
          else if (n === 5 && w === 2) p.title_expr = skipExpr(sub);
          else if (n === 6 && w === 2) p.text_expr = skipExpr(sub);
          else if (n === 7 && w === 2) p.url_expr = skipExpr(sub);
          else if (n === 8 && w === 2) p.dialog_title_expr = skipExpr(sub);
          else if (n === 9 && w === 2) {
            const f: Record<string, unknown> = {};
            const fSub = new Reader(sub.bytes());
            fSub.each((fn, fw) => {
              if (fn === 1 && fw === 2) f.filename = textDecoder.decode(fSub.bytes());
              else if (fn === 2 && fw === 2) f.mime_type = textDecoder.decode(fSub.bytes());
              else if (fn === 3 && fw === 2) f.data = fSub.bytes();
              else if (fn === 4 && fw === 2) f.url = textDecoder.decode(fSub.bytes());
              else if (fn === 5 && fw === 2) f.filename_expr = skipExpr(fSub);
              else if (fn === 6 && fw === 2) f.mime_type_expr = skipExpr(fSub);
              else if (fn === 7 && fw === 2) f.data_expr = skipExpr(fSub);
              else if (fn === 8 && fw === 2) f.url_expr = skipExpr(fSub);
              else return false;
              return true;
            });
            ((p.files ||= []) as Array<Record<string, unknown>>).push(f);
          } else if (
            (typeof HAS_BLOBS === 'undefined' || HAS_BLOBS) &&
            n === 10 &&
            w === 2
          ) {
            p.blob_id = textDecoder.decode(sub.bytes());
          } else return false;
          return true;
        });
        cmd.share_params = p;
        return true;
      }
      case 21: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0) p.action = sub.int();
          else if (n === 2 && w === 2)
            p.target_state_key = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 0) p.facing = sub.int();
          else if (n === 4 && w === 5) p.quality = decodeFloat32(sub);
          else if (n === 5 && w === 0) p.allow_editing = sub.int() !== 0;
          else if (n === 6 && w === 2)
            p.target_binding = textDecoder.decode(sub.bytes());
          else if (n === 7 && w === 2)
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 8 && w === 2)
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 9 && w === 2)
            p.error_state_key = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.camera_params = p;
        return true;
      }
      case 22: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.form_node_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2)
            p.target_binding = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 2)
            p.target_state_key = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.serialize_form_params = p;
        return true;
      }
      case 23: {
        const commands: Array<Record<string, unknown>> = [];
        sub.each((n, w) => {
          if (n === 1 && w === 2) commands.push(decodeCommand(sub.bytes()));
          else return false;
          return true;
        });
        cmd.batch_params = {commands};
        return true;
      }
      case 24: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.locale = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.locale_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.set_locale_params = p;
        return true;
      }
      case 26: {
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2)
            p.function_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2)
            p.instance_id = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 2) {
            // `map<string, Expr>`: the web cannot evaluate an AST, so only the
            // key survives (as a marker the normalizer reports and drops).
            const er = new Reader(sub.bytes());
            let key = '';
            er.each((en, ew) => {
              if (en === 1 && ew === 2) key = textDecoder.decode(er.bytes());
              else return false;
              return true;
            });
            if (key && key !== '__proto__') {
              ((p.args ||= {}) as Record<string, unknown>)[key] = {};
            }
          } else if (n === 4 && w === 2) p.payload = bytesToBase64(sub.bytes());
          else if (n === 5 && w === 2)
            p.payload_type = textDecoder.decode(sub.bytes());
          else return false;
          return true;
        });
        cmd.invoke_host_function_params = p;
        return true;
      }
      case 25: {
        // `PatchEntitiesParams`: repeated `EntityPatch`. An expression
        // (`entity_id_expr`, a field's `value_expr`) is kept as a marker.
        const patches: Array<Record<string, unknown>> = [];
        sub.each((n, w) => {
          if (n !== 1 || w !== 2) return false;
          const pr = new Reader(sub.bytes());
          const patch: Record<string, unknown> = {};
          pr.each((pn, pw) => {
            if (pn === 1 && pw === 0) patch.kind = pr.int();
            else if (pn === 2 && pw === 2)
              patch.entity_type = textDecoder.decode(pr.bytes());
            else if (pn === 3 && pw === 2)
              patch.entity_id = textDecoder.decode(pr.bytes());
            else if (pn === 4 && pw === 2) patch.entity_id_expr = skipExpr(pr);
            else if (pn === 5 && pw === 2) {
              const fr = new Reader(pr.bytes());
              const f: Record<string, unknown> = {};
              fr.each((fn, fw) => {
                if (fn === 1 && fw === 2)
                  f.name = textDecoder.decode(fr.bytes());
                else if (fn === 2 && fw === 2) f.value_expr = skipExpr(fr);
                else return false;
                return true;
              });
              ((patch.fields ||= []) as Array<Record<string, unknown>>).push(f);
            } else if (pn === 6 && pw === 2)
              ((patch.remove_fields ||= []) as string[]).push(
                textDecoder.decode(pr.bytes()),
              );
            else if (pn === 7 && pw === 2)
              patch.rollback_id = textDecoder.decode(pr.bytes());
            else return false;
            return true;
          });
          patches.push(patch);
          return true;
        });
        cmd.patch_entities_params = {patches};
        return true;
      }
      case 30: {
        // `SetTimerParams`.
        const p: Record<string, unknown> = {
          commands: [] as Array<Record<string, unknown>>,
        };
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.timer_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.timer_id_expr = skipExpr(sub);
          else if (n === 3 && w === 0)
            p.interval_ms = Number(BigInt.asIntN(32, sub.varint()));
          else if (n === 4 && w === 2) p.interval_ms_expr = skipExpr(sub);
          else if (n === 5 && w === 0) p.repeat = sub.int() !== 0;
          else if (n === 6 && w === 2)
            (p.commands as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else return false;
          return true;
        });
        cmd.set_timer_params = p;
        return true;
      }
      case 31: {
        // `CancelTimerParams`.
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.timer_id = textDecoder.decode(sub.bytes());
          else if (n === 2 && w === 2) p.timer_id_expr = skipExpr(sub);
          else return false;
          return true;
        });
        cmd.cancel_timer_params = p;
        return true;
      }
      case 29: {
        // `ConditionalParams`. The condition is an AST the web cannot
        // evaluate: kept as a marker, so the normalizer refuses the whole
        // command rather than run a branch blind.
        const p: Record<string, unknown> = {
          then_commands: [] as Array<Record<string, unknown>>,
          else_commands: [] as Array<Record<string, unknown>>,
        };
        sub.each((n, w) => {
          if (n === 1 && w === 2) p.condition = skipExpr(sub);
          else if (n === 2 && w === 2)
            (p.then_commands as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 3 && w === 2)
            (p.else_commands as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else return false;
          return true;
        });
        cmd.conditional_params = p;
        return true;
      }
      case 28:
        // `once_key`, an expression: marks the command for the
        // fixed-values-only rule (`serverCommandCarriesExpr`).
        cmd.once_key = {};
        return true;
      case 32:
      case 33:
        // `for_each_params` / `let_params` bind expressions, so the command is
        // refused whole; only their presence matters.
        cmd[no === 32 ? 'for_each_params' : 'let_params'] = {};
        return true;
      case 34: {
        // `AuthParams`.
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0) p.op = sub.int();
          else if (n === 2 && w === 2)
            p.account_id = textDecoder.decode(sub.bytes());
          else if (n === 3 && w === 2) p.account_id_expr = skipExpr(sub);
          else if (n === 4 && w === 2)
            p.login_hint = textDecoder.decode(sub.bytes());
          else if (n === 5 && w === 2)
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else if (n === 6 && w === 2)
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          else return false;
          return true;
        });
        cmd.auth_params = p;
        return true;
      }
      case 35: {
        // `NotificationsParams`.
        const p: Record<string, unknown> = {};
        sub.each((n, w) => {
          if (n === 1 && w === 0) {
            p.op = sub.int();
          } else if (n === 2 && w === 2) {
            ((p.on_success ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          } else if (n === 3 && w === 2) {
            ((p.on_error ||= []) as Array<Record<string, unknown>>).push(
              decodeCommand(sub.bytes()),
            );
          } else {
            return false;
          }
          return true;
        });
        cmd.notifications_params = p;
        return true;
      }
      default:
        // Skipped, not silently: a command missing its params does nothing.
        console.warn(
          `[Aether gRPC] Command field ${no} is not decoded on the web; the command may not run.`,
        );
        return true;
    }
  });
  return cmd;
}

function decodeCommandList(buf: Uint8Array): {
  commands: Array<Record<string, unknown>>;
} {
  const commands: Array<Record<string, unknown>> = [];
  const r = new Reader(buf);
  r.each((no, wire) => {
    if (no === 1 && wire === 2) {
      commands.push(decodeCommand(r.bytes()));
      return true;
    }
    return false;
  });
  return {commands};
}

/**
 * A `StateDelta` in the shape `applyStateDelta` (plugins/state.ts) takes:
 * `{operations: [{op: 'replace' | ..., state_path, value, ...}]}`.
 */
export function decodeStateDelta(buf: Uint8Array): {
  operations: Array<Record<string, unknown>>;
} {
  const operations: Array<Record<string, unknown>> = [];
  const r = new Reader(buf);
  r.each((no, wire) => {
    if (no !== 3 || wire !== 2) return false;
    const op: Record<string, unknown> = {op: 'replace'};
    const or = new Reader(r.bytes());
    or.each((n, w) => {
      if (n === 1 && w === 0) op.op = PATCH_OPS[or.int()] || 'replace';
      else if (n === 13 && w === 0) op.version = Number(or.varint());
      else if (w !== 2) return false;
      else if (OP_STRING_FIELDS[n])
        op[OP_STRING_FIELDS[n]] = textDecoder.decode(or.bytes());
      else if (n === 3) op.value = decodeLiteralValue(or.bytes());
      else if (n === 11)
        decodeMapEntry(
          or.bytes(),
          (op.entity_properties ||= {}) as Record<string, unknown>,
        );
      else if (n === 12)
        ((op.entity_ids ||= []) as string[]).push(
          textDecoder.decode(or.bytes()),
        );
      else if (n === 18) op.commands = decodeCommandList(or.bytes());
      else return false;
      return true;
    });
    operations.push(op);
    return true;
  });
  return {operations};
}

export interface DecodedActionResponse {
  stateDelta?: {operations: Array<Record<string, unknown>>};
  /** `ActionResponse.result`; absent when the server left it unset. */
  result?: unknown;
  hasResult: boolean;
  entities?: {operations: Array<Record<string, unknown>>};
}

/** Decodes `ActionResponse {state_delta=1, result=2, entities=3}`. */
export function decodeActionResponse(buf: Uint8Array): DecodedActionResponse {
  const out: DecodedActionResponse = {hasResult: false};
  const r = new Reader(buf);
  r.each((no, wire) => {
    if (wire !== 2) return false;
    if (no === 1) out.stateDelta = decodeStateDelta(r.bytes());
    else if (no === 2) {
      out.result = decodeLiteralValue(r.bytes());
      out.hasResult = true;
    } else if (no === 3) out.entities = decodeStateDelta(r.bytes());
    else return false;
    return true;
  });
  return out;
}

/** Decodes a `grpc-message` value: UTF-8 with `%XX` escapes. */
export function percentDecode(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch (_) {
    return raw;
  }
}

/** HTTP status -> gRPC code for a response without `grpc-status`. */
export function httpStatusToGrpc(status: number): number {
  if (status === 401) return GRPC_UNAUTHENTICATED;
  if (status === 403) return GRPC_PERMISSION_DENIED;
  if (status === 404) return GRPC_UNIMPLEMENTED;
  if (status === 429 || status === 502 || status === 503 || status === 504)
    return GRPC_UNAVAILABLE;
  return GRPC_UNKNOWN;
}

/**
 * Unframes a unary gRPC-Web response and returns its message, or throws the
 * call's `GrpcError`. `header(name)` reads a response header.
 */
export function parseGrpcWebResponse(
  httpStatus: number,
  header: (name: string) => string | null,
  body: Uint8Array,
): Uint8Array {
  let status: number | null = null;
  let message = '';
  const hs = header('grpc-status');
  if (hs !== null && hs !== '') {
    status = Number(hs);
    message = percentDecode(header('grpc-message') || '');
  }
  if (status === null && httpStatus !== 200) {
    throw grpcError(httpStatusToGrpc(httpStatus), `HTTP error ${httpStatus}`);
  }
  let data: Uint8Array | null = null;
  let sawTrailers = false;
  let trailerStatus: number | null = null;
  let trailerMessage = '';
  let pos = 0;
  while (pos < body.length) {
    if (body.length - pos < 5)
      throw grpcError(GRPC_INTERNAL, 'truncated gRPC frame header');
    const flags = body[pos];
    const len = new DataView(
      body.buffer,
      body.byteOffset + pos + 1,
      4,
    ).getUint32(0);
    const end = pos + 5 + len;
    if (end > body.length)
      throw grpcError(GRPC_INTERNAL, 'truncated gRPC frame');
    const payload = body.subarray(pos + 5, end);
    pos = end;
    if (flags & FLAG_TRAILERS) {
      sawTrailers = true;
      for (const line of textDecoder.decode(payload).split(/\r?\n/)) {
        const i = line.indexOf(':');
        if (i < 0) continue;
        const name = line.slice(0, i).trim().toLowerCase();
        const value = line.slice(i + 1).trim();
        if (name === 'grpc-status') trailerStatus = Number(value);
        else if (name === 'grpc-message') trailerMessage = percentDecode(value);
      }
      continue;
    }
    if (flags & FLAG_COMPRESSED)
      throw grpcError(
        GRPC_INTERNAL,
        'compressed gRPC messages are not supported',
      );
    if (sawTrailers)
      throw grpcError(GRPC_INTERNAL, 'gRPC data frame after the trailers');
    if (data)
      throw grpcError(
        GRPC_INTERNAL,
        'unary gRPC response carries more than one message',
      );
    data = payload;
  }
  if (status === null) {
    status = trailerStatus;
    message = trailerMessage;
  }
  if (status === null || Number.isNaN(status)) {
    throw grpcError(GRPC_UNKNOWN, 'gRPC response carried no grpc-status');
  }
  if (status !== 0) throw grpcError(status, message);
  if (!data) throw grpcError(GRPC_INTERNAL, 'gRPC response carried no message');
  return data;
}

// ---------------------------------------------------------------------------
// Execution
// ---------------------------------------------------------------------------

export interface GrpcActionRequest {
  /** The action's logical URL (`FormData.action`). */
  url: string;
  /** `/package.Service/Method`; empty for `DEFAULT_GRPC_PATH`. */
  grpcPath?: string;
  /** Origin the method is served from; empty for the page's own origin. */
  endpointOrigin?: string;
  /** Per-call deadline; 0 or absent for none. */
  timeoutMs?: number;
  params?: Record<string, unknown>;
  rollbackId?: string;
  /** `ServerActionParams.auth`: the credentials the action asks for (§22). */
  endpointAuth?: number;
}

/**
 * Sends one server action over gRPC-Web, applies the response's
 * `state_delta` and `entities`, and resolves to `ActionResponse.result`
 * (`undefined` when unset). Rejects with a `GrpcError`.
 */
export async function executeGrpcAction(
  req: GrpcActionRequest,
): Promise<unknown> {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const grpcPath = req.grpcPath || DEFAULT_GRPC_PATH;
  if (!grpcPath.startsWith('/')) {
    throw grpcError(
      GRPC_INTERNAL,
      `[Aether RPC] Action '${req.url}' has an invalid gRPC method '${grpcPath}'.`,
    );
  }
  const target = (req.endpointOrigin || '').replace(/\/+$/, '') + grpcPath;
  const trusted =
    typeof win?.Aether?.isCurrentRouteTrusted === 'function'
      ? win.Aether.isCurrentRouteTrusted()
      : false;
  // As on Android and iOS: the action URL and the method must both be
  // allowlisted, so configuring an endpoint as gRPC cannot widen what an
  // untrusted route may call.
  if (!trusted && !(isRpcAllowed(req.url) && isRpcAllowed(grpcPath))) {
    throw grpcError(
      GRPC_PERMISSION_DENIED,
      `[Aether Security] Network request to '${req.url}' (${grpcPath}) blocked. Untrusted routes may only dispatch allowlisted RPC endpoints.`,
    );
  }
  const headers: Record<string, string> = {
    'Content-Type': CONTENT_TYPE,
    'Accept': CONTENT_TYPE,
    'X-Grpc-Web': '1',
    'X-Aether-Platform': 'web',
  };
  if (req.rollbackId) headers['X-Aether-Rollback-Id'] = req.rollbackId;
  const timeoutMs = req.timeoutMs && req.timeoutMs > 0 ? req.timeoutMs : 0;
  if (timeoutMs) headers['grpc-timeout'] = `${Math.ceil(timeoutMs)}m`;
  const controller =
    typeof AbortController === 'function' ? new AbortController() : null;
  let timedOut = false;
  const timer =
    timeoutMs && controller
      ? setTimeout(() => {
          timedOut = true;
          controller.abort();
        }, timeoutMs)
      : null;
  let res: Response;
  let body: Uint8Array;
  try {
    const fetchFn = win?.Aether?.fetch || fetch;
    const opts: any = {
      method: 'POST',
      headers,
      body: frame(encodeFormData(req.url, req.params, req.rollbackId || '')),
      enableOfflineFallback: false,
      // The user's credentials where the page's policy allows (§22). A
      // trailers-only `UNAUTHENTICATED` is not a 401 and is not retried.
      aetherAuth: {
        kind: 'server_action',
        endpointAuth: req.endpointAuth ?? 0,
        trusted,
      },
    };
    if (controller) opts.signal = controller.signal;
    if (!trusted) opts.credentials = 'omit';
    res = await fetchFn(target, opts);
    body = new Uint8Array(await res.arrayBuffer());
  } catch (e: any) {
    if (timedOut)
      throw grpcError(GRPC_DEADLINE_EXCEEDED, 'gRPC deadline exceeded');
    throw grpcError(
      GRPC_UNAVAILABLE,
      String(e?.message || e || 'network error'),
      true,
    );
  } finally {
    if (timer) clearTimeout(timer);
  }
  const message = parseGrpcWebResponse(
    res.status,
    (n) => res.headers?.get?.(n) ?? null,
    body,
  );
  let decoded: DecodedActionResponse;
  try {
    decoded = decodeActionResponse(message);
  } catch (e: any) {
    throw grpcError(
      GRPC_INTERNAL,
      `malformed ActionResponse: ${e?.message || e}`,
    );
  }
  const respOpts = {source: StateWriteSource.ServerResponse};
  if (decoded.stateDelta?.operations.length)
    applyStateDeltaViaStatePlugin(decoded.stateDelta, respOpts);
  if (decoded.entities?.operations.length)
    applyStateDeltaViaStatePlugin(decoded.entities, respOpts);
  return decoded.hasResult ? decoded.result : undefined;
}

(function register() {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win) return;
  const api = {executeGrpcAction};
  win.AetherPlugins = win.AetherPlugins || {};
  win.AetherPlugins.grpc = api;
  win.Aether = win.Aether || {};
  win.Aether.executeGrpcAction = executeGrpcAction;
})();
