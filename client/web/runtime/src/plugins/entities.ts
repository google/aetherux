import {appAssetUrl} from '../app_base';
import {
  AE,
  isSafeBoundUrl,
  SECURITY_HANDLER_ATTRIBUTE,
  SECURITY_URL_ATTRIBUTES,
} from '../constants';
import {splitEntityKey, typedEntityKey} from '../entity_key';
import {installAetherFetch} from '../fetch';
import {actionFailure, httpError} from '../http_errors';
import {trustedAttrValue} from '../trusted_types';
import {isRuntimeRouteTrusted} from './common';

// The client-header `Aether.fetch` this plugin's requests go through.
installAetherFetch();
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

// client/web/runtime/src/plugins/entities.ts
// Normalized Entity Graph Store and useEntity Reactive Proxy Hook for Aether Web

export interface EntityRecord<T = Record<string, any>> {
  id: string;
  entity_type: string;
  fields: T;
  version: number;
}

export interface EntitySet {
  set_id: string;
  item_ids: string[];
  next_page_token?: string;
  is_loading?: boolean;
  has_more?: boolean;
  total_count?: number;
  resource_id?: string;
}

export type EntityMutatorFn<T> = (draft: T) => void | T;

export interface EntityHookOptions<T = Record<string, any>> {
  mutators?: Record<string, (draft: T, ...args: any[]) => void>;
  initialState?: Partial<T>;
}

export interface StatePatchOperation {
  op:
    | 'replace'
    | 'add'
    | 'remove'
    | 'move'
    | 'copy'
    | 'test'
    | 'PATCH_OP_REPLACE'
    | 'PATCH_OP_ADD'
    | 'PATCH_OP_REMOVE'
    | 'PATCH_OP_MOVE';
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
  entity_key?: string;
}

export interface EntityPatchSpec {
  kind: 'merge' | 'delete';
  entityType: string;
  id: string;
  fields?: Record<string, unknown>;
  removeFields?: string[];
  rollbackId?: string;
}

export interface RollbackSnapshot {
  rollback_id: string;
  entities: Map<string, EntityRecord | null>;
  sets: Map<string, EntitySet | null>;
  created_at_ms: number;
}

export class RollbackStack {
  private frames = new Map<string, RollbackSnapshot>();
  private order: string[] = [];

  public pushSnapshot(
    rollbackId: string,
    snapshot: {
      entities?: Record<string, EntityRecord | null>;
      sets?: Record<string, EntitySet | null>;
    },
  ): void {
    const entMap = new Map<string, EntityRecord | null>();
    if (snapshot.entities) {
      for (const [k, v] of Object.entries(snapshot.entities)) {
        entMap.set(k, v ? {...v, fields: {...v.fields}} : null);
      }
    }
    const setMap = new Map<string, EntitySet | null>();
    if (snapshot.sets) {
      for (const [k, v] of Object.entries(snapshot.sets)) {
        setMap.set(k, v ? {...v, item_ids: [...v.item_ids]} : null);
      }
    }

    const existing = this.frames.get(rollbackId);
    if (existing) {
      for (const [k, v] of entMap.entries()) {
        if (!existing.entities.has(k)) {
          existing.entities.set(k, v);
        }
      }
      for (const [k, v] of setMap.entries()) {
        if (!existing.sets.has(k)) {
          existing.sets.set(k, v);
        }
      }
      return;
    }

    this.frames.set(rollbackId, {
      rollback_id: rollbackId,
      entities: entMap,
      sets: setMap,
      created_at_ms: Date.now(),
    });
    this.order.push(rollbackId);
  }

  public commit(rollbackId: string): boolean {
    const idx = this.order.lastIndexOf(rollbackId);
    if (idx !== -1) {
      this.order.splice(idx, 1);
    }
    return this.frames.delete(rollbackId);
  }

  /**
   * Moves the pending frame `from` to `to` (keeping its place in the order),
   * so a later edit under `from` starts a frame of its own. False when there
   * is no `from` frame or `to` is taken.
   */
  rename(from: string, to: string): boolean {
    const frame = this.frames.get(from);
    if (!frame || this.frames.has(to)) return false;
    this.frames.delete(from);
    frame.rollback_id = to;
    this.frames.set(to, frame);
    const idx = this.order.lastIndexOf(from);
    if (idx !== -1) this.order[idx] = to;
    return true;
  }

  /** The pending frame `rollbackId`, left in place. */
  peek(rollbackId: string): RollbackSnapshot | undefined {
    return this.frames.get(rollbackId);
  }

  public popSnapshot(rollbackId: string): RollbackSnapshot | undefined {
    const idx = this.order.lastIndexOf(rollbackId);
    if (idx !== -1) {
      this.order.splice(idx, 1);
    }
    const frame = this.frames.get(rollbackId);
    this.frames.delete(rollbackId);
    return frame;
  }

  /**
   * The pending frames that captured `entityKey`, oldest first. The first
   * one's snapshot is the entity before every pending optimistic write.
   */
  public framesWithEntity(entityKey: string): RollbackSnapshot[] {
    const out: RollbackSnapshot[] = [];
    for (const id of this.order) {
      const frame = this.frames.get(id);
      if (frame?.entities.has(entityKey)) out.push(frame);
    }
    return out;
  }

  public clear(): void {
    this.frames.clear();
    this.order.length = 0;
  }

  public size(): number {
    return this.order.length;
  }
}

/**
 * Pluggable driver interface allowing host web applications to bridge custom
 * client-side entity caches (IndexedDB, Redux, Apollo, etc.) into Aether's
 * reactive useEntity / useEntitySet hooks and StateDelta pipeline.
 */
export interface EntityStoreDriver {
  getEntity<T = Record<string, any>>(
    entityKey: string,
  ): EntityRecord<T> | undefined;
  subscribeEntity<T = Record<string, any>>(
    entityKey: string,
    listener: (
      record: EntityRecord<T> | undefined,
      changedFields: string[],
    ) => void,
  ): () => void;

  getSet(setId: string): EntitySet | undefined;
  subscribeSet(
    setId: string,
    listener: (set: EntitySet | undefined) => void,
  ): () => void;

  applyStateDelta(delta: {operations: StatePatchOperation[]}): void;
  applyOptimisticMutation(
    rollbackId: string,
    delta: {operations: StatePatchOperation[]},
  ): void;
  applyPatches?(patches: EntityPatchSpec[]): number;
  commitMutation(rollbackId: string): boolean;
  rollbackMutation(rollbackId: string): boolean;
}

export class NormalizedEntityStore implements EntityStoreDriver {
  private records = new Map<string, EntityRecord>();
  private sets = new Map<string, EntitySet>();
  private listeners = new Map<
    string,
    Set<(record: EntityRecord, changedFields: string[]) => void>
  >();
  private setListeners = new Map<string, Set<(set: EntitySet) => void>>();
  private fieldListeners = new Map<string, Set<(val: any) => void>>();
  private rollbackStack = new RollbackStack();
  /**
   * Set while an optimistic mutation's own delta is applied
   * (`applyOptimisticMutation`): those writes are the pending edit, not server
   * data to rebase it onto.
   */
  private applyingOptimistic = false;
  private customDriver: EntityStoreDriver | null = null;

  private entityBindings: Array<{
    stateKey: string;
    entityType: string;
    idExpr: string;
  }> = [];
  private projectedFields = new Map<string, Set<string>>();
  private refreshingBindings = false;

  public setDriver(driver: EntityStoreDriver | null): void {
    this.customDriver = driver;
  }

  public getDriver(): EntityStoreDriver | null {
    return this.customDriver;
  }

  public formatKey(entityType: string, id: string): string {
    return `${entityType}:${id}`;
  }

  public getEntity<T = any>(
    entityTypeOrKey: string,
    id?: string,
  ): EntityRecord<T> | undefined {
    const key =
      id !== undefined ? this.formatKey(entityTypeOrKey, id) : entityTypeOrKey;
    if (this.customDriver) {
      return this.customDriver.getEntity<T>(key);
    }
    return this.records.get(key) as EntityRecord<T> | undefined;
  }

  public getEntityByKey<T = any>(
    entityKey: string,
  ): EntityRecord<T> | undefined {
    if (this.customDriver) {
      return this.customDriver.getEntity<T>(entityKey);
    }
    return this.records.get(entityKey) as EntityRecord<T> | undefined;
  }

  public getSet(setId: string): EntitySet | undefined {
    if (this.customDriver) {
      return this.customDriver.getSet(setId);
    }
    return this.sets.get(setId);
  }

  public setSet(setId: string, data: Partial<EntitySet>): EntitySet {
    let s = this.sets.get(setId);
    if (!s) {
      s = {
        set_id: setId,
        item_ids: data.item_ids || [],
        next_page_token: data.next_page_token || '',
        is_loading: data.is_loading || false,
        has_more: data.has_more ?? false,
        total_count: data.total_count || 0,
        resource_id: data.resource_id || '',
      };
      this.sets.set(setId, s);
    } else {
      if (data.item_ids !== undefined) s.item_ids = data.item_ids;
      if (data.next_page_token !== undefined)
        s.next_page_token = data.next_page_token;
      if (data.is_loading !== undefined) s.is_loading = data.is_loading;
      if (data.has_more !== undefined) s.has_more = data.has_more;
      if (data.total_count !== undefined) s.total_count = data.total_count;
      if (data.resource_id !== undefined) s.resource_id = data.resource_id;
    }
    this.notifySet(setId, s);
    return s;
  }

  public setInitialEntities(snapshot: any): void {
    if (!snapshot || typeof snapshot !== 'object') return;

    // 1. If it's a StateDelta with operations
    if (snapshot.operations && Array.isArray(snapshot.operations)) {
      for (const op of snapshot.operations) {
        if ((op.entity_id || op.entity_type) && op.entity_properties) {
          if (typedEntityKey(op.entity_type, op.entity_id) === null) continue;
          this.setEntity(op.entity_type!, op.entity_id!, op.entity_properties);
        } else if (op.set_id && op.entity_ids) {
          this.setSet(op.set_id, {item_ids: op.entity_ids});
        }
      }
      this.refreshEntityBindings();
      return;
    }

    // 2. Direct snapshot format: { entities: { ... }, sets: { ... } }
    if (snapshot.entities && typeof snapshot.entities === 'object') {
      for (const [k, v] of Object.entries(snapshot.entities)) {
        if (v && typeof v === 'object') {
          const parts = splitEntityKey(k);
          if (parts)
            this.setEntity(parts[0], parts[1], v as Record<string, any>);
        }
      }
    }
    if (snapshot.sets && typeof snapshot.sets === 'object') {
      for (const [k, v] of Object.entries(snapshot.sets)) {
        if (v && typeof v === 'object') {
          if (Array.isArray(v)) {
            this.setSet(k, {item_ids: v});
          } else {
            this.setSet(k, v as Partial<EntitySet>);
          }
        }
      }
    }

    // 3. Flat dictionary fallback
    for (const [k, v] of Object.entries(snapshot)) {
      if (k === 'entities' || k === 'sets' || k === 'operations') continue;
      if (k.startsWith('set:')) {
        const setId = k.slice(4);
        const ids = Array.isArray(v) ? v : (v as any)?.item_ids || [];
        this.setSet(setId, {item_ids: ids});
      } else if (v && typeof v === 'object' && !Array.isArray(v)) {
        const parts = splitEntityKey(k);
        if (parts) this.setEntity(parts[0], parts[1], v as Record<string, any>);
      }
    }
    this.refreshEntityBindings();
  }

  public applyStateDelta(delta: {operations: StatePatchOperation[]}): void {
    if (this.customDriver) {
      this.customDriver.applyStateDelta(delta);
      return;
    }
    this.setInitialEntities(delta);
  }

  public applyOptimisticMutation(rollbackId: string, delta: any): void {
    if (this.customDriver) {
      this.customDriver.applyOptimisticMutation(rollbackId, delta);
      return;
    }
    const entSnap: Record<string, EntityRecord | null> = {};
    const setSnap: Record<string, EntitySet | null> = {};

    const ops: StatePatchOperation[] = Array.isArray(delta?.operations)
      ? delta.operations
      : [];
    for (const op of ops) {
      if (op.entity_id || op.entity_type) {
        const key = typedEntityKey(op.entity_type, op.entity_id);
        if (key !== null) {
          const prev = this.getEntityByKey(key);
          entSnap[key] = prev ? {...prev, fields: {...prev.fields}} : null;
        }
      }
      if (op.set_id) {
        const prev = this.getSet(op.set_id);
        setSnap[op.set_id] = prev
          ? {...prev, item_ids: [...prev.item_ids]}
          : null;
      }
    }

    this.rollbackStack.pushSnapshot(rollbackId, {
      entities: entSnap,
      sets: setSnap,
    });

    const win = typeof window !== 'undefined' ? (window as any) : null;
    this.applyingOptimistic = true;
    try {
      win?.Aether?.applyStateDelta?.(delta);
    } finally {
      this.applyingOptimistic = false;
    }
  }

  public applyPatches(patches: EntityPatchSpec[]): number {
    if (!isRuntimeRouteTrusted()) {
      return 0;
    }
    if (this.customDriver?.applyPatches) {
      return this.customDriver.applyPatches(patches);
    }
    const MAX_ACTION_BATCH_TRUSTED = 64;
    if (
      !Array.isArray(patches) ||
      patches.length === 0 ||
      patches.length > MAX_ACTION_BATCH_TRUSTED
    ) {
      return 0;
    }

    // All-or-nothing validation before any store mutation.
    const validatedKeys: string[] = [];
    for (const p of patches) {
      if (!p || (p.kind !== 'merge' && p.kind !== 'delete')) {
        return 0;
      }
      const key = typedEntityKey(p.entityType, p.id);
      if (key === null) {
        return 0;
      }
      validatedKeys.push(key);
    }

    let mutatedCount = 0;
    const dirtyKeys = new Set<string>();
    const rollbackSnaps = new Map<
      string,
      Record<string, EntityRecord | null>
    >();

    const captureRollback = (
      rollbackId: string | undefined,
      key: string,
      prevClone: EntityRecord | null,
    ) => {
      if (!rollbackId) return;
      let snap = rollbackSnaps.get(rollbackId);
      if (!snap) {
        snap = {};
        rollbackSnaps.set(rollbackId, snap);
      }
      if (!(key in snap)) {
        snap[key] = prevClone;
      }
    };

    for (let i = 0; i < patches.length; i++) {
      const p = patches[i];
      const key = validatedKeys[i];
      const existing = this.records.get(key);
      const prevClone: EntityRecord | null = existing
        ? {...existing, fields: {...existing.fields}}
        : null;

      if (p.kind === 'delete') {
        if (existing) {
          captureRollback(p.rollbackId, key, prevClone);
          this.records.delete(key);
          const recordListeners = this.listeners.get(key);
          if (recordListeners) {
            for (const listener of recordListeners) {
              try {
                listener(undefined as any, []);
              } catch (_) {}
            }
          }
          dirtyKeys.add(key);
          mutatedCount += 1;
        }
      } else {
        // kind === 'merge'
        const fieldEntries =
          p.fields && typeof p.fields === 'object'
            ? Object.entries(p.fields)
            : [];
        const removeList = Array.isArray(p.removeFields) ? p.removeFields : [];

        if (!existing) {
          const newFields: Record<string, any> = {};
          const changedFields: string[] = [];
          for (const [fk, fv] of fieldEntries) {
            if (
              !fk ||
              fv === null ||
              fv === undefined ||
              removeList.includes(fk)
            ) {
              continue;
            }
            newFields[fk] = fv;
            changedFields.push(fk);
          }
          if (changedFields.length > 0) {
            captureRollback(p.rollbackId, key, null);
            const created: EntityRecord = {
              id: p.id,
              entity_type: p.entityType,
              fields: newFields,
              version: 1,
            };
            this.records.set(key, created);
            this.notify(key, created, changedFields);
            dirtyKeys.add(key);
            mutatedCount += 1;
          }
        } else {
          const targetFields = existing.fields as Record<string, any>;
          const changedFields: string[] = [];
          for (const [fk, fv] of fieldEntries) {
            if (!fk) continue;
            if (fv === null || fv === undefined) {
              if (fk in targetFields) {
                delete targetFields[fk];
                changedFields.push(fk);
              }
            } else if (targetFields[fk] !== fv) {
              targetFields[fk] = fv;
              changedFields.push(fk);
            }
          }
          for (const rf of removeList) {
            if (rf && rf in targetFields) {
              delete targetFields[rf];
              if (!changedFields.includes(rf)) {
                changedFields.push(rf);
              }
            }
          }
          if (changedFields.length > 0) {
            captureRollback(p.rollbackId, key, prevClone);
            existing.version += 1;
            this.notify(key, existing, changedFields);
            dirtyKeys.add(key);
            mutatedCount += 1;
          }
        }
      }
    }

    for (const [rId, snap] of rollbackSnaps.entries()) {
      this.rollbackStack.pushSnapshot(rId, {entities: snap});
    }

    if (mutatedCount > 0) {
      for (const key of dirtyKeys) {
        this.notifyContainingSets(key);
      }
      this.refreshEntityBindings();
    }

    return mutatedCount;
  }

  public commitMutation(rollbackId: string): boolean {
    if (this.customDriver) {
      return this.customDriver.commitMutation(rollbackId);
    }
    return this.rollbackStack.commit(rollbackId);
  }

  /**
   * Gives the pending optimistic edit `from` the id `to`: the offline queue
   * keeps one frame per queued action, while actions reuse their compiled
   * `rollback_id`. False when no such edit is pending.
   */
  renameMutation(from: string, to: string): boolean {
    if (this.customDriver) return false;
    return this.rollbackStack.rename(from, to);
  }

  /**
   * What the pending optimistic edit `rollbackId` left in the store: each
   * entity and set it captured, as it is now (`null` for one it deleted), or
   * null when no such edit is pending (or a custom driver owns the store).
   * The offline queue persists this with a queued action so the edit survives
   * a reload (`restorePendingEdit`).
   */
  pendingEdit(rollbackId: string): {
    entities: Record<string, EntityRecord | null>;
    sets: Record<string, EntitySet | null>;
  } | null {
    if (this.customDriver) return null;
    const frame = this.rollbackStack.peek(rollbackId);
    if (!frame) return null;
    const entities: Record<string, EntityRecord | null> = {};
    for (const key of frame.entities.keys()) {
      const rec = this.records.get(key);
      entities[key] = rec ? {...rec, fields: {...rec.fields}} : null;
    }
    const sets: Record<string, EntitySet | null> = {};
    for (const setId of frame.sets.keys()) {
      const set = this.sets.get(setId);
      sets[setId] = set ? {...set, item_ids: [...set.item_ids]} : null;
    }
    return {entities, sets};
  }

  /**
   * Re-applies a pending optimistic edit persisted before a reload (see
   * `pendingEdit`) as the optimistic mutation `rollbackId`: the store's
   * current values become its rollback frame (so a rejection restores what
   * the server last sent) and `edit` is written over them.
   */
  restorePendingEdit(
    rollbackId: string,
    edit: {
      entities?: Record<string, EntityRecord | null>;
      sets?: Record<string, EntitySet | null>;
    },
  ): void {
    if (this.customDriver || !rollbackId || !edit) return;
    const entities = edit.entities ?? {};
    const sets = edit.sets ?? {};
    const entSnap: Record<string, EntityRecord | null> = {};
    const setSnap: Record<string, EntitySet | null> = {};
    for (const key of Object.keys(entities)) {
      if (splitEntityKey(key) === null) continue;
      const prev = this.records.get(key);
      entSnap[key] = prev ? {...prev, fields: {...prev.fields}} : null;
    }
    for (const setId of Object.keys(sets)) {
      const prev = this.sets.get(setId);
      setSnap[setId] = prev ? {...prev, item_ids: [...prev.item_ids]} : null;
    }
    this.rollbackStack.pushSnapshot(rollbackId, {
      entities: entSnap,
      sets: setSnap,
    });
    for (const [key, rec] of Object.entries(entities)) {
      if (!(key in entSnap)) continue;
      if (rec && typeof rec === 'object' && rec.fields) {
        const restored: EntityRecord = {
          ...rec,
          fields: {...rec.fields},
          version: (this.records.get(key)?.version ?? 0) + 1,
        };
        this.records.set(key, restored);
        this.notify(key, restored, Object.keys(restored.fields));
      } else {
        this.deleteEntity(key);
        continue;
      }
      this.notifyContainingSets(key);
    }
    for (const [setId, set] of Object.entries(sets)) {
      if (set && Array.isArray(set.item_ids)) {
        this.setSet(setId, {item_ids: [...set.item_ids]});
      }
    }
    this.refreshEntityBindings();
  }

  public rollbackMutation(rollbackId: string): boolean {
    if (this.customDriver) {
      return this.customDriver.rollbackMutation(rollbackId);
    }
    const frame = this.rollbackStack.popSnapshot(rollbackId);
    if (!frame) return false;

    for (const [key, prevRec] of frame.entities.entries()) {
      if (prevRec) {
        this.records.set(key, prevRec);
        this.notify(key, prevRec, Object.keys(prevRec.fields));
        this.notifyContainingSets(key);
      } else {
        this.records.delete(key);
        const recordListeners = this.listeners.get(key);
        if (recordListeners) {
          for (const listener of recordListeners) {
            try {
              listener(undefined as any, []);
            } catch (_) {}
          }
        }
        this.notifyContainingSets(key);
      }
    }
    for (const [setId, prevSet] of frame.sets.entries()) {
      if (prevSet) {
        this.sets.set(setId, prevSet);
        this.notifySet(setId, prevSet);
      } else {
        this.sets.delete(setId);
      }
    }
    this.refreshEntityBindings();
    return true;
  }

  public patchSet(setId: string, patch: StatePatchOperation): void {
    let s = this.sets.get(setId);
    if (!s) {
      s = {
        set_id: setId,
        item_ids: [],
        next_page_token: '',
        is_loading: false,
        has_more: false,
        total_count: 0,
        resource_id: '',
      };
      this.sets.set(setId, s);
    }

    const op = String(patch.op).toLowerCase();
    const ids =
      patch.entity_ids ||
      (patch.value
        ? Array.isArray(patch.value)
          ? patch.value
          : [String(patch.value)]
        : []);

    switch (op) {
      case 'add':
      case 'patch_op_add':
        s.item_ids.push(...ids);
        break;
      case 'remove':
      case 'patch_op_remove':
        s.item_ids = s.item_ids.filter((id) => !ids.includes(id));
        break;
      case 'replace':
      case 'patch_op_replace':
        s.item_ids = ids;
        break;
      case 'move':
      case 'patch_op_move': {
        const fromPath = patch.from_path;
        if (fromPath && ids.length > 0) {
          const fromIdx = s.item_ids.indexOf(fromPath);
          if (fromIdx !== -1) {
            s.item_ids.splice(fromIdx, 1);
            s.item_ids.push(...ids);
          }
        }
        break;
      }
    }
    this.notifySet(setId, s);
  }

  public subscribeSet(
    setId: string,
    callback: (set: EntitySet) => void,
  ): () => void {
    if (this.customDriver) {
      return this.customDriver.subscribeSet(setId, (s) => {
        if (s) callback(s);
      });
    }
    if (!this.setListeners.has(setId)) {
      this.setListeners.set(setId, new Set());
    }
    const set = this.setListeners.get(setId)!;
    set.add(callback);

    return () => {
      set.delete(callback);
      if (set.size === 0) {
        this.setListeners.delete(setId);
      }
    };
  }

  public getHydratedSetItems(setId: string): any[] {
    const s = this.sets.get(setId);
    if (!s) return [];
    const items: any[] = [];
    // Set members are canonical `type:id` record keys (STATE_SEMANTICS.md §4).
    for (const key of s.item_ids) {
      const record = this.records.get(key);
      if (record && record.fields) {
        items.push({...record.fields});
      } else {
        items.push({id: key.slice(key.indexOf(':') + 1)});
      }
    }
    return items;
  }

  private notifySet(setId: string, s: EntitySet): void {
    const subs = this.setListeners.get(setId);
    if (subs) {
      for (const cb of subs) {
        try {
          cb(s);
        } catch (e) {
          console.debug(
            '🧬 [Aether Entities]',
            `[Aether Entities] Set listener error on "${setId}":`,
            e,
          );
        }
      }
    }

    const win = typeof window !== 'undefined' ? (window as any) : null;
    if (win?.Aether?.applyStateUpdate && isRuntimeRouteTrusted(win)) {
      const hydrated = this.getHydratedSetItems(setId);
      win.Aether.applyStateUpdate({
        [`entity_sets.${setId}`]: hydrated,
        [setId]: hydrated,
      });
    }
  }

  private notifyContainingSets(entityKey: string): void {
    for (const [setId, s] of this.sets.entries()) {
      if (s.item_ids.includes(entityKey)) {
        this.notifySet(setId, s);
      }
    }
  }

  public deleteEntity(entityKey: string): void {
    const existed = this.records.delete(entityKey);
    if (!existed) return;
    const recordListeners = this.listeners.get(entityKey);
    if (recordListeners) {
      for (const listener of recordListeners) {
        try {
          listener(undefined as any, []);
        } catch (e) {
          console.debug(
            '🧬 [Aether Entities]',
            `[Aether Entities] Listener error on "${entityKey}":`,
            e,
          );
        }
      }
    }
    this.notifyContainingSets(entityKey);
    this.refreshEntityBindings();
  }

  public setEntity<T = any>(
    entityType: string,
    id: string,
    fields: Partial<T>,
  ): EntityRecord<T> {
    const key = this.formatKey(entityType, id);
    fields = this.rebaseServerFields(
      key,
      entityType,
      id,
      fields as Record<string, any>,
    ) as Partial<T>;
    let record = this.records.get(key);
    const changedFields: string[] = [];

    if (!record) {
      const created: EntityRecord = {
        id,
        entity_type: entityType,
        fields: {...fields} as Record<string, any>,
        version: 1,
      };
      record = created;
      this.records.set(key, created);
      changedFields.push(...Object.keys(fields));
    } else {
      record.version += 1;
      const targetFields = record.fields as any;
      for (const [k, v] of Object.entries(fields)) {
        if (targetFields[k] !== v) {
          targetFields[k] = v;
          changedFields.push(k);
        }
      }
    }

    this.notify(key, record, changedFields);
    this.notifyContainingSets(key);
    this.refreshEntityBindings();
    return record as EntityRecord<T>;
  }

  /**
   * Rebases a server write of `incoming` to `key` under the record's pending
   * optimistic edits (rollback frames that captured `key`) and returns the
   * fields to write to the live record.
   *
   * A field a pending edit changed -- it differs from the oldest frame's
   * snapshot, the record before every pending edit -- keeps its optimistic
   * value; the server value goes into that snapshot, so a rollback restores
   * the server's current value rather than a stale one. Every other field is
   * the server's: it is written live and into every frame's snapshot. Mirrors
   * `EntityArena::rebase_server_fields` in core/src/entity_arena.rs.
   */
  private rebaseServerFields(
    key: string,
    entityType: string,
    id: string,
    incoming: Record<string, any>,
  ): Record<string, any> {
    if (this.applyingOptimistic) return incoming;
    const frames = this.rollbackStack.framesWithEntity(key);
    if (frames.length === 0) return incoming;
    const oldest = frames[0];
    const base = oldest.entities.get(key) ?? null;
    const live = this.records.get(key);
    const liveFields = (live?.fields ?? {}) as Record<string, any>;
    const edited = (f: string) =>
      live !== undefined &&
      (base === null
        ? f in liveFields
        : liveFields[f] !== (base.fields as Record<string, any>)[f]);

    const pending: Record<string, any> = {};
    const server: Record<string, any> = {};
    for (const [f, v] of Object.entries(incoming)) {
      if (edited(f)) pending[f] = v;
      else server[f] = v;
    }
    if (base === null) {
      // The record did not exist before the pending edit created it; it does
      // on the server now, so a rollback restores that.
      oldest.entities.set(key, {
        id,
        entity_type: entityType,
        fields: {},
        version: 0,
      });
    }
    for (const frame of frames) {
      const snap = frame.entities.get(key);
      if (!snap) continue;
      Object.assign(snap.fields as Record<string, any>, server);
      if (frame === oldest) {
        Object.assign(snap.fields as Record<string, any>, pending);
      }
    }
    return server;
  }

  public updateEntity<T = any>(
    entityKey: string,
    mutator: EntityMutatorFn<T>,
  ): void {
    const record = this.records.get(entityKey);
    if (!record) {
      console.debug(
        '🧬 [Aether Entities]',
        `Cannot update non-existent entity "${entityKey}"`,
      );
      return;
    }

    const prevFields = {...record.fields};
    const draft = {...record.fields};
    const res = mutator(draft as T);
    const nextFields = (res !== undefined && res !== null ? res : draft) as any;

    const changedFields: string[] = [];
    for (const k of Object.keys(nextFields)) {
      if (prevFields[k] !== nextFields[k]) {
        changedFields.push(k);
      }
    }

    if (changedFields.length > 0) {
      record.fields = nextFields;
      record.version += 1;
      this.notify(entityKey, record, changedFields);
      this.notifyContainingSets(entityKey);
      this.refreshEntityBindings();
    }
  }

  public patchEntity(entityKey: string, patch: StatePatchOperation): void {
    const op = String(patch.op || 'replace').toLowerCase();
    let fieldPath = patch.path ? patch.path.trim() : '';
    if (fieldPath.startsWith('/')) fieldPath = fieldPath.slice(1);
    if (fieldPath.startsWith('fields/')) fieldPath = fieldPath.slice(7);

    const hasProps =
      patch.entity_properties &&
      typeof patch.entity_properties === 'object' &&
      Object.keys(patch.entity_properties).length > 0;

    if (
      (op === 'remove' || op === 'patch_op_remove') &&
      !fieldPath &&
      !hasProps
    ) {
      this.deleteEntity(entityKey);
      return;
    }

    let record = this.records.get(entityKey);
    if (!record) {
      const parts = splitEntityKey(entityKey);
      if (!parts) return;
      const [type, id] = parts;
      record = {
        id,
        entity_type: type,
        fields: {},
        version: 0,
      };
      this.records.set(entityKey, record);
    }

    const changedFields: string[] = [];
    const fields = record.fields as any;
    const fromServer = (incoming: Record<string, any>) =>
      this.rebaseServerFields(
        entityKey,
        record!.entity_type,
        record!.id,
        incoming,
      );

    if (hasProps) {
      if (op === 'remove' || op === 'patch_op_remove') {
        for (const k of Object.keys(patch.entity_properties!)) {
          delete fields[k];
          changedFields.push(k);
        }
      } else {
        for (const [k, v] of Object.entries(
          fromServer(patch.entity_properties!),
        )) {
          fields[k] = v;
          changedFields.push(k);
        }
      }
    } else if (fieldPath) {
      switch (op) {
        case 'add':
        case 'patch_op_add':
        case 'replace':
        case 'patch_op_replace': {
          const live = fromServer({[fieldPath]: patch.value});
          if (fieldPath in live) {
            fields[fieldPath] = live[fieldPath];
            changedFields.push(fieldPath);
          }
          break;
        }
        case 'remove':
        case 'patch_op_remove': {
          delete fields[fieldPath];
          changedFields.push(fieldPath);
          break;
        }
      }
    }

    if (changedFields.length > 0) {
      record.version += 1;
      this.notify(entityKey, record, changedFields);
      this.notifyContainingSets(entityKey);
      this.refreshEntityBindings();
    }
  }

  public registerEntityBindings(
    bindings: Array<{stateKey: string; entityType: string; idExpr: string}>,
  ): void {
    const nextList = Array.isArray(bindings) ? bindings : [];
    const nextKeys = new Set(nextList.map((b) => b.stateKey));
    const win = typeof window !== 'undefined' ? (window as any) : null;
    const clearUpdates: Record<string, unknown> = {};
    for (const prev of this.entityBindings) {
      if (!nextKeys.has(prev.stateKey)) {
        clearUpdates[prev.stateKey] = null;
        const fields = this.projectedFields.get(prev.stateKey);
        if (fields) {
          for (const f of fields) {
            clearUpdates[`${prev.stateKey}.${f}`] = null;
          }
          this.projectedFields.delete(prev.stateKey);
        }
      }
    }
    this.entityBindings = nextList.map((b) => ({
      stateKey: String(b.stateKey || ''),
      entityType: String(b.entityType || ''),
      idExpr: String(b.idExpr || ''),
    }));
    if (Object.keys(clearUpdates).length > 0) {
      win?.Aether?.applyStateUpdate?.(clearUpdates);
    }
    this.refreshEntityBindings();
  }

  public refreshEntityBindings(): void {
    if (this.refreshingBindings || this.entityBindings.length === 0) return;
    const win = typeof window !== 'undefined' ? (window as any) : null;
    if (!win?.Aether) return;
    this.refreshingBindings = true;
    try {
      const trusted = isRuntimeRouteTrusted(win);
      const liveState = win.Aether._liveState ?? win.Aether.state ?? {};
      const manifest = win[AE.EXPANDO_EXPR_MANIFEST] || {};
      const updates: Record<string, unknown> = {};

      for (const b of this.entityBindings) {
        if (!b.stateKey || !b.entityType || b.entityType.includes(':')) {
          continue;
        }
        let resolvedId = '';
        if (trusted) {
          const fn = manifest[b.idExpr];
          if (typeof fn === 'function') {
            try {
              const raw = fn(win.Aether.state ?? liveState, {}, win.Aether);
              if (raw !== undefined && raw !== null) {
                resolvedId = String(raw);
              }
            } catch (_) {
              resolvedId = '';
            }
          }
        }
        const rec =
          trusted && resolvedId && !resolvedId.includes(':')
            ? this.getEntity(b.entityType, resolvedId)
            : undefined;
        const prevFields =
          this.projectedFields.get(b.stateKey) ?? new Set<string>();
        const nextFields = new Set<string>();

        if (rec && rec.fields && typeof rec.fields === 'object') {
          const projected: Record<string, unknown> = {
            ...rec.fields,
            version: rec.version,
          };
          for (const [k, v] of Object.entries(projected)) {
            nextFields.add(k);
            const dotKey = `${b.stateKey}.${k}`;
            if (liveState[dotKey] !== v) {
              updates[dotKey] = v;
            }
          }
          for (const oldKey of prevFields) {
            if (!nextFields.has(oldKey)) {
              const dotKey = `${b.stateKey}.${oldKey}`;
              if (
                liveState[dotKey] !== null &&
                liveState[dotKey] !== undefined
              ) {
                updates[dotKey] = null;
              }
            }
          }
          updates[b.stateKey] = projected;
          this.projectedFields.set(b.stateKey, nextFields);
        } else {
          for (const oldKey of prevFields) {
            const dotKey = `${b.stateKey}.${oldKey}`;
            if (liveState[dotKey] !== null && liveState[dotKey] !== undefined) {
              updates[dotKey] = null;
            }
          }
          if (liveState[b.stateKey] !== null) {
            updates[b.stateKey] = null;
          }
          this.projectedFields.set(b.stateKey, nextFields);
        }
      }

      if (Object.keys(updates).length > 0) {
        win.Aether.applyStateUpdate?.(updates);
      }
    } finally {
      this.refreshingBindings = false;
    }
  }

  public subscribeEntity<T = Record<string, any>>(
    entityKey: string,
    listener: (
      record: EntityRecord<T> | undefined,
      changedFields: string[],
    ) => void,
  ): () => void {
    if (this.customDriver) {
      return this.customDriver.subscribeEntity(entityKey, listener);
    }
    return this.subscribe(entityKey, (rec, changed) =>
      listener(rec as EntityRecord<T>, changed),
    );
  }

  public subscribe(
    entityKey: string,
    callback: (record: EntityRecord, changedFields: string[]) => void,
  ): () => void {
    if (this.customDriver) {
      return this.customDriver.subscribeEntity(entityKey, (rec, changed) => {
        if (rec) callback(rec, changed);
      });
    }
    if (!this.listeners.has(entityKey)) {
      this.listeners.set(entityKey, new Set());
    }
    const set = this.listeners.get(entityKey)!;
    set.add(callback);

    return () => {
      set.delete(callback);
      if (set.size === 0) {
        this.listeners.delete(entityKey);
      }
    };
  }

  public subscribeField(
    entityKey: string,
    field: string,
    callback: (val: any) => void,
  ): () => void {
    const fullKey = `${entityKey}.${field}`;
    if (!this.fieldListeners.has(fullKey)) {
      this.fieldListeners.set(fullKey, new Set());
    }
    const set = this.fieldListeners.get(fullKey)!;
    set.add(callback);

    return () => {
      set.delete(callback);
      if (set.size === 0) {
        this.fieldListeners.delete(fullKey);
      }
    };
  }

  public merge(entitiesMap: Record<string, any>): void {
    if (!entitiesMap || typeof entitiesMap !== 'object') return;
    for (const [key, val] of Object.entries(entitiesMap)) {
      if (val && typeof val === 'object') {
        const parts = splitEntityKey(key);
        if (parts) this.setEntity(parts[0], parts[1], val);
      }
    }
  }

  public getAll(): Record<string, EntityRecord> {
    const result: Record<string, EntityRecord> = {};
    for (const [k, v] of this.records.entries()) {
      result[k] = v;
    }
    return result;
  }

  public entityCount(): number {
    return this.records.size;
  }

  public setCount(): number {
    return this.sets.size;
  }

  public rollbackStackSize(): number {
    return this.rollbackStack.size();
  }

  /**
   * Clears all records, sets, and pending optimistic rollback frames
   * (`STATE_SEMANTICS.md` §22 Rule 4: atomic account-change reset).
   */
  public clear(): void {
    const recordKeys = Array.from(this.records.keys());
    const setIds = Array.from(this.sets.keys());
    this.records.clear();
    this.sets.clear();
    this.rollbackStack.clear();

    const win = typeof window !== 'undefined' ? (window as any) : null;
    const live = win?.Aether?._liveState ?? win?.Aether?.state;
    if (live && typeof live === 'object') {
      for (const setId of setIds) {
        delete live[`entity_sets.${setId}`];
      }
      if (live.entity_sets && typeof live.entity_sets === 'object') {
        for (const setId of setIds) {
          delete live.entity_sets[setId];
        }
      }
    }

    for (const key of recordKeys) {
      const recordListeners = this.listeners.get(key);
      if (recordListeners) {
        for (const listener of recordListeners) {
          try {
            listener(undefined as any, []);
          } catch (_) {}
        }
      }
    }
    for (const setId of setIds) {
      const subs = this.setListeners.get(setId);
      if (subs) {
        const emptySet: EntitySet = {
          set_id: setId,
          item_ids: [],
          is_loading: false,
          has_more: false,
        };
        for (const cb of subs) {
          try {
            cb(emptySet);
          } catch (_) {}
        }
      }
    }
    this.refreshEntityBindings();
  }

  private notify(
    entityKey: string,
    record: EntityRecord,
    changedFields: string[],
  ): void {
    console.debug(
      '🧬 [Aether Entities]',
      `Entity "${entityKey}" v${record.version} changed fields:`,
      changedFields,
    );

    const recordListeners = this.listeners.get(entityKey);
    if (recordListeners) {
      for (const listener of recordListeners) {
        try {
          listener(record, changedFields);
        } catch (e) {
          console.debug(
            '🧬 [Aether Entities]',
            `[Aether Entities] Listener error on "${entityKey}":`,
            e,
          );
        }
      }
    }

    for (const field of changedFields) {
      const fullKey = `${entityKey}.${field}`;
      const fieldSubs = this.fieldListeners.get(fullKey);
      if (fieldSubs) {
        const val = (record.fields as any)[field];
        for (const sub of fieldSubs) {
          try {
            sub(val);
          } catch (e) {
            console.debug(
              '🧬 [Aether Entities]',
              `[Aether Entities] Field listener error on "${fullKey}":`,
              e,
            );
          }
        }
      }
    }
  }
}

export const normalizedEntityStore = new NormalizedEntityStore();

export type EntityUpdaterFn<T = Record<string, any>> = (
  fieldsOrUpdater: Partial<T> | ((prev: T) => Partial<T>),
  options?: {rollbackId?: string},
) => void;
export type EntityRemoverFn = (options?: {rollbackId?: string}) => void;

/**
 * useEntity hook returning `[entityValue, updateEntity, removeEntity]` for a
 * normalized `(entityType, id)` record without issuing a network request.
 */
export function useEntity<T extends Record<string, any> = Record<string, any>>(
  entityType: string,
  id: string,
): [
  (T & {readonly version: number}) | null,
  EntityUpdaterFn<T>,
  EntityRemoverFn,
] {
  const entityKey = typedEntityKey(entityType, id);
  const noopUpdater: EntityUpdaterFn<T> = () => {};
  const noopRemover: EntityRemoverFn = () => {};
  if (entityKey === null || !isRuntimeRouteTrusted()) {
    return [null, noopUpdater, noopRemover];
  }

  console.debug('🧬 [Aether Entities]', `useEntity attached to "${entityKey}"`);

  const updateEntity: EntityUpdaterFn<T> = (
    fieldsOrUpdater: Partial<T> | ((prev: T) => Partial<T>),
    options?: {rollbackId?: string},
  ) => {
    if (!isRuntimeRouteTrusted()) return;
    const currentRec = normalizedEntityStore.getEntity<T>(entityType, id);
    const resolvedFields =
      typeof fieldsOrUpdater === 'function'
        ? fieldsOrUpdater((currentRec?.fields ?? ({} as T)) as T)
        : fieldsOrUpdater;
    if (!resolvedFields || typeof resolvedFields !== 'object') return;
    normalizedEntityStore.applyPatches([
      {
        kind: 'merge',
        entityType,
        id,
        fields: {...resolvedFields} as Record<string, unknown>,
        ...(options?.rollbackId ? {rollbackId: options.rollbackId} : {}),
      },
    ]);
  };

  const removeEntity: EntityRemoverFn = (options?: {rollbackId?: string}) => {
    if (!isRuntimeRouteTrusted()) return;
    normalizedEntityStore.applyPatches([
      {
        kind: 'delete',
        entityType,
        id,
        ...(options?.rollbackId ? {rollbackId: options.rollbackId} : {}),
      },
    ]);
  };

  const record = normalizedEntityStore.getEntity<T>(entityType, id);
  if (!record) {
    return [null, updateEntity, removeEntity];
  }

  const readOnlyProxy = new Proxy({} as T & {readonly version: number}, {
    get(_target, prop: string | symbol) {
      if (typeof prop === 'symbol') return undefined;
      if (!isRuntimeRouteTrusted()) return undefined;
      const propStr = String(prop);

      if (propStr === '__entity_key') return entityKey;
      if (propStr === '__entity_type') return entityType;
      if (propStr === '__entity_id') return id;
      if (propStr === 'version' || propStr === '__version') {
        return normalizedEntityStore.getEntity(entityType, id)?.version ?? 0;
      }

      const current = normalizedEntityStore.getEntity<T>(entityType, id);
      return current?.fields ? (current.fields as any)[propStr] : undefined;
    },
    set(_target, prop: string | symbol) {
      console.warn(
        `[Aether Entities] Direct property assignment on useEntity("${entityType}", "${id}").${String(prop)} is not supported; use updateEntity({...}) instead.`,
      );
      return false;
    },
  });

  return [readOnlyProxy, updateEntity, removeEntity];
}

/**
 * useEntitySet hook providing reactive access to an ordered collection of entity IDs.
 * Supports auto-fetching remote datasets with fetchUrl and normalizing items into the entity store.
 */
export function useEntitySet(
  setId: string,
  options: {
    initialIds?: string[];
    fetchUrl?: string;
    entityType?: string;
    staleTimeMs?: number;
  } = {},
): [
  any[],
  {
    fetchNextPage: () => void;
    isRefreshing: boolean;
    hasMore: boolean;
    loading: boolean;
    error: any;
    refetch: () => void;
  },
] {
  console.debug(
    '🧬 [Aether Entities]',
    `useEntitySet attached to set "${setId}"`,
    options,
  );
  // Rows are keyed `entityType:id`; there is no default type.
  const entityType = options.entityType;
  if (!entityType || entityType.includes(':')) {
    throw new Error(
      `useEntitySet("${setId}") needs an entityType option (a type name without ':'), ` +
        'e.g. useEntitySet("feed", {fetchUrl, entityType: "post"})',
    );
  }
  const win = typeof window !== 'undefined' ? (window as any) : {};
  const trusted = isRuntimeRouteTrusted(win);
  let s = trusted ? normalizedEntityStore.getSet(setId) : undefined;

  const performFetch = async () => {
    if (!options.fetchUrl || !isRuntimeRouteTrusted(win)) return;
    console.debug(
      '🧬 [Aether Entities]',
      `Fetching remote dataset for "${setId}" from: ${options.fetchUrl}`,
    );
    if (win.Aether?.state) {
      win.Aether.state[`${setId}_loading`] = true;
      win.Aether.state[`${setId}_error`] = null;
    }
    normalizedEntityStore.setSet(setId, {is_loading: true});

    try {
      const fetchFn = win.Aether?.fetch || fetch;
      const targetUrl = options.fetchUrl.startsWith('/_aether/api/')
        ? options.fetchUrl
        : appAssetUrl(options.fetchUrl);
      const res = await fetchFn(targetUrl);
      if (!res.ok) throw httpError(res.status);
      const data = await res.json();
      const rawItems: any[] = Array.isArray(data)
        ? data
        : data.items || data.data || data.results || [];
      const itemIds: string[] = [];

      for (const item of rawItems) {
        const itemId = String(
          item.id || item._id || item.key || `item_${itemIds.length + 1}`,
        );
        const key = typedEntityKey(entityType, itemId);
        if (key === null) continue;
        itemIds.push(key);
        normalizedEntityStore.setEntity(entityType, itemId, item);
      }

      normalizedEntityStore.setSet(setId, {
        item_ids: itemIds,
        is_loading: false,
        has_more: false,
      });

      if (win.Aether?.state) {
        win.Aether.state[`entity_sets.${setId}`] = rawItems;
        win.Aether.state[setId] = rawItems;
        win.Aether.state[`${setId}_loading`] = false;
      }
      console.debug(
        '🧬 [Aether Entities]',
        `Ingested ${itemIds.length} normalized entities into set "${setId}"`,
      );
    } catch (err: any) {
      const msg = actionFailure(err).message;
      console.debug(
        '🧬 [Aether Entities]',
        `Failed to load dataset for set "${setId}":`,
        msg,
      );
      normalizedEntityStore.setSet(setId, {is_loading: false});
      if (win.Aether?.state) {
        win.Aether.state[`${setId}_loading`] = false;
        win.Aether.state[`${setId}_error`] = msg;
      }
    }
  };

  if (trusted && !s) {
    if (options.initialIds) {
      s = normalizedEntityStore.setSet(setId, {item_ids: options.initialIds});
    } else if (options.fetchUrl) {
      performFetch();
      s = normalizedEntityStore.getSet(setId);
    }
  }

  const itemKeys: string[] = !trusted
    ? []
    : s?.item_ids ||
      (Array.isArray(win.Aether?.state?.[setId])
        ? win.Aether.state[setId].map((x: any) => `${entityType}:${x.id || x}`)
        : []);
  const items = itemKeys.map((key: string) => {
    const id = key.slice(key.indexOf(':') + 1);
    const rec = normalizedEntityStore.getEntityByKey(key);
    return rec?.fields
      ? {id, ...rec.fields}
      : win.Aether?.state?.[setId]?.find((x: any) => x.id === id) || {id};
  });

  return [
    items,
    {
      fetchNextPage: () => {},
      isRefreshing:
        s?.is_loading || Boolean(win.Aether?.state?.[`${setId}_loading`]),
      loading:
        s?.is_loading || Boolean(win.Aether?.state?.[`${setId}_loading`]),
      error: win.Aether?.state?.[`${setId}_error`] || null,
      hasMore: s?.has_more ?? false,
      refetch: performFetch,
    },
  ];
}

/**
 * Scans the DOM tree for elements decorated with `ae-bind` (e.g. `text:entity:post:101.title`)
 * or `ae-entity` and binds them directly to NormalizedEntityStore with zero virtual DOM overhead.
 */
export function scanAndBindEntities(root: Element | Document = document): void {
  if (!isRuntimeRouteTrusted()) return;
  // 1. Scan standard ae-bind attributes referencing entity:
  const boundElements = root.querySelectorAll?.(`[${AE.ATTR_BIND}]`) ?? [];
  boundElements.forEach((el) => {
    const bindAttr = el.getAttribute(AE.ATTR_BIND);
    if (!bindAttr || !bindAttr.includes('entity:')) return;

    // Pattern: "targetProp:entity:entityType:id.field" or "entity:entityType:id.field"
    // e.g. "text:entity:post:101.title", "checked:entity:post:101.is_liked", "src:entity:user:88.avatar"
    const parts = bindAttr.split(':');
    let targetProp = 'text';
    let entityKey = '';
    let fieldName = '';

    if (parts.length >= 4) {
      targetProp = parts[0];
      const entityType = parts[2];
      const idAndField = parts.slice(3).join(':');
      if (idAndField.includes('.')) {
        const [id, ...restField] = idAndField.split('.');
        entityKey = `${entityType}:${id}`;
        fieldName = restField.join('.');
      } else {
        entityKey = `${entityType}:${idAndField}`;
        fieldName = 'value';
      }
    } else if (parts.length === 3 && parts[0] === 'entity') {
      const entityType = parts[1];
      const idAndField = parts[2];
      if (idAndField.includes('.')) {
        const [id, ...restField] = idAndField.split('.');
        entityKey = `${entityType}:${id}`;
        fieldName = restField.join('.');
      } else {
        entityKey = `${entityType}:${idAndField}`;
        fieldName = 'value';
      }
    }

    if (entityKey && fieldName) {
      bindElementField(el as HTMLElement, entityKey, fieldName, targetProp);
    }
  });
}

function bindElementField(
  el: HTMLElement,
  entityKey: string,
  fieldName: string,
  targetProp: string,
): void {
  if (SECURITY_HANDLER_ATTRIBUTE.test(targetProp)) return;
  if (!isRuntimeRouteTrusted()) return;
  const updateDom = (val: any) => {
    if (!isRuntimeRouteTrusted()) return;
    let displayVal = val !== undefined && val !== null ? String(val) : '';
    if (targetProp === 'text' || targetProp === 'value') {
      if (
        el.tagName === 'INPUT' ||
        el.tagName === 'TEXTAREA' ||
        el.tagName === 'SELECT'
      ) {
        if ((el as HTMLInputElement).value !== displayVal) {
          (el as HTMLInputElement).value = displayVal;
        }
      } else {
        if (el.textContent !== displayVal) {
          el.textContent = displayVal;
        }
      }
    } else if (targetProp === 'checked') {
      (el as HTMLInputElement).checked = Boolean(val);
    } else if (targetProp === 'class') {
      if (val) {
        el.classList.add(fieldName);
      } else {
        el.classList.remove(fieldName);
      }
    } else {
      if (
        SECURITY_URL_ATTRIBUTES.test(targetProp) &&
        displayVal &&
        !isSafeBoundUrl(el, targetProp, displayVal)
      ) {
        displayVal = AE.SECURITY_URL_INVALID;
      }
      el.setAttribute(targetProp, trustedAttrValue(el, targetProp, displayVal));
    }
  };

  // Initial populate from existing entity record if present
  const current = normalizedEntityStore.getEntityByKey(entityKey);
  if (current?.fields && (current.fields as any)[fieldName] !== undefined) {
    updateDom((current.fields as any)[fieldName]);
  }

  // Subscribe for continuous reactive updates
  normalizedEntityStore.subscribeField(entityKey, fieldName, updateDom);
}

export function initEntities(ctx?: any): void {
  const win = typeof window !== 'undefined' ? (window as any) : {};
  win.Aether = win.Aether ?? {};
  win.Aether.entities = normalizedEntityStore;
  win.Aether.useEntity = useEntity;
  win.Aether.useEntitySet = useEntitySet;
  win.Aether.scanAndBindEntities = scanAndBindEntities;
  win.Aether.registerEntityBindings = (
    bindings: Array<{stateKey: string; entityType: string; idExpr: string}>,
  ) => normalizedEntityStore.registerEntityBindings(bindings);
  win.Aether.refreshEntityBindings = () =>
    normalizedEntityStore.refreshEntityBindings();

  if (!win.__ae_entity_bindings_listener_init) {
    win.__ae_entity_bindings_listener_init = true;
    win.Aether.stateChangeListeners = win.Aether.stateChangeListeners ?? [];
    win.Aether.stateChangeListeners.push(() => {
      normalizedEntityStore.refreshEntityBindings();
    });
  }

  if (Array.isArray(win.__ae_entity_bindings)) {
    normalizedEntityStore.registerEntityBindings(win.__ae_entity_bindings);
  }

  // Bootstrap initial entities from window.__AE_ENTITIES__ or <script id="__AE_ENTITIES__">
  if (isRuntimeRouteTrusted(win)) {
    const initEntitiesEl =
      typeof document !== 'undefined'
        ? document.getElementById(AE.ID_ENTITIES) ||
          (ctx as Element)?.querySelector?.(`#${AE.ID_ENTITIES}`)
        : null;
    const initialEntities =
      win[AE.ID_ENTITIES] ||
      (initEntitiesEl?.textContent
        ? JSON.parse(initEntitiesEl.textContent)
        : null);

    if (initialEntities) {
      normalizedEntityStore.setInitialEntities(initialEntities);
      const count = Object.keys(initialEntities).length;
      if (count > 0) {
        console.debug(
          '🧬 [Aether Entities]',
          `Ingested ${count} initial normalized entities from payload`,
        );
      }
    }
  }

  if (typeof document !== 'undefined') {
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', () =>
        scanAndBindEntities(document),
      );
    } else {
      scanAndBindEntities(document);
    }
  }
}

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  const entitiesPlugin = {
    name: 'entities',
    store: normalizedEntityStore,
    // The name state.ts (entity / set patch operations) and rpc.ts (array
    // resource bodies) look the store up by. Without it both were silently
    // skipped.
    normalizedEntityStore,
    useEntity,
    useEntitySet,
    scanAndBindEntities,
    init: initEntities,
  };
  win.AetherPlugins.entities = entitiesPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('entities', entitiesPlugin);
  }
  initEntities();
}
