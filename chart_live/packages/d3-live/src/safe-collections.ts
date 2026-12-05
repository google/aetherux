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

/**
 * GC-safe Map/Set/WeakMap/WeakSet and D3-compatible InternMap/InternSet implementations
 * avoiding embedded JS engine Map iterator and WeakMap sweep hazards.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

const OID_SYM = Symbol('d3_oid');
let nextObjectId = 1;
const frozenObjects: object[] = [];
const symbolIds: symbol[] = [];

function getObjectId(obj: object): number {
  const existing = (obj as Record<symbol, number | undefined>)[OID_SYM];
  if (existing !== undefined) return existing;
  if (Object.isExtensible(obj)) {
    const id = nextObjectId++;
    Object.defineProperty(obj, OID_SYM, {
      value: id,
      enumerable: false,
      configurable: true,
      writable: false,
    });
    return id;
  }
  let fIdx = frozenObjects.indexOf(obj);
  if (fIdx < 0) {
    fIdx = frozenObjects.length;
    frozenObjects.push(obj);
  }
  return -(fIdx + 1);
}

function hashTableKey(rawKey: unknown, intern: boolean): string {
  const k =
    intern &&
    rawKey !== null &&
    typeof rawKey === 'object' &&
    typeof (rawKey as {valueOf?: unknown}).valueOf === 'function'
      ? (rawKey as {valueOf(): unknown}).valueOf()
      : rawKey;
  if (typeof k === 'string') return `s:${k}`;
  if (typeof k === 'number') {
    return Number.isNaN(k) ? 'n:NaN' : `n:${k === 0 ? 0 : k}`;
  }
  if (typeof k === 'boolean') return k ? 'b:1' : 'b:0';
  if (k === undefined) return 'u:';
  if (k === null) return 'l:';
  if (typeof k === 'bigint') return `g:${k.toString()}`;
  if (typeof k === 'symbol') {
    let idx = symbolIds.indexOf(k);
    if (idx < 0) {
      idx = symbolIds.length;
      symbolIds.push(k);
    }
    return `y:${idx}`;
  }
  return `o:${getObjectId(k as object)}`;
}

/** Non-enumerable symbol-backed WeakMap avoiding embedded JS engine WeakMapBox sweep bugs. */
export class SafeWeakMap<K extends object = object, V = unknown> {
  private readonly slotSym = Symbol('d3_wm');
  private readonly frozenEntries: Array<[K, V]> = [];

  constructor(entries?: Iterable<readonly [K, V]> | null) {
    if (entries) {
      for (const pair of entries) {
        if (pair) this.set(pair[0], pair[1]);
      }
    }
  }

  get(key: K): V | undefined {
    if (
      (typeof key !== 'object' && typeof key !== 'function') ||
      key === null
    ) {
      return undefined;
    }
    if (Object.prototype.hasOwnProperty.call(key, this.slotSym)) {
      return (key as Record<symbol, V>)[this.slotSym];
    }
    const hit = this.frozenEntries.find(([k]) => k === key);
    return hit ? hit[1] : undefined;
  }

  has(key: K): boolean {
    if (
      (typeof key !== 'object' && typeof key !== 'function') ||
      key === null
    ) {
      return false;
    }
    if (Object.prototype.hasOwnProperty.call(key, this.slotSym)) return true;
    return this.frozenEntries.some(([k]) => k === key);
  }

  set(key: K, value: V): this {
    if (
      (typeof key !== 'object' && typeof key !== 'function') ||
      key === null
    ) {
      throw new TypeError('Invalid value used as weak map key');
    }
    if (Object.isExtensible(key)) {
      Object.defineProperty(key, this.slotSym, {
        value,
        enumerable: false,
        configurable: true,
        writable: true,
      });
    } else {
      const idx = this.frozenEntries.findIndex(([k]) => k === key);
      if (idx >= 0) this.frozenEntries[idx][1] = value;
      else this.frozenEntries.push([key, value]);
    }
    return this;
  }

  delete(key: K): boolean {
    if (
      (typeof key !== 'object' && typeof key !== 'function') ||
      key === null
    ) {
      return false;
    }
    if (Object.prototype.hasOwnProperty.call(key, this.slotSym)) {
      delete (key as Record<symbol, unknown>)[this.slotSym];
      return true;
    }
    const idx = this.frozenEntries.findIndex(([k]) => k === key);
    if (idx >= 0) {
      this.frozenEntries.splice(idx, 1);
      return true;
    }
    return false;
  }
}

/** Non-enumerable symbol-backed WeakSet avoiding embedded JS engine WeakMapBox sweep bugs. */
export class SafeWeakSet<T extends object = object> {
  private readonly inner = new SafeWeakMap<T, true>();

  constructor(values?: Iterable<T> | null) {
    if (values) {
      for (const v of values) this.add(v);
    }
  }

  add(value: T): this {
    this.inner.set(value, true);
    return this;
  }

  has(value: T): boolean {
    return this.inner.has(value);
  }

  delete(value: T): boolean {
    return this.inner.delete(value);
  }
}

interface TableSlot<K, V> {
  hash: string;
  key: K;
  value: V;
  alive: boolean;
}

class KeyedTable<K, V> {
  private slots: Array<TableSlot<K, V>> = [];
  private index: Record<string, number> = Object.create(null) as Record<
    string,
    number
  >;
  private liveCount = 0;

  constructor(private readonly intern: boolean) {}

  get size(): number {
    return this.liveCount;
  }

  get(key: K): V | undefined {
    const idx = this.index[hashTableKey(key, this.intern)];
    return idx === undefined ? undefined : this.slots[idx].value;
  }

  has(key: K): boolean {
    return this.index[hashTableKey(key, this.intern)] !== undefined;
  }

  set(key: K, value: V): void {
    const h = hashTableKey(key, this.intern);
    const existing = this.index[h];
    if (existing !== undefined) {
      this.slots[existing].value = value;
      return;
    }
    this.index[h] = this.slots.length;
    this.slots.push({hash: h, key, value, alive: true});
    this.liveCount += 1;
  }

  delete(key: K): boolean {
    const h = hashTableKey(key, this.intern);
    const idx = this.index[h];
    if (idx === undefined) return false;
    delete this.index[h];
    const slot = this.slots[idx];
    slot.alive = false;
    (slot as {value: unknown}).value = undefined;
    this.liveCount -= 1;
    if (this.slots.length > 32 && this.liveCount * 2 < this.slots.length) {
      this.compact();
    }
    return true;
  }

  clear(): void {
    this.slots = [];
    this.index = Object.create(null) as Record<string, number>;
    this.liveCount = 0;
  }

  keysArray(): K[] {
    const out: K[] = [];
    for (let i = 0; i < this.slots.length; i++) {
      if (this.slots[i].alive) out.push(this.slots[i].key);
    }
    return out;
  }

  valuesArray(): V[] {
    const out: V[] = [];
    for (let i = 0; i < this.slots.length; i++) {
      if (this.slots[i].alive) out.push(this.slots[i].value);
    }
    return out;
  }

  entriesArray(): Array<[K, V]> {
    const out: Array<[K, V]> = [];
    for (let i = 0; i < this.slots.length; i++) {
      const s = this.slots[i];
      if (s.alive) out.push([s.key, s.value]);
    }
    return out;
  }

  private compact(): void {
    const nextSlots: Array<TableSlot<K, V>> = [];
    const nextIndex = Object.create(null) as Record<string, number>;
    for (let i = 0; i < this.slots.length; i++) {
      const s = this.slots[i];
      if (s.alive) {
        nextIndex[s.hash] = nextSlots.length;
        nextSlots.push(s);
      }
    }
    this.slots = nextSlots;
    this.index = nextIndex;
  }
}

/** Insertion-ordered map avoiding engine-native `Map` iterator GC locks in embedded JS runtimes. */
export class SafeMap<K = unknown, V = unknown> {
  private readonly table: KeyedTable<K, V>;

  constructor(entries?: Iterable<readonly [K, V]> | null, intern = false) {
    this.table = new KeyedTable<K, V>(intern);
    if (entries) {
      for (const pair of entries) {
        if (pair) this.set(pair[0], pair[1]);
      }
    }
  }

  get size(): number {
    return this.table.size;
  }

  get(key: K): V | undefined {
    return this.table.get(key);
  }

  has(key: K): boolean {
    return this.table.has(key);
  }

  set(key: K, value: V): this {
    this.table.set(key, value);
    return this;
  }

  delete(key: K): boolean {
    return this.table.delete(key);
  }

  clear(): void {
    this.table.clear();
  }

  keys(): IterableIterator<K> {
    return this.table.keysArray()[Symbol.iterator]();
  }

  values(): IterableIterator<V> {
    return this.table.valuesArray()[Symbol.iterator]();
  }

  entries(): IterableIterator<[K, V]> {
    return this.table.entriesArray()[Symbol.iterator]();
  }

  forEach(cb: (value: V, key: K, map: this) => void, thisArg?: unknown): void {
    for (const pair of this.table.entriesArray()) {
      cb.call(thisArg, pair[1], pair[0], this);
    }
  }

  [Symbol.iterator](): IterableIterator<[K, V]> {
    return this.entries();
  }
}

/** Insertion-ordered set avoiding engine-native `Set` iterator GC locks in embedded JS runtimes. */
export class SafeSet<T = unknown> {
  private readonly table: KeyedTable<T, T>;

  constructor(values?: Iterable<T> | null, intern = false) {
    this.table = new KeyedTable<T, T>(intern);
    if (values) {
      for (const v of values) this.add(v);
    }
  }

  get size(): number {
    return this.table.size;
  }

  has(value: T): boolean {
    return this.table.has(value);
  }

  add(value: T): this {
    if (!this.table.has(value)) {
      this.table.set(value, value);
    }
    return this;
  }

  delete(value: T): boolean {
    return this.table.delete(value);
  }

  clear(): void {
    this.table.clear();
  }

  values(): IterableIterator<T> {
    return this.table.valuesArray()[Symbol.iterator]();
  }

  keys(): IterableIterator<T> {
    return this.values();
  }

  entries(): IterableIterator<[T, T]> {
    const vals = this.table.valuesArray();
    const pairs: Array<[T, T]> = new Array(vals.length);
    for (let i = 0; i < vals.length; i++) pairs[i] = [vals[i], vals[i]];
    return pairs[Symbol.iterator]();
  }

  forEach(
    cb: (value: T, value2: T, set: this) => void,
    thisArg?: unknown,
  ): void {
    for (const v of this.table.valuesArray()) {
      cb.call(thisArg, v, v, this);
    }
  }

  [Symbol.iterator](): IterableIterator<T> {
    return this.values();
  }
}

/** Map normalizing object keys (such as `Date`) via `valueOf()` without subclassing built-in `Map`. */
export class InternMap<K = unknown, V = unknown> extends SafeMap<K, V> {
  constructor(entries?: Iterable<readonly [K, V]> | null) {
    super(entries, true);
  }
  // Own overrides, as on D3's InternMap, so surface probes see own methods even when Map is SafeMap.
  override get(key: K): V | undefined {
    return super.get(key);
  }
  override has(key: K): boolean {
    return super.has(key);
  }
  override set(key: K, value: V): this {
    return super.set(key, value);
  }
  override delete(key: K): boolean {
    return super.delete(key);
  }
}

/** Set normalizing object values via `valueOf()` without subclassing built-in `Set`. */
export class InternSet<T = unknown> extends SafeSet<T> {
  constructor(values?: Iterable<T> | null) {
    super(values, true);
  }
  override has(value: T): boolean {
    return super.has(value);
  }
  override add(value: T): this {
    return super.add(value);
  }
  override delete(value: T): boolean {
    return super.delete(value);
  }
}
