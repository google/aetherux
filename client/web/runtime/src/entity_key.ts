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

// client/web/runtime/src/entity_key.ts
// Typed entity identity (STATE_SEMANTICS.md §4), the web twin of core
// `EntityArena::typed_key`: every entity is addressed by an explicit type and
// a bare id, and its record key is `type:id`. No type is ever inferred.

/**
 * The canonical `type:id` record key, or `null` (after logging why) when the
 * type or id is missing, empty, or contains ':'.
 */
export function typedEntityKey(
  entityType: unknown,
  id: unknown,
): string | null {
  const type = typeof entityType === 'string' ? entityType : '';
  const bare =
    typeof id === 'string' ? id : typeof id === 'number' ? String(id) : '';
  let why = '';
  if (!type) why = `entity id "${bare}" has no entity_type`;
  else if (type.includes(':')) why = `entity_type "${type}" contains ':'`;
  else if (!bare) why = `entity of type "${type}" has no id`;
  else if (bare.includes(':')) {
    why = `entity_id "${bare}" contains ':'; send the bare id with entity_type set`;
  }
  if (why) {
    console.error(`🧬 [Aether Entities] Rejected entity op: ${why}`);
    return null;
  }
  return `${type}:${bare}`;
}

/**
 * Splits a canonical `type:id` record key, or returns `null` (after logging)
 * for a key that is not one. Used where a map is keyed by record key, such as
 * a server `entities` payload.
 */
export function splitEntityKey(key: string): [string, string] | null {
  const at = key.indexOf(':');
  if (at <= 0) {
    console.error(
      `🧬 [Aether Entities] Rejected entity key "${key}": expected "type:id"`,
    );
    return null;
  }
  const type = key.slice(0, at);
  const id = key.slice(at + 1);
  return typedEntityKey(type, id) === null ? null : [type, id];
}
