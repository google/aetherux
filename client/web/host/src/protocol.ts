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

/** Wire protocol version for `<aether-host>` ↔ guest bridge messages. */
export const AETHER_HOST_PROTOCOL_VERSION = 1;

/** Caps aligned with `client/web/runtime/src/plugins/sandbox.ts` and `host_events.ts`. */
export const MAX_HOST_FN_ID_BYTES = 256;
export const MAX_HOST_RPC_ID_LEN = 128;
export const MAX_HOST_VALUE_BYTES = 256 * 1024;
export const MAX_HOST_ARG_NODES = 8192;
export const MAX_HOST_VALUE_DEPTH = 16;
export const MAX_HOST_ERROR_CHARS = 4096;
export const MAX_IN_FLIGHT_HOST_CALLS = 32;
export const MAX_EVENT_TYPE_BYTES = 256;
export const DEFAULT_HANDSHAKE_TIMEOUT_MS = 10_000;

export type AetherHostTrust = 'untrusted' | 'trusted';
export type AetherHostStatus = 'idle' | 'loading' | 'ready' | 'error';

export type AetherHostErrorCode =
  | 'INVALID_URL'
  | 'INVALID_DATA'
  | 'TRUST_CONFLICT'
  | 'TIMEOUT'
  | 'GUEST_ERROR'
  | 'PROTOCOL_ERROR';

export interface AetherHostCallContext {
  readonly route: string;
  readonly trust: AetherHostTrust;
}

export type AetherHostFunction = (
  args: unknown,
  ctx: AetherHostCallContext,
) => unknown | Promise<unknown>;

export interface AetherHostEventMap {
  'aether-ready': CustomEvent<{
    readonly route: string;
    readonly width: number;
    readonly height: number;
  }>;
  'aether-resize': CustomEvent<{
    readonly width: number;
    readonly height: number;
  }>;
  'aether-complete': CustomEvent<{
    readonly result: unknown;
  }>;
  'aether-event': CustomEvent<{
    readonly type: string;
    readonly payload: unknown;
  }>;
  'aether-error': CustomEvent<{
    readonly code: AetherHostErrorCode;
    readonly message: string;
    readonly retryable: boolean;
  }>;
}

export type HostToGuestMessage =
  | {
      type: 'ae-host:init';
      version: typeof AETHER_HOST_PROTOCOL_VERSION;
      data: Record<string, unknown>;
      trust: AetherHostTrust;
    }
  | {type: 'ae-host:data'; data: Record<string, unknown>}
  | {type: 'ae-host:host-result'; id: string; ok: true; value: unknown}
  | {type: 'ae-host:host-result'; id: string; ok: false; error: string}
  | {type: 'ae-host:host-event'; eventType: string; payload: unknown};

export type GuestToHostMessage =
  | {type: 'ae-host:guest-ready'; version: typeof AETHER_HOST_PROTOCOL_VERSION}
  | {type: 'ae-host:ready'; width: number; height: number}
  | {type: 'ae-host:resize'; width: number; height: number}
  | {type: 'ae-host:host-call'; id: string; fn: string; args: unknown}
  | {type: 'ae-host:complete'; result: unknown}
  | {type: 'ae-host:event'; eventType: string; payload: unknown}
  | {type: 'ae-host:error'; code?: string; message: string};

const encoder = typeof TextEncoder !== 'undefined' ? new TextEncoder() : null;
const hasOwn = Object.prototype.hasOwnProperty;
const FORBIDDEN_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

export function utf8ByteLength(s: string): number {
  return encoder ? encoder.encode(s).byteLength : s.length * 3;
}

export function truncateError(message: string): string {
  return message.length > MAX_HOST_ERROR_CHARS
    ? message.slice(0, MAX_HOST_ERROR_CHARS)
    : message;
}

interface Budget {
  nodes: number;
  bytes: number;
}

/**
 * Clones a plain JSON-compatible value while enforcing node count, byte size,
 * nesting depth, and stripping prototype-pollution keys. Returns `undefined`
 * on non-plain values (cycles, `BigInt`, `RegExp`, functions, symbols, `Date`,
 * `Map`, `Set`) or budget overflow.
 */
export function cloneBoundedJson(
  value: unknown,
  maxBytes = MAX_HOST_VALUE_BYTES,
): {ok: true; value: unknown} | {ok: false; reason: string} {
  const budget: Budget = {nodes: MAX_HOST_ARG_NODES, bytes: maxBytes};
  const seen = new WeakSet<object>();

  const walk = (v: unknown, depth: number): unknown => {
    if (depth > MAX_HOST_VALUE_DEPTH) throw new Error('value exceeds max depth');
    if (--budget.nodes < 0) throw new Error('value exceeds max node count');
    if (v === null || v === undefined) {
      budget.bytes -= 4;
      if (budget.bytes < 0) throw new Error('value exceeds max byte size');
      return null;
    }
    const t = typeof v;
    if (t === 'boolean') {
      budget.bytes -= v ? 4 : 5;
      if (budget.bytes < 0) throw new Error('value exceeds max byte size');
      return v;
    }
    if (t === 'number') {
      if (!Number.isFinite(v)) return null;
      budget.bytes -= String(v).length;
      if (budget.bytes < 0) throw new Error('value exceeds max byte size');
      return v;
    }
    if (t === 'string') {
      budget.bytes -= utf8ByteLength(v as string) + 2;
      if (budget.bytes < 0) throw new Error('value exceeds max byte size');
      return v;
    }
    if (t !== 'object') {
      throw new Error(`unsupported value type: ${t}`);
    }
    const obj = v as object;
    if (seen.has(obj)) throw new Error('cyclic value is not allowed');
    seen.add(obj);
    try {
      if (Array.isArray(obj)) {
        budget.bytes -= 2;
        if (budget.bytes < 0) throw new Error('value exceeds max byte size');
        const out = new Array<unknown>(obj.length);
        for (let i = 0; i < obj.length; i++) {
          out[i] = walk(obj[i], depth + 1);
        }
        return out;
      }
      const proto = Object.getPrototypeOf(obj);
      if (proto !== Object.prototype && proto !== null) {
        throw new Error('only plain objects are allowed');
      }
      budget.bytes -= 2;
      if (budget.bytes < 0) throw new Error('value exceeds max byte size');
      const out: Record<string, unknown> = {};
      for (const key of Object.keys(obj)) {
        if (FORBIDDEN_KEYS.has(key)) continue;
        if (!hasOwn.call(obj, key)) continue;
        budget.bytes -= utf8ByteLength(key) + 4;
        if (budget.bytes < 0) throw new Error('value exceeds max byte size');
        out[key] = walk((obj as Record<string, unknown>)[key], depth + 1);
      }
      return out;
    } finally {
      seen.delete(obj);
    }
  };

  try {
    return {ok: true, value: walk(value, 0)};
  } catch (err) {
    return {ok: false, reason: err instanceof Error ? err.message : String(err)};
  }
}

export function isPlainRecord(value: unknown): value is Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

export function sanitizeDimension(value: unknown): number {
  const n = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(n) || n < 0) return 0;
  return Math.min(Math.ceil(n), 32_768);
}
