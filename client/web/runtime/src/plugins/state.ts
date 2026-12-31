import {
  AE,
  gateStateKey,
  isForbiddenStateKey,
  isReadOnlyAuthStateKey,
  isReadOnlyNotificationsStateKey,
  isReservedStateKey,
  StateWriteSource,
} from '../constants';

const isClientStorageKey = (rawKey: string): boolean =>
  /^(?:state\.)?(?:storage|session)(?:\.|$)/.test(rawKey);
import {typedEntityKey} from '../entity_key';
export {
  isReadOnlyAuthStateKey,
  isReadOnlyNotificationsStateKey,
  isReservedStateKey,
};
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

// client/web/runtime/src/plugins/state.ts
// Aether UX Modular State & Reactivity Plugin

// Key policy: `isForbiddenStateKey` (constants.ts) is consulted by every write
// path below. A forbidden key is dropped, never rewritten.

export function isRouteTrusted(route?: string): boolean {
  if (typeof window === 'undefined') return true;
  const win = window as any;
  if (
    typeof win.Aether?.isCurrentRouteTrusted === 'function' &&
    win.Aether.isCurrentRouteTrusted !== isRouteTrusted
  ) {
    return win.Aether.isCurrentRouteTrusted();
  }
  if (
    typeof win.Aether?.isRouteTrusted === 'function' &&
    win.Aether.isRouteTrusted !== isRouteTrusted
  ) {
    return win.Aether.isRouteTrusted(route);
  }
  // No runtime to ask: only an explicit server decision trusts the page.
  return win[AE.ID_SYSTEM]?.is_trusted === true;
}

export function virtualizeSandboxKey(key: string, isTrusted?: boolean): string {
  if (!key) return '';
  const trusted = isTrusted ?? isRouteTrusted();
  if (!trusted && (key.startsWith('storage.') || key.startsWith('session.'))) {
    return 'sandbox.' + key;
  }
  return key;
}

const BATCH_FLUSH_TOKEN = Symbol('batchFlush');

/**
 * Resolves the effective state key for `rawKey` under `STATE_SEMANTICS.md` §5
 * (`StateWriteSource` + route trust), or `null` when the write must be dropped.
 */
export function gatedStateKey(rawKey: string, options?: any): string | null {
  return gateStateKey(rawKey, isRouteTrusted(), options, BATCH_FLUSH_TOKEN);
}

export interface StatePatchOperation {
  op?:
    | 'replace'
    | 'add'
    | 'remove'
    | 'move'
    | 'PATCH_OP_REPLACE'
    | 'PATCH_OP_ADD'
    | 'PATCH_OP_REMOVE'
    | 'PATCH_OP_MOVE'
    /** proto-JSON's numeric `PatchOpType` (0 replace, 1 add, 2 remove, 3 move). */
    | number;
  state_path?: string;
  session_path?: string;
  storage_path?: string;
  /** The bare id part; requires `entity_type`. */
  entity_id?: string;
  /** The entity's type; the record key is `entity_type:entity_id`. */
  entity_type?: string;
  set_id?: string;
  path?: string;
  from_path?: string;
  value?: any;
  raw_value_json?: string;
  entity_properties?: Record<string, any>;
  entity_ids?: string[];
  version?: number;
  rollback_id?: string;
  command_key?: string;
  commands?: any;
}

export interface StateDelta {
  base_version?: string;
  target_version?: string;
  operations?: StatePatchOperation[];
}

/**
 * What `applyStateDelta` accepts besides a bare key -> value map: a canonical
 * `operations` list (STATE_SEMANTICS.md §2) or an envelope carrying one under
 * `stateDelta`. The legacy `{op, targetKey, id, value}` mutation shape is not
 * a delta; the `stateDelta` action translates it to `operations` (actions.ts).
 */
export interface StateDeltaPayload {
  key?: string;
  status?: string;
  stateDelta?: Record<string, unknown>;
  operations?: StatePatchOperation[];
  [key: string]: any;
}

/**
 * Structural equality of JSON-like values (STATE_SEMANTICS.md §1): primitives
 * by `===` (so `1` and `1.0` are one number, but `1` and `'1'` differ), lists
 * element-wise in order, objects by their own enumerable keys regardless of
 * key order.
 */
export function deepEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (
    a === null ||
    b === null ||
    typeof a !== 'object' ||
    typeof b !== 'object'
  ) {
    return false;
  }
  const aList = Array.isArray(a);
  if (aList !== Array.isArray(b)) return false;
  if (aList) {
    const x = a as unknown[];
    const y = b as unknown[];
    if (x.length !== y.length) return false;
    for (let i = 0; i < x.length; i++) {
      if (!deepEqual(x[i], y[i])) return false;
    }
    return true;
  }
  const x = a as Record<string, unknown>;
  const y = b as Record<string, unknown>;
  const xKeys = Object.keys(x);
  if (xKeys.length !== Object.keys(y).length) return false;
  for (const k of xKeys) {
    if (!Object.prototype.hasOwnProperty.call(y, k) || !deepEqual(x[k], y[k]))
      return false;
  }
  return true;
}

function unwrapEntityProperties(
  props: Record<string, any>,
): Record<string, any> {
  const result: Record<string, any> = {};
  for (const [k, v] of Object.entries(props)) {
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      if ('stringValue' in v) {
        result[k] = v.stringValue;
      } else if ('intValue' in v) {
        result[k] = v.intValue;
      } else if ('doubleValue' in v) {
        result[k] = v.doubleValue;
      } else if ('boolValue' in v) {
        result[k] = v.boolValue;
      } else {
        result[k] = v;
      }
    } else {
      result[k] = v;
    }
  }
  return result;
}

export function purgeSandboxState(
  liveStateTarget?: Record<string, any>,
  includeStorage = false,
): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const liveState =
    liveStateTarget ?? win?.Aether?._liveState ?? win?.Aether?.state;
  if (!liveState) return;

  for (const k of Object.keys(liveState)) {
    if (
      k.startsWith('sandbox.') ||
      (includeStorage && isClientStorageKey(k))
    ) {
      delete liveState[k];
    }
  }
}

/**
 * Unified State Delta Engine: Single canonical entry point for applying state
 * deltas across WebLayoutResponses, RPC endpoints, and local client mutations.
 */
export function applyStateDelta(
  delta: StateDeltaPayload | StateDelta | Record<string, unknown>,
  options?: any,
): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || !delta) return;

  const liveState =
    options?.liveState ?? win.Aether?._liveState ?? win.Aether?.state ?? {};

  // 1. Canonical StateDelta operations list (RFC 6902 / 5-Target Scope Engine)
  if (
    typeof delta === 'object' &&
    delta !== null &&
    'operations' in delta &&
    Array.isArray((delta as StateDelta).operations)
  ) {
    const ops = (delta as StateDelta).operations!;
    const stateUpdates: Record<string, unknown> = {};
    const affectedSetIds = new Set<string>();
    // A caller may only narrow trust (the public `Aether.applyStateDelta`
    // forwards its options), never widen it past the current route's.
    const trusted = isRouteTrusted() && options?.isTrusted !== false;
    const source: StateWriteSource =
      options?.source ?? StateWriteSource.LayoutCommand;
    const untrustedResponse =
      !trusted && source === StateWriteSource.ServerResponse;
    if ('targetKey' in delta || 'op' in delta) {
      // The legacy `{op, targetKey, id, value}` mutation keys are not part of
      // a delta and are ignored; flag them so payloads drop them.
      console.error(
        '[Aether State] applyStateDelta ignores the legacy top-level op/targetKey/id/value keys; ' +
          'express the change as `operations`.',
      );
    }

    for (const opItem of ops) {
      // proto-JSON may spell `PatchOpType` as its number.
      const verb =
        typeof opItem.op === 'number'
          ? (['replace', 'add', 'remove', 'move'][opItem.op] ?? 'replace')
          : String(opItem.op || 'replace').toLowerCase();

      // Target Scope 0: Command Table (`command_key`)
      const commandKey = opItem.command_key ?? (opItem as any).commandKey;
      if (commandKey) {
        if (!trusted) {
          console.warn(
            `[Aether State] command_key '${commandKey}' rejected on untrusted route.`,
          );
          continue;
        }
        const actionsPlugin = win.AetherPlugins?.actions ?? win.Aether;
        const isRemove = verb === 'remove' || verb === 'patch_op_remove';
        const apply = isRemove
          ? actionsPlugin?.removeCommandTableEntry
          : actionsPlugin?.setCommandTableEntry;
        if (typeof apply !== 'function') {
          console.warn(
            `[Aether State] command_key '${commandKey}' dropped: the actions plugin is not loaded.`,
          );
          continue;
        }
        if (isRemove) {
          apply(String(commandKey));
        } else {
          apply(String(commandKey), opItem.commands);
        }
        continue;
      }

      // Target Scope 1 & 2: Global Entity Arena & EntitySet. An entity is
      // addressed by its explicit (entity_type, entity_id); an op missing
      // either is rejected, never given an inferred type. Untrusted routes
      // never read or write the host's entity store.
      if (opItem.entity_id || opItem.entity_type) {
        if (!trusted) {
          console.warn(
            '[Aether State] entity operation dropped on untrusted route.',
          );
          continue;
        }
        const entityKey = typedEntityKey(opItem.entity_type, opItem.entity_id);
        if (entityKey === null) continue;
        const store = win.AetherPlugins?.entities?.normalizedEntityStore;
        if (store) {
          if (opItem.entity_properties) {
            const cleanProps = unwrapEntityProperties(opItem.entity_properties);
            store.setEntity(opItem.entity_type, opItem.entity_id, cleanProps);
          } else {
            store.patchEntity(entityKey, opItem);
          }
        }
        if (opItem.set_id) affectedSetIds.add(opItem.set_id);
        continue;
      }

      if (opItem.set_id) {
        if (!trusted) {
          console.warn(
            '[Aether State] set_id operation dropped on untrusted route.',
          );
          continue;
        }
        if (win.AetherPlugins?.entities?.normalizedEntityStore) {
          win.AetherPlugins.entities.normalizedEntityStore.patchSet(
            opItem.set_id,
            opItem,
          );
        }
        affectedSetIds.add(opItem.set_id);
        continue;
      }

      // Target Scope 3: Session RAM
      if (opItem.session_path) {
        const sessionKey = opItem.session_path.replace(/^\/+/, '');
        if (isForbiddenStateKey(sessionKey) || untrustedResponse) continue;
        if (!trusted) {
          const targetKey = `sandbox.session.${sessionKey}`;
          liveState[targetKey] = opItem.value;
          stateUpdates[targetKey] = opItem.value;
        } else {
          if (win.AetherSession) {
            win.AetherSession[sessionKey] = opItem.value;
          }
        }
        continue;
      }

      // Target Scope 4: Storage Persistent
      if (opItem.storage_path) {
        const storageKey = opItem.storage_path.replace(/^\/+/, '');
        if (isForbiddenStateKey(storageKey) || untrustedResponse) continue;
        if (!trusted) {
          const targetKey = `sandbox.storage.${storageKey}`;
          liveState[targetKey] = opItem.value;
          stateUpdates[targetKey] = opItem.value;
        } else {
          win.AetherPlugins?.storage?.keyValueStorageAdapter?.setItem?.(
            storageKey,
            opItem.value,
          );
        }
        continue;
      }

      // Target Scope 5: Local Screen State (STATE_SEMANTICS.md §2)
      const targetPath = opItem.state_path || opItem.path;
      if (targetPath) {
        const rawKey = gatedStateKey(targetPath.replace(/^\/+/, ''), options);
        if (!rawKey) {
          continue;
        }
        // Later operations in one delta build on earlier ones.
        const current = Object.prototype.hasOwnProperty.call(
          stateUpdates,
          rawKey,
        )
          ? stateUpdates[rawKey]
          : liveState[rawKey];
        if (verb === 'add' || verb === 'patch_op_add') {
          // A missing or non-list target is treated as []; a list value is
          // concatenated, any other value pushed as one item.
          const next = Array.isArray(current) ? [...current] : [];
          if (opItem.entity_ids) {
            next.push(...opItem.entity_ids);
          } else if (Array.isArray(opItem.value)) {
            next.push(...opItem.value);
          } else if (opItem.value !== undefined) {
            next.push(opItem.value);
          }
          stateUpdates[rawKey] = next;
        } else if (verb === 'remove' || verb === 'patch_op_remove') {
          if (Array.isArray(current) && opItem.value !== undefined) {
            const removeVal = opItem.value;
            stateUpdates[rawKey] = current.filter(
              (x: unknown) => !deepEqual(x, removeVal),
            );
          } else {
            // Deleting the key: `undefined` is how applyStateUpdateImmediate
            // spells a deletion, so bindings and watchers still hear of it.
            stateUpdates[rawKey] = undefined;
          }
        } else if (verb === 'append_text' || verb === 'patch_op_append_text') {
          const chunk = opItem.value == null ? '' : String(opItem.value);
          if (chunk.length > 0) {
            stateUpdates[rawKey] =
              (current == null ? '' : String(current)) + chunk;
          }
        } else {
          stateUpdates[rawKey] = opItem.value;
        }
      }
    }

    if (trusted && (delta as any).key) {
      affectedSetIds.add((delta as any).key);
    }

    if (trusted && win.AetherPlugins?.entities?.normalizedEntityStore) {
      for (const setId of affectedSetIds) {
        const cleanSetId = setId.replace(/^(?:state|entity_sets)\./, '');
        const hydrated =
          win.AetherPlugins.entities.normalizedEntityStore.getHydratedSetItems(
            cleanSetId,
          );
        if (hydrated) {
          stateUpdates[`entity_sets.${cleanSetId}`] = hydrated;
          stateUpdates[cleanSetId] = hydrated;
        }
      }
    }

    if (Object.keys(stateUpdates).length > 0) {
      applyStateUpdateImmediate(stateUpdates, options);
    }
    return;
  }

  // 1. Nested stateDelta object wrapper (e.g. WebLayoutResponse / RPC envelope)
  if (
    typeof delta === 'object' &&
    delta !== null &&
    'stateDelta' in delta &&
    typeof (delta as any).stateDelta === 'object' &&
    (delta as any).stateDelta !== null
  ) {
    applyStateDelta(
      (delta as any).stateDelta as Record<string, unknown>,
      options,
    );
    return;
  }

  // 3. Standard key-value state delta map
  applyStateUpdateImmediate(delta as Record<string, unknown>, options);
}

/**
 * Whether `key` belongs to the client rather than to the route on screen, so a
 * route's state replacing the live state ({@link replaceRouteState}) keeps it:
 * persisted `storage.*` / `session.*`, the environment `sys` / `sys.*` (but not
 * `sys.experiments.*`, which the server sends with each route), `sandbox.*`
 * (purged separately when leaving an untrusted route) and the renderer's own
 * `_aether*` bookkeeping. Mirrors the core's `is_client_owned_state_key`.
 */
export function isClientOwnedStateKey(key: string): boolean {
  return (
    key.startsWith('storage.') ||
    key.startsWith('session.') ||
    key.startsWith('sandbox.') ||
    key.startsWith('_aether') ||
    ((key === 'sys' || key.startsWith('sys.')) &&
      !key.startsWith('sys.experiments.'))
  );
}

function routeStateObject(state: unknown): Record<string, unknown> {
  let parsed = state;
  if (typeof parsed === 'string') {
    try {
      parsed = JSON.parse(parsed);
    } catch {
      return {};
    }
  }
  return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
    ? (parsed as Record<string, unknown>)
    : {};
}

/**
 * The live route-scoped keys that `routeState` (a route's full state, as the
 * page carries it in `__AE_STATE__`) does not have: what replacing the live
 * state with it removes. Client-owned keys are never stale.
 */
export function staleRouteStateKeys(
  routeState: unknown,
  options?: any,
): string[] {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const liveState =
    options?.liveState ?? win?.Aether?._liveState ?? win?.Aether?.state ?? {};
  const next = routeStateObject(routeState);
  const trusted = isRouteTrusted();
  return Object.keys(liveState).filter(
    (k) =>
      (!isClientOwnedStateKey(k) || (!trusted && isClientStorageKey(k))) &&
      !Object.prototype.hasOwnProperty.call(next, k),
  );
}

/**
 * Replaces the live route state with `routeState`, a route's full state: every
 * key it carries is written, and every route-scoped key it does not carry is
 * deleted (bindings and watchers hear of it), so nothing from an earlier route
 * or an earlier visit survives. Unlike {@link applyStateDelta} with a bare
 * map, which only writes the keys it is given.
 */
export function replaceRouteState(routeState: unknown, options?: any): void {
  const next = routeStateObject(routeState);
  const updates: Record<string, unknown> = {};
  for (const k of staleRouteStateKeys(next, options)) updates[k] = undefined;
  Object.assign(updates, next);
  if (Object.keys(updates).length > 0) {
    applyStateUpdateImmediate(updates, {
      ...(options ?? {}),
      allowExperiments: true,
    });
  }
}

/**
 * RFC 6902 JSON Patch application delegate for SSE, WebSockets, and state streams.
 */
export function applyJsonPatch(patch: any[] | any, options?: any): void {
  if (Array.isArray(patch)) {
    applyStateDelta({operations: patch}, options);
  } else if (patch && typeof patch === 'object') {
    applyStateDelta(patch, options);
  }
}

let isBatching = false;
let batchedStateDelta: Record<string, unknown> = {};

export function beginBatch(): void {
  isBatching = true;
}

export function commitBatch(): void {
  isBatching = false;
  if (Object.keys(batchedStateDelta).length > 0) {
    const delta = batchedStateDelta;
    batchedStateDelta = {};
    applyStateUpdateImmediate(delta, {_bt: BATCH_FLUSH_TOKEN});
  }
}

export function applyStateUpdateImmediate(
  stateDelta: Record<string, unknown>,
  options?: any,
): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const liveStateRef =
    options?.liveState ?? win?.Aether?._liveState ?? win?.Aether?.state;
  if (stateDelta === liveStateRef) {
    options = {...options, _sh: true};
  }
  // Unwrap any state proxies before batching, storing into `liveState`, or
  // forwarding to bindings/listeners, so proxies can never accumulate inside
  // state values.
  let cleanDelta: Record<string, unknown> | null = null;
  for (const [k, v] of Object.entries(stateDelta)) {
    const u = unwrapStateValue(v);
    if (u !== v) {
      if (cleanDelta === null) cleanDelta = {...stateDelta};
      cleanDelta[k] = u;
    }
  }
  if (cleanDelta !== null) {
    stateDelta = cleanDelta;
  }

  if (isBatching) {
    for (const [rawKey, value] of Object.entries(stateDelta)) {
      const key = gatedStateKey(rawKey, options);
      if (!key) continue;
      batchedStateDelta[key] = value;
    }
    return;
  }
  if (!win) return;

  const liveState = liveStateRef ?? {};
  const slotRegistry = options?.slotRegistry ?? win.Aether?._slotRegistry;

  // An `undefined` value deletes the key (a `remove` op, or `delete
  // state.x`); everything below still runs for it, so bindings, watchers and
  // listeners observe the removal like any other write.
  const put = (k: string, v: unknown): void => {
    if (v === undefined) {
      delete liveState[k];
    } else {
      liveState[k] = v;
    }
  };

  const appliedDelta: Record<string, unknown> = {};
  for (const [rawKey, value] of Object.entries(stateDelta)) {
    const key = gatedStateKey(rawKey, options);
    if (!key) {
      continue;
    }
    const stripped = rawKey.startsWith('state.') ? rawKey.slice(6) : rawKey;
    appliedDelta[key === stripped ? rawKey : key] = value;
    const wasList = Array.isArray(liveState[key]);

    if (key.startsWith('sys.')) {
      put(key, value);
      if (key === stripped && key !== rawKey) {
        put(rawKey, value);
      }
      const sysProp = key.slice(4);
      if (win.Aether?.sys && sysProp) {
        win.Aether.sys[sysProp] = value;
        if (sysProp.startsWith('auth.')) {
          const authProp = sysProp.slice(5);
          if (!win.Aether.sys.auth || typeof win.Aether.sys.auth !== 'object') {
            win.Aether.sys.auth = {};
          }
          win.Aether.sys.auth[authProp] = value;
        } else if (sysProp.startsWith('notifications.')) {
          const notifProp = sysProp.slice(14);
          if (
            !win.Aether.sys.notifications ||
            typeof win.Aether.sys.notifications !== 'object'
          ) {
            win.Aether.sys.notifications = {};
          }
          win.Aether.sys.notifications[notifProp] = value;
        }
      }
      if (
        !liveState.__isProxy &&
        liveState.sys &&
        typeof liveState.sys === 'object' &&
        !liveState.sys.__isProxy &&
        sysProp
      ) {
        liveState.sys[sysProp] = value;
        if (sysProp.startsWith('auth.')) {
          const authProp = sysProp.slice(5);
          if (
            !liveState.sys.auth ||
            typeof liveState.sys.auth !== 'object' ||
            liveState.sys.auth.__isProxy
          ) {
            liveState.sys.auth = {...(liveState.sys.auth ?? {})};
          }
          liveState.sys.auth[authProp] = value;
        } else if (sysProp.startsWith('notifications.')) {
          const notifProp = sysProp.slice(14);
          if (
            !liveState.sys.notifications ||
            typeof liveState.sys.notifications !== 'object' ||
            liveState.sys.notifications.__isProxy
          ) {
            liveState.sys.notifications = {
              ...(liveState.sys.notifications ?? {}),
            };
          }
          liveState.sys.notifications[notifProp] = value;
        }
      }
      if (key === AE.KEY_SYS_THEME) {
        win.Aether?._applyTheme?.(String(value));
      } else if (key === AE.KEY_SYS_OS) {
        win.Aether?._applyOs?.(String(value));
      }
    } else {
      put(key, value);
      if (key === stripped && key !== rawKey) put(rawKey, value);
      if (key.startsWith('storage.')) {
          try {
            const st: Storage | null =
              win.Aether?._localStorage ??
              (typeof localStorage !== 'undefined' ? localStorage : null);
            if (st) {
              if (value === undefined || value === null) {
                st.removeItem(key);
              } else {
                st.setItem(key, JSON.stringify(value));
              }
            }
          } catch (_) {}
        } else if (key.startsWith('session.')) {
          try {
            const st: Storage | null =
              win.Aether?._sessionStorage ??
              (typeof sessionStorage !== 'undefined' ? sessionStorage : null);
            if (st) {
              if (value === undefined || value === null) {
                st.removeItem(key);
              } else {
                st.setItem(key, JSON.stringify(value));
              }
            }
          } catch (_) {}
        }
      }

    // Array range updating (e.g. storage.recentApps or state.items repeater).
    // A deleted list renders as an empty one.
    if (Array.isArray(value) || (value === undefined && wasList)) {
      win.AetherPlugins?.range_patching?.updateArrayRange?.(
        key === stripped ? rawKey : key,
        Array.isArray(value) ? value : [],
        win.Aether?.init,
      );
    }
    // Notify filter queries and external repeater-row dependencies for BOTH
    // scalar and array updates (e.g. `selectedThreadIds.includes(thread.id)`),
    // so rows re-bind without needing to clone the repeater's item array.
    win.AetherPlugins?.range_patching?.refilterRangesForQuery?.(key);
    win.AetherPlugins?.range_patching?.updateRangesForStateKey?.(key, value);
  }

  if (Object.keys(appliedDelta).length === 0) return;

  win.Aether?._beforeUpdate?.();
  try {
    for (const [rawKey, value] of Object.entries(appliedDelta)) {
      const key = rawKey.startsWith('state.') ? rawKey.slice(6) : rawKey;
      const lookupKey = key.startsWith('sandbox.') ? key.slice(8) : key;

      if (!slotRegistry || typeof slotRegistry.get !== 'function') continue;

      interface TargetBinding {
        binding: any;
        val: any;
      }
      const targets: TargetBinding[] = [];

      // 1. Strict exact key match
      const exactBindings = (
        slotRegistry.get(lookupKey) ??
        (lookupKey !== key ? slotRegistry.get(key) : undefined) ??
        (key !== rawKey ? slotRegistry.get(rawKey) : undefined) ??
        []
      ).slice();
      for (let i = 0; i < exactBindings.length; i++) {
        targets.push({binding: exactBindings[i], val: value});
      }

      // 2. Compound / optional-chaining expression matching (e.g. recentApps?.length > 0 or user.name)
      for (const [sKey, sBindings] of slotRegistry.entries()) {
        if (
          sKey !== lookupKey &&
          sKey !== key &&
          sKey !== rawKey &&
          (sKey.startsWith(`${lookupKey}.`) ||
            sKey.startsWith(`${lookupKey}?.`) ||
            sKey.startsWith(`${lookupKey}[`) ||
            sKey.startsWith(`${lookupKey}?.[`) ||
            sKey.startsWith(`${key}.`) ||
            sKey.startsWith(`${key}?.`) ||
            sKey.startsWith(`${key}[`) ||
            sKey.startsWith(`${key}?.[`) ||
            sKey.startsWith(`${rawKey}.`) ||
            sKey.startsWith(`${rawKey}?.`))
        ) {
          let childVal = liveState[sKey];
          if (
            childVal === undefined &&
            typeof value === 'object' &&
            value !== null
          ) {
            const subPath = sKey.startsWith(`${lookupKey}.`)
              ? sKey.slice(lookupKey.length + 1)
              : sKey.startsWith(`${key}.`)
                ? sKey.slice(key.length + 1)
                : sKey.startsWith(`${rawKey}.`)
                  ? sKey.slice(rawKey.length + 1)
                  : '';
            if (subPath) {
              childVal = (value as any)[subPath];
            }
          }
          for (let i = 0; i < sBindings.length; i++) {
            targets.push({binding: sBindings[i], val: childVal});
          }
        }
      }

      for (let i = 0; i < targets.length; i++) {
        const {binding: b, val: targetVal} = targets[i];
        let elNode = b.node;
        if (b.id && (!elNode.parentNode || !document.body.contains(elNode))) {
          const live =
            document.getElementById(b.id) || document.querySelector(`#${b.id}`);
          if (live) {
            if (b.prop === 'text') {
              const textChild = Array.from(live.childNodes).find(
                (n) => n.nodeType === Node.TEXT_NODE,
              );
              if (textChild) {
                b.node = textChild;
                elNode = textChild;
              } else {
                b.node = live;
                elNode = live;
              }
            } else {
              b.node = live;
              elNode = live;
            }
          }
        }

        // The kernel's binding write (expression, text or attribute).
        win.Aether?._applyBinding?.(b, elNode, targetVal);
      }

      // Sync bound form controls (inputs, checkboxes, radios, selects, segmented controls)
      if (!Array.isArray(value)) {
        win.AetherPlugins?.forms?.syncBoundFormControls?.(lookupKey, value);
      }
    }
  } finally {
    win.Aether?._afterUpdate?.();
  }

  // Derived state (`__ae_derive`), through the kernel's one runner.
  win.Aether?._runDerive?.(appliedDelta);

  win.Aether?._notifyWatchers?.(appliedDelta);

  const listeners = win.Aether?.stateChangeListeners;
  if (Array.isArray(listeners)) {
    listeners.forEach((listener: any) => {
      try {
        listener(appliedDelta, liveState);
      } catch (e) {}
    });
  }
}

/** Maps every state Proxy created by `createStateProxy` back to its raw target. */
const stateProxyTargets = new WeakMap<object, object>();

/** Caches `(path, proxy)` per raw object so repeated reads reuse one Proxy without pinning replaced objects. */
const stateProxyCache = new WeakMap<object, Map<string, object>>();

/** Caches synthetic `storage` and `session` namespace proxies per root `liveState`. */
const namespaceProxyCache = new WeakMap<object, Map<string, object>>();

/** Returns true for arrays and plain objects (cross-realm safe, excluding Date/RegExp/Map/Set/DOM). */
function isProxyableStateObject(val: unknown): val is Record<string, unknown> {
  if (typeof val !== 'object' || val === null) return false;
  if (Array.isArray(val)) return true;
  const proto = Object.getPrototypeOf(val);
  return (
    proto === null ||
    proto === Object.prototype ||
    Object.getPrototypeOf(proto) === null
  );
}

/** Unwraps a state Proxy (if any) back to its underlying raw target in O(1). */
function unwrapProxyTarget<T>(val: T): T {
  let cur: unknown = val;
  while (typeof cur === 'object' && cur !== null) {
    const raw = stateProxyTargets.get(cur);
    if (raw === undefined) break;
    cur = raw;
  }
  return cur as T;
}

/**
 * Strips state Proxies from `val` (copy-on-proxy, leaving already-raw values
 * untouched with identical references). A direct state Proxy unwraps in O(1)
 * because every value stored in `liveState` is already unwrapped.
 */
function unwrapStateValue<T>(
  val: T,
  seen: WeakMap<object, unknown> = new WeakMap(),
): T {
  if (typeof val !== 'object' || val === null) return val;
  const directRaw = stateProxyTargets.get(val);
  if (directRaw !== undefined) {
    return directRaw as T;
  }
  if (!isProxyableStateObject(val)) return val;
  if (seen.has(val)) return seen.get(val) as T;
  seen.set(val, val);

  if (Array.isArray(val)) {
    let out: unknown[] | null = null;
    for (let i = 0; i < val.length; i++) {
      const item = val[i];
      const unwrapped = unwrapStateValue(item, seen);
      if (unwrapped !== item) {
        if (out === null) {
          out = val.slice();
          seen.set(val, out);
        }
        out[i] = unwrapped;
      }
    }
    return (out ?? val) as T;
  }

  const obj = val as Record<string, unknown>;
  let out: Record<string, unknown> | null = null;
  const keys = Object.keys(obj);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    const prop = obj[k];
    const unwrapped = unwrapStateValue(prop, seen);
    if (unwrapped !== prop) {
      if (out === null) {
        out = {...obj};
        seen.set(val, out);
      }
      out[k] = unwrapped;
    }
  }
  return (out ?? val) as T;
}

export function createStateProxy(
  liveState: Record<string, any>,
  path = '',
  rootState?: Record<string, any>,
): any {
  const rawTarget = unwrapProxyTarget(liveState);
  const rootTarget = rootState ? unwrapProxyTarget(rootState) : rawTarget;
  const isNamespaceProxy = path === 'storage' || path === 'session';
  const cacheTable = isNamespaceProxy ? namespaceProxyCache : stateProxyCache;
  const cacheKeyObj = isNamespaceProxy ? rootTarget : rawTarget;
  const cachedProxy = cacheTable.get(cacheKeyObj)?.get(path);
  if (cachedProxy) {
    return cachedProxy;
  }
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const normalizeCleanKey = (propStr: string): string =>
    !path && propStr.startsWith('state.') ? propStr.slice(6) : propStr;
  const isUntrustedScoped = (fullPath: string): boolean =>
    !isRouteTrusted() && isClientStorageKey(fullPath);
  const isDirectNsKey = (fullPath: string): boolean =>
    isNamespaceProxy || (!path && isClientStorageKey(fullPath));
  const rootStorageKey = (fullPath: string): string =>
    isUntrustedScoped(fullPath) ? `sandbox.${fullPath}` : fullPath;
  const hasShadowedObjectAncestor = (
    store: Record<string, any>,
    prefix: string,
    subKey: string,
  ): boolean => {
    let idx = subKey.indexOf('.');
    while (idx > 0) {
      const parent = store[`${prefix}${subKey.slice(0, idx)}`];
      if (typeof parent === 'object' && parent !== null) {
        return true;
      }
      idx = subKey.indexOf('.', idx + 1);
    }
    return false;
  };

  const proxy: Record<string, unknown> = new Proxy(rawTarget, {
    has(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return prop in target;
      const cleanKey = normalizeCleanKey(String(prop));
      const fullPath = path ? `${path}.${cleanKey}` : cleanKey;
      const scopedKey = rootStorageKey(fullPath);
      if (!isDirectNsKey(fullPath) && cleanKey in target) return true;
      if (scopedKey in rootTarget) return true;
      if (isRouteTrusted()) {
        if (fullPath.startsWith('storage.') && win?.Aether?.storage) {
          return fullPath in win.Aether.storage;
        }
        if (fullPath.startsWith('session.') && win?.Aether?.session) {
          return fullPath in win.Aether.session;
        }
      }
      return false;
    },
    get(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return (target as any)[prop];
      const propStr = String(prop);
      if (propStr === '__isProxy') return true;

      const cleanKey = normalizeCleanKey(propStr);
      const fullPath = path ? `${path}.${cleanKey}` : cleanKey;

      if (fullPath === 'storage' || fullPath === 'session') {
        return createStateProxy({}, fullPath, rootTarget);
      }

      const scopedKey = rootStorageKey(fullPath);
      let val =
        !isDirectNsKey(fullPath) && target[cleanKey] !== undefined
          ? target[cleanKey]
          : rootTarget[scopedKey];

      if (val === undefined && isRouteTrusted()) {
        if (fullPath.startsWith('storage.')) {
          val = win?.Aether?.storage?.[fullPath];
        } else if (fullPath.startsWith('session.')) {
          val = win?.Aether?.session?.[fullPath];
        }
      }

      if (val !== undefined) {
        if (typeof val === 'object' && val !== null) {
          const rawVal = unwrapProxyTarget(val);
          return isProxyableStateObject(rawVal)
            ? createStateProxy(rawVal, fullPath, rootTarget)
            : rawVal;
        }
        return val;
      }

      return undefined;
    },
    set(target, prop: string | symbol, value: any, receiver: any) {
      // A write to an object that merely inherits from this proxy (a
      // repeater row's or event's props object) reaches this trap through
      // the prototype chain. It belongs on that object, not in global state.
      if (receiver !== proxy) {
        Object.defineProperty(receiver, prop, {
          value,
          writable: true,
          enumerable: true,
          configurable: true,
        });
        return true;
      }
      const rawValue = unwrapStateValue(value);
      if (typeof prop === 'symbol') {
        Reflect.set(target, prop, rawValue);
        return true;
      }
      const cleanKey = normalizeCleanKey(String(prop));
      const fullPath = path ? `${path}.${cleanKey}` : cleanKey;

      if (
        isForbiddenStateKey(fullPath) ||
        isReadOnlyAuthStateKey(fullPath) ||
        isReadOnlyNotificationsStateKey(fullPath) ||
        (!isRouteTrusted() && isReservedStateKey(fullPath))
      ) {
        console.debug(
          `[Aether] state: ignored write to forbidden/read-only key "${fullPath}"`,
        );
        return true;
      }

      const deltaKey = rootStorageKey(fullPath);
      if (isDirectNsKey(fullPath)) {
        rootTarget[deltaKey] = rawValue;
      } else {
        target[cleanKey] = rawValue;
      }
      applyStateDelta({[deltaKey]: rawValue});
      return true;
    },
    deleteProperty(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return delete (target as any)[prop];
      const cleanKey = normalizeCleanKey(String(prop));
      const fullPath = path ? `${path}.${cleanKey}` : cleanKey;

      if (
        isForbiddenStateKey(fullPath) ||
        isReadOnlyAuthStateKey(fullPath) ||
        isReadOnlyNotificationsStateKey(fullPath) ||
        (!isRouteTrusted() && isReservedStateKey(fullPath))
      ) {
        console.debug(
          `[Aether] state: ignored delete of forbidden/read-only key "${fullPath}"`,
        );
        return true;
      }

      const deltaKey = rootStorageKey(fullPath);
      if (isDirectNsKey(fullPath)) {
        delete rootTarget[deltaKey];
      } else {
        delete target[cleanKey];
      }
      applyStateDelta({[deltaKey]: undefined});
      return true;
    },
    ownKeys(target) {
      if (!isNamespaceProxy) {
        const keys = Reflect.ownKeys(target);
        return isRouteTrusted()
          ? keys
          : keys.filter(
              (k) => typeof k !== 'string' || !isClientStorageKey(k),
            );
      }
      const trusted = isRouteTrusted();
      const prefix = `${trusted ? '' : 'sandbox.'}${path}.`;
      const keys: string[] = [];
      const seen = new Set<string>();
      for (const k of Object.keys(rootTarget)) {
        if (!k.startsWith(prefix)) continue;
        const subKey = k.slice(prefix.length);
        if (!subKey || seen.has(subKey)) continue;
        if (hasShadowedObjectAncestor(rootTarget, prefix, subKey)) continue;
        seen.add(subKey);
        keys.push(subKey);
      }
      if (trusted) {
        const ext =
          path === 'storage' ? win?.Aether?.storage : win?.Aether?.session;
        if (ext && typeof ext === 'object') {
          const extPrefix = `${path}.`;
          for (const k of Object.keys(ext)) {
            if (!k.startsWith(extPrefix)) continue;
            const subKey = k.slice(extPrefix.length);
            if (!subKey || seen.has(subKey)) continue;
            if (hasShadowedObjectAncestor(ext, extPrefix, subKey)) continue;
            seen.add(subKey);
            keys.push(subKey);
          }
        }
      }
      return keys;
    },
    getOwnPropertyDescriptor(target, prop) {
      if (typeof prop === 'symbol') {
        return Reflect.getOwnPropertyDescriptor(target, prop);
      }
      const cleanKey = normalizeCleanKey(String(prop));
      const fullPath = path ? `${path}.${cleanKey}` : cleanKey;
      // A descriptor borrowed from `rootTarget` describes a key the target does
      // not own; the Proxy invariants allow reporting it only as configurable.
      const borrowed = (d: PropertyDescriptor | undefined) =>
        d ? {...d, configurable: true} : undefined;
      if (!isDirectNsKey(fullPath)) {
        const own = Reflect.getOwnPropertyDescriptor(target, cleanKey);
        if (own) return own;
      }
      const scopedDesc = borrowed(
        Reflect.getOwnPropertyDescriptor(rootTarget, rootStorageKey(fullPath)),
      );
      if (scopedDesc) return scopedDesc;
      if (isNamespaceProxy && isRouteTrusted()) {
        const ext =
          path === 'storage' ? win?.Aether?.storage : win?.Aether?.session;
        if (
          ext &&
          fullPath in ext &&
          Object.prototype.hasOwnProperty.call(ext, fullPath)
        ) {
          return {
            value: ext[fullPath],
            writable: true,
            enumerable: true,
            configurable: true,
          };
        }
      }
      return undefined;
    },
  });
  stateProxyTargets.set(proxy, rawTarget);
  let pathMap = cacheTable.get(cacheKeyObj);
  if (!pathMap) {
    pathMap = new Map<string, object>();
    cacheTable.set(cacheKeyObj, pathMap);
  }
  pathMap.set(path, proxy);
  return proxy;
}

function readBrowserLocale(fallback: string): string {
  try {
    const nav =
      typeof window !== 'undefined' && window.navigator
        ? window.navigator
        : typeof navigator !== 'undefined'
          ? navigator
          : null;
    const raw = nav ? nav.language : '';
    if (typeof raw === 'string' && raw.trim()) {
      return raw.trim().replace(/_/g, '-');
    }
  } catch (_) {}
  return fallback;
}

/** The screen's pinned language (`lang` in `__AE_SYSTEM__`), or ''. */
function readPinnedScreenLang(): string {
  try {
    const raw = document.getElementById(AE.ID_SYSTEM)?.textContent;
    const lang = raw ? JSON.parse(raw)?.lang : '';
    return typeof lang === 'string' ? lang.trim() : '';
  } catch (_) {
    return '';
  }
}

/**
 * Seeds `sys.locale`, `sys.dir` and `sys.deviceLocale` from the server's
 * `Aether.sys` values. `<html lang dir>` is an output of these and is never
 * read back: on a pinned screen it names the screen's language, not the
 * app's.
 */
function seedSysLocaleState(): Record<string, unknown> {
  if (typeof window === 'undefined' || typeof document === 'undefined') {
    return {};
  }
  const win = window as unknown as {
    __ae_lang_listener?: boolean;
    Aether?: {
      _liveState?: Record<string, unknown>;
      _appDir?: string;
      sys?: Record<string, unknown>;
    };
  };
  const str = (v: unknown): string => (typeof v === 'string' ? v.trim() : '');
  const liveState = win.Aether?._liveState ?? {};
  const liveSys =
    liveState['sys'] && typeof liveState['sys'] === 'object'
      ? (liveState['sys'] as Record<string, unknown>)
      : {};
  const winSys = win.Aether?.sys ?? {};
  const locale = str(winSys['locale']) || str(liveSys['locale']) || 'en';
  const dir = str(winSys['dir']) || str(liveSys['dir']) || 'ltr';
  const deviceLocale = readBrowserLocale(str(winSys['deviceLocale']) || locale);
  const existingAuth =
    (winSys['auth'] && typeof winSys['auth'] === 'object'
      ? (winSys['auth'] as Record<string, unknown>)
      : null) ??
    (liveSys['auth'] && typeof liveSys['auth'] === 'object'
      ? (liveSys['auth'] as Record<string, unknown>)
      : null);
  const authStatus =
    str(existingAuth?.['status']) ||
    str(liveState[AE.KEY_SYS_AUTH_STATUS]) ||
    'unknown';
  const authAccount =
    existingAuth && 'account' in existingAuth
      ? existingAuth['account']
      : (liveState[AE.KEY_SYS_AUTH_ACCOUNT] ?? null);
  const authAccounts = Array.isArray(existingAuth?.['accounts'])
    ? existingAuth!['accounts']
    : Array.isArray(liveState[AE.KEY_SYS_AUTH_ACCOUNTS])
      ? liveState[AE.KEY_SYS_AUTH_ACCOUNTS]
      : [];
  const auth = {
    status: authStatus,
    account: authAccount,
    accounts: authAccounts,
  };
  const existingNotif =
    (winSys['notifications'] && typeof winSys['notifications'] === 'object'
      ? (winSys['notifications'] as Record<string, unknown>)
      : null) ??
    (liveSys['notifications'] && typeof liveSys['notifications'] === 'object'
      ? (liveSys['notifications'] as Record<string, unknown>)
      : null);
  const notifPermission =
    str(existingNotif?.['permission']) ||
    str(liveState[AE.KEY_SYS_NOTIFICATIONS_PERMISSION]) ||
    'default';
  const notifRegistered =
    existingNotif && typeof existingNotif['registered'] === 'boolean'
      ? existingNotif['registered']
      : Boolean(liveState[AE.KEY_SYS_NOTIFICATIONS_REGISTERED]);
  const notifications = {
    permission: notifPermission,
    registered: notifRegistered,
  };
  if (win.Aether?.sys) {
    Object.assign(win.Aether.sys, {
      locale,
      dir,
      deviceLocale,
      auth,
      notifications,
    });
  }
  liveState['sys'] = {
    ...liveSys,
    ...winSys,
    locale,
    dir,
    deviceLocale,
    auth,
    notifications,
  };
  const entries: Record<string, unknown> = {
    [AE.KEY_SYS_LOCALE]: locale,
    [AE.KEY_SYS_DIR]: dir,
    [AE.KEY_SYS_DEVICE_LOCALE]: deviceLocale,
    [AE.KEY_SYS_AUTH_STATUS]: authStatus,
    [AE.KEY_SYS_AUTH_ACCOUNT]: authAccount,
    [AE.KEY_SYS_AUTH_ACCOUNTS]: authAccounts,
    [AE.KEY_SYS_NOTIFICATIONS_PERMISSION]: notifPermission,
    [AE.KEY_SYS_NOTIFICATIONS_REGISTERED]: notifRegistered,
  };
  Object.assign(liveState, entries);
  // Only an unpinned screen's direction is the app locale's direction.
  if (win.Aether && !readPinnedScreenLang()) {
    win.Aether._appDir = dir;
  }
  if (!win.__ae_lang_listener) {
    win.__ae_lang_listener = true;
    window.addEventListener('languagechange', () => {
      applyStateDelta(
        {
          [AE.KEY_SYS_DEVICE_LOCALE]: readBrowserLocale(
            str(win.Aether?.sys?.['deviceLocale']) || locale,
          ),
        },
        {allowSys: true},
      );
    });
  }
  const slotRegistry = (
    win.Aether as {_slotRegistry?: Map<string, unknown[]>} | undefined
  )?._slotRegistry;
  if (!slotRegistry) return entries;
  const seeded: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(entries)) {
    if (
      (slotRegistry.get(k)?.length ?? 0) > 0 ||
      (slotRegistry.get(`state.${k}`)?.length ?? 0) > 0
    ) {
      seeded[k] = v;
    }
  }
  return seeded;
}

export function initStatePlugin(options?: any): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.applyStateDelta = (
    delta: StateDeltaPayload | Record<string, unknown>,
    deltaOptions?: any,
  ) =>
    applyStateDelta(
      delta,
      deltaOptions ? {...options, ...deltaOptions} : options,
    );
  win.Aether.applyStateUpdate = win.Aether.applyStateDelta;
  win.Aether.applyStateUpdateImmediate = (
    delta: Record<string, unknown>,
    deltaOptions?: any,
  ) =>
    applyStateUpdateImmediate(
      delta,
      deltaOptions ? {...options, ...deltaOptions} : options,
    );
  win.Aether.applyJsonPatch = (patch: any[], patchOptions?: any) =>
    applyJsonPatch(
      patch,
      patchOptions ? {...options, ...patchOptions} : options,
    );
  win.Aether.createStateProxy = createStateProxy;
  win.Aether.purgeSandboxState = purgeSandboxState;
  win.Aether.replaceRouteState = (
    routeState: unknown,
    replaceOptions?: any,
  ) =>
    replaceRouteState(
      routeState,
      replaceOptions ? {...options, ...replaceOptions} : options,
    );
  win.Aether.beginBatch = beginBatch;
  win.Aether.commitBatch = commitBatch;
  win.Aether.isCurrentRouteTrusted =
    win.Aether.isCurrentRouteTrusted ?? isRouteTrusted;
  win.Aether.utils = win.Aether.utils ?? {};
  win.Aether.utils.virtualizeSandboxKey = virtualizeSandboxKey;
}

// `ATTR_TEXT_DEP` comments the current `Aether.init()` walk handed this plugin:
// [node id, state key]. Linked, and emptied, by `linkTextDeps` in `hydrate`.
const pendingTextDeps: Array<[string, string]> = [];

/** Claims `<!--ae-td:<node id>:<state key>-->` during the kernel's walk. */
function claimTextDep(_comment: Comment, parts: string[]): void {
  const id = parts[1];
  const key = parts.slice(2).join(':');
  if (id && key) pendingTextDeps.push([id, key]);
}

/**
 * Registers each claimed node's text slot under the other keys its expression
 * reads, so `a || b` re-renders when `b` changes too. The slot comment (`ae-s`)
 * names one key, and the kernel registers the slot under that key only;
 * without this the text kept a stale value whenever only another input
 * changed (a rolled-back entity field under an empty draft, say). Runs in
 * `hydrate`, after the kernel's walk has registered the slots.
 */
function linkTextDeps(): void {
  if (pendingTextDeps.length === 0) return;
  const deps = pendingTextDeps.splice(0);
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const registry: Map<string, any[]> | undefined = win?.Aether?._slotRegistry;
  if (!registry) return;
  const textSlots = new Map<string, any>();
  for (const list of registry.values()) {
    for (const b of list) {
      if (b.prop === 'text' && b.id && b.expr && b.node?.isConnected) {
        textSlots.set(b.id, b);
      }
    }
  }
  for (const [id, key] of deps) {
    const slot = textSlots.get(id);
    if (!slot) continue;
    let list = registry.get(key);
    if (!list) registry.set(key, (list = []));
    if (!list.includes(slot)) list.push(slot);
  }
}

const statePluginInstance = {
  name: 'state',
  claims: {[AE.ATTR_TEXT_DEP]: claimTextDep},
  init: initStatePlugin,
  seedState: seedSysLocaleState,
  hydrate: linkTextDeps,
  applyStateDelta,
  applyStateUpdateImmediate,
  applyJsonPatch,
  gatedStateKey,
  createStateProxy,
  purgeSandboxState,
  replaceRouteState,
  staleRouteStateKeys,
  beginBatch,
  commitBatch,
  isRouteTrusted,
  virtualizeSandboxKey,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.state = statePluginInstance;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('state', statePluginInstance);
  }
}
