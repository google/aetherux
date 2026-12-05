/**
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

// Platform-free logic of <AetherHost>: how app state crosses to the native
// view and how native events come back. Kept free of React Native imports so
// it is unit-tested without a native runtime.

/** A JSON value an app can put in the surface's state. */
export type AetherStateValue =
  | string
  | number
  | boolean
  | null
  | readonly AetherStateValue[]
  | {readonly [key: string]: AetherStateValue};

/** State keys and values the app writes into the surface. */
export type AetherState = Readonly<Record<string, AetherStateValue | undefined>>;

/**
 * The surface's store holds strings: a string value is written as is and any
 * other value as its JSON text, which is how layouts read structured state.
 */
export function storeValue(value: AetherStateValue): string {
  return typeof value === 'string' ? value : JSON.stringify(value);
}

/**
 * The `state` prop as the JSON text of a string-to-string object, with keys
 * sorted so equal states encode to the same text and don't re-render the
 * native view. Keys whose value is `undefined` are left out. The native view
 * compares the decoded object with what it last wrote and writes only the keys
 * that changed.
 */
export function encodeState(state: AetherState | undefined): string {
  if (!state) {
    return '{}';
  }
  const out: Record<string, string> = {};
  for (const key of Object.keys(state).sort()) {
    const value = state[key];
    if (value !== undefined) {
      out[key] = storeValue(value);
    }
  }
  return JSON.stringify(out);
}

/**
 * The arguments of a host call, from the JSON text the native view sends.
 * Values stay strings: structured arguments arrive as JSON text, as in the
 * native host function APIs. Malformed input decodes to no arguments.
 */
export function decodeArgs(json: string): Record<string, string> {
  try {
    const parsed: unknown = JSON.parse(json);
    if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return {};
    }
    const out: Record<string, string> = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      out[key] = typeof value === 'string' ? value : JSON.stringify(value);
    }
    return out;
  } catch {
    return {};
  }
}

/** Sorted, de-duplicated names, so equal lists don't re-render the native view. */
export function normalizeNames(names: readonly string[] | undefined): string[] {
  if (!names) {
    return [];
  }
  return Array.from(new Set(names.filter((name) => name.length > 0))).sort();
}
