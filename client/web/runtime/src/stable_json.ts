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

// client/web/runtime/src/stable_json.ts
//
// Canonical (sorted-key) JSON serialization for location state, shared by
// `plugins/router_location.ts` and the standalone `sandbox_runner.ts` IIFE.
//
// Traversal is bounded *during* serialization rather than after the fact:
// `seen` is only a path stack, so a shared-reference DAG (not a cycle) is
// re-serialized at every occurrence. Both emitted UTF-16 code units
// (`maxBytes`, default 256 KiB) and cumulative scanned object-key code units
// (`2 * maxBytes`, default 512 KiB, so `undefined`-valued/omitted keys cannot
// cause unbounded scanning or sorting) are charged incrementally. Callers'
// UTF-8 byte-length checks still apply.

export const MAX_LOCATION_STATE_BYTES = 256 * 1024;
export const MAX_SCANNED_KEY_BYTES = 2 * MAX_LOCATION_STATE_BYTES;

interface SerializeBudget {
  readonly maxBytes: number;
  remaining: number;
  scannedKeys: number;
  readonly errorMessage: string;
}

function spendBytes(budget: SerializeBudget, n: number): void {
  budget.remaining -= n;
  if (budget.remaining < 0) {
    throw new RangeError(budget.errorMessage);
  }
}

function spendKeyBytes(budget: SerializeBudget, n: number): void {
  budget.scannedKeys -= n;
  if (budget.scannedKeys < 0) {
    throw new RangeError(budget.errorMessage);
  }
}

function stableSerializeInner(
  val: unknown,
  seen: unknown[],
  budget: SerializeBudget,
): string | undefined {
  if (val === null) {
    spendBytes(budget, 4);
    return 'null';
  }
  const t = typeof val;
  if (t === 'boolean') {
    spendBytes(budget, val ? 4 : 5);
    return val ? 'true' : 'false';
  }
  if (t === 'number') {
    const s = Number.isFinite(val as number) ? String(val) : 'null';
    spendBytes(budget, s.length);
    return s;
  }
  if (t === 'string') {
    // Escaped form is never shorter than the raw string plus quotes.
    const raw = (val as string).length + 2;
    spendBytes(budget, raw);
    const s = JSON.stringify(val);
    spendBytes(budget, s.length - raw);
    return s;
  }
  if (t === 'bigint') {
    throw new TypeError('Do not know how to serialize a BigInt');
  }
  if (t !== 'object') return undefined;
  const obj = val as Record<string, unknown>;
  if (seen.indexOf(val) >= 0) {
    throw new TypeError('Converting circular structure to JSON');
  }
  seen.push(val);
  try {
    if (typeof obj.toJSON === 'function') {
      return stableSerializeInner(
        (obj as {toJSON(): unknown}).toJSON(),
        seen,
        budget,
      );
    }
    if (Array.isArray(val)) {
      spendBytes(budget, 2);
      // Even 1-char elements plus commas require `2 * length - 1` chars.
      if (val.length > 0 && val.length * 2 - 1 > budget.remaining) {
        throw new RangeError(budget.errorMessage);
      }
      const parts: string[] = [];
      for (let i = 0; i < val.length; i++) {
        if (i > 0) spendBytes(budget, 1);
        const s = stableSerializeInner(val[i], seen, budget);
        if (s === undefined) {
          spendBytes(budget, 4);
          parts.push('null');
        } else {
          parts.push(s);
        }
      }
      return '[' + parts.join(',') + ']';
    }
    spendBytes(budget, 2);
    const keys = Object.keys(obj);
    if (keys.length > budget.maxBytes) {
      throw new RangeError(budget.errorMessage);
    }
    // Bound per-object key count (`<= maxBytes`), single-key length, and
    // cumulative scanned key code units (`<= 2 * maxBytes`, including keys
    // whose values serialize to `undefined`) before sorting or escaping.
    for (let i = 0; i < keys.length; i++) {
      const kLen = keys[i].length;
      if (kLen > budget.maxBytes) {
        throw new RangeError(budget.errorMessage);
      }
      spendKeyBytes(budget, kLen || 1);
    }
    keys.sort();
    const parts: string[] = [];
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      const s = stableSerializeInner(obj[k], seen, budget);
      if (s !== undefined) {
        const rawKey = k.length + 2;
        // Pre-check raw key + quotes + `:` + optional `,` before JSON.stringify.
        spendBytes(budget, rawKey + 1 + (parts.length > 0 ? 1 : 0));
        const key = JSON.stringify(k);
        spendBytes(budget, key.length - rawKey);
        parts.push(key + ':' + s);
      }
    }
    return '{' + parts.join(',') + '}';
  } finally {
    seen.pop();
  }
}

export function stableSerialize(
  val: unknown,
  maxBytes: number = MAX_LOCATION_STATE_BYTES,
  errorMessage: string = `Location state exceeds ${maxBytes} bytes`,
): string | undefined {
  return stableSerializeInner(val, [], {
    maxBytes,
    remaining: maxBytes,
    scannedKeys: maxBytes * 2,
    errorMessage,
  });
}
