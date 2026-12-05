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
 * d3-timer and d3-transition on a virtual clock.
 *
 * Each document has its own clock, advanced only by the host (`step(dt)`), and one ordered
 * queue of timers. A frame advances the clock, then runs every due timer in creation order,
 * including timers created during the frame, as D3 does. Transitions are scheduled on the same
 * queue, so start / tick / end order and the values sampled at any time match D3.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {color} from 'd3-color';
import {interpolateNumber, interpolateRgb, interpolateString} from 'd3-interpolate';
import {getActiveDocument, type GroupList, registerTransitionHook, Selection} from './selection';
import {resolveEase} from './shims/resolve-ease';
import {VDocument, VNode} from './vdom';

// =============================================================================
// Virtual timers
// =============================================================================

type TimerCallback = (elapsed: number) => void;

interface TimerRecord {
  callback: TimerCallback | null;
  time: number;
  /** Counted in `hasTimers` (transition timers are tracked by tween declarations instead). */
  user: boolean;
}

interface Clock {
  now: number;
  /** The frame time while a frame runs (D3 freezes `now()` during a frame). */
  queue: TimerRecord[];
  flushing: boolean;
}

const CLOCKS = new WeakMap<object, Clock>();

function clockOf(doc: object): Clock {
  let c = CLOCKS.get(doc);
  if (!c) {
    c = {now: 0, queue: [], flushing: false};
    CLOCKS.set(doc, c);
  }
  return c;
}

function syncHasTimers(doc: VDocument): void {
  const any = clockOf(doc).queue.some((t) => t.user && t.callback);
  if (doc.hasTimers !== any) {
    doc.hasTimers = any;
    doc.markTreeDirty();
  }
}

export interface Timer {
  restart(callback: TimerCallback, delay?: number, time?: number): void;
  stop(): void;
}

function makeTimer(doc: VDocument, user: boolean): {rec: TimerRecord; api: Timer} {
  const clock = clockOf(doc);
  const rec: TimerRecord = {callback: null, time: 0, user};
  const api: Timer = {
    restart(callback, delay, time) {
      if (typeof callback !== 'function') throw new TypeError('callback is not a function');
      rec.time = (time == null ? clock.now : +time) + (delay == null ? 0 : +delay);
      if (!rec.callback || !clock.queue.includes(rec)) clock.queue.push(rec);
      rec.callback = callback;
      if (user) syncHasTimers(doc);
    },
    stop() {
      if (rec.callback) {
        rec.callback = null;
        if (user) syncHasTimers(doc);
      }
    },
  };
  return {rec, api};
}

/** `d3.now()`: the virtual frame time. */
export function now(): number {
  return clockOf(getActiveDocument()).now;
}

/** `d3.timer(callback, delay, time)`: calls back every frame with the time since it became active. */
export function timer(callback: TimerCallback, delay?: number, time?: number): Timer {
  const t = makeTimer(getActiveDocument(), true).api;
  t.restart(callback, delay, time);
  return t;
}

/** `d3.timeout(callback, delay, time)`: calls back once, with the time since it was scheduled. */
export function timeout(callback: TimerCallback, delay?: number, time?: number): Timer {
  const d = delay == null ? 0 : +delay;
  const t = timer((elapsed) => {
    t.stop();
    callback(elapsed + d);
  }, d, time);
  return t;
}

/** `d3.interval(callback, delay, time)`: calls back every `delay` ms with the total elapsed time. */
export function interval(callback: TimerCallback, delay?: number, time?: number): Timer {
  if (delay == null) return timer(callback, delay, time);
  const doc = getActiveDocument();
  const t = makeTimer(doc, true).api;
  const d = +delay;
  const t0 = time == null ? clockOf(doc).now : +time;
  let total = d;
  const tick = (elapsed: number) => {
    const e = elapsed + total;
    total += d;
    t.restart(tick, total, t0);
    callback(e);
  };
  t.restart(tick, d, t0);
  return t;
}

function flush(doc: VDocument): void {
  const clock = clockOf(doc);
  if (clock.flushing) return;
  clock.flushing = true;
  try {
    for (let i = 0; i < clock.queue.length; i++) {
      const rec = clock.queue[i];
      const cb = rec.callback;
      if (cb && clock.now >= rec.time) cb(clock.now - rec.time);
    }
  } finally {
    clock.queue = clock.queue.filter((r) => r.callback);
    clock.flushing = false;
  }
  syncHasTimers(doc);
}

/** `d3.timerFlush()`: runs every due timer now. */
export function timerFlush(): void {
  flush(getActiveDocument());
}

/** Advances `doc`'s clock by `dtMs` and runs one frame. Returns whether any timer ran. */
export function advanceClock(doc: VDocument, dtMs: number): boolean {
  const clock = clockOf(doc);
  clock.now += Math.max(0, +dtMs || 0);
  const had = clock.queue.some((r) => r.callback && clock.now >= r.time);
  flush(doc);
  syncTweenDeclarations(doc);
  return had;
}

// =============================================================================
// Transitions
// =============================================================================

const enum State {
  Created,
  Scheduled,
  Starting,
  Started,
  Running,
  Ending,
  Ended,
}

type Tween = {name: string; value: TweenFactory};
type TweenFactory = (this: VNode, d: unknown, i: number, group: GroupList) => ((this: VNode, t: number) => void) | null | undefined | void;
type Listener = (this: VNode, d: unknown, i: number, group: GroupList) => void;

interface Schedule {
  id: number;
  name: string;
  index: number;
  group: GroupList;
  time: number;
  delay: number;
  duration: number;
  ease: (t: number) => number;
  tween: Tween[];
  on: Map<string, Listener>;
  state: State;
  timer: Timer;
}

interface Timing {
  time: number;
  delay: number;
  duration: number;
  ease: (t: number) => number;
}

const SCHEDULES = Symbol('d3_transition');
let nextId = 0;

function schedulesOf(node: VNode, create = false): Map<number, Schedule> | undefined {
  const carrier = node as unknown as Record<symbol, Map<number, Schedule> | undefined>;
  let m = carrier[SCHEDULES];
  if (!m && create) {
    m = new Map();
    Object.defineProperty(node, SCHEDULES, {value: m, configurable: true, writable: true});
  }
  return m;
}

function emitEvent(s: Schedule, node: VNode, type: string): void {
  for (const [key, fn] of Array.from(s.on)) {
    if (key === type || key.startsWith(type + '.')) fn.call(node, node.__data__, s.index, s.group);
  }
}

function scheduleNode(node: VNode, name: string, id: number, index: number, group: GroupList, timing: Timing): void {
  const all = schedulesOf(node, true)!;
  if (all.has(id)) return;
  const doc = node.ownerDocument;
  const {api: t} = makeTimer(doc, false);
  const s: Schedule = {
    id, name, index, group,
    time: timing.time, delay: timing.delay, duration: timing.duration, ease: timing.ease,
    tween: [], on: new Map(), state: State.Created, timer: t,
  };
  all.set(id, s);
  let tweens: Array<(this: VNode, t: number) => void> = [];

  const stop = () => {
    s.state = State.Ended;
    s.timer.stop();
    all.delete(id);
  };
  const tick = (elapsed: number) => {
    let k: number;
    if (elapsed < s.duration) {
      k = s.ease(elapsed / s.duration);
    } else {
      s.timer.restart(stop);
      s.state = State.Ending;
      k = 1;
    }
    for (const tw of tweens) tw.call(node, k);
    if (s.state === State.Ending) {
      emitEvent(s, node, 'end');
      stop();
    }
  };
  const start = (elapsed: number) => {
    if (s.state !== State.Scheduled) return stop();
    for (const [oid, o] of Array.from(all)) {
      if (o.name !== s.name || o === s) continue;
      if (o.state === State.Started) {
        // Another transition of this name is starting this frame: try again next frame.
        timeoutOn(doc, () => start(elapsed));
        return;
      }
      if (o.state === State.Running) {
        o.state = State.Ended;
        o.timer.stop();
        emitEvent(o, node, 'interrupt');
        all.delete(oid);
      } else if (oid < id) {
        o.state = State.Ended;
        o.timer.stop();
        emitEvent(o, node, 'cancel');
        all.delete(oid);
      }
    }
    timeoutOn(doc, () => {
      if (s.state === State.Started) {
        s.state = State.Running;
        s.timer.restart(tick, s.delay, s.time);
        tick(elapsed);
      }
    });
    s.state = State.Starting;
    emitEvent(s, node, 'start');
    if (s.state !== State.Starting) return;
    s.state = State.Started;
    tweens = [];
    for (const tw of s.tween) {
      const fn = tw.value.call(node, node.__data__, s.index, s.group);
      if (typeof fn === 'function') tweens.push(fn);
    }
  };
  const begin = (elapsed: number) => {
    s.state = State.Scheduled;
    s.timer.restart(start, s.delay, s.time);
    if (s.delay <= elapsed) start(elapsed - s.delay);
  };
  t.restart(begin, 0, s.time);
  trackNode(doc, node);
  noteDeclaration(doc);
}

function timeoutOn(doc: VDocument, fn: () => void): void {
  const {api} = makeTimer(doc, false);
  api.restart(() => {
    api.stop();
    fn();
  }, 0);
}

function getSchedule(node: VNode, id: number): Schedule {
  const s = schedulesOf(node)?.get(id);
  if (!s) throw new Error('transition not found');
  return s;
}

function setSchedule(node: VNode, id: number): Schedule {
  const s = getSchedule(node, id);
  if (s.state > State.Started) throw new Error('too late; already running');
  return s;
}

function initSchedule(node: VNode, id: number): Schedule {
  const s = getSchedule(node, id);
  if (s.state > State.Created) throw new Error('too late; already scheduled');
  return s;
}

/** Hosts keep animating while a document has declared tweens; one entry per live schedule. */
function noteDeclaration(doc: VDocument): void {
  syncTweenDeclarations(doc);
}

const LIVE = new WeakMap<VDocument, Set<VNode>>();

function syncTweenDeclarations(doc: VDocument): void {
  const decls = doc.tweens as unknown as Array<Record<string, unknown>>;
  const live: Array<Record<string, unknown>> = [];
  const nodes = LIVE.get(doc) ?? new Set<VNode>();
  LIVE.set(doc, nodes);
  const walk = (n: VNode) => {
    const m = schedulesOf(n);
    if (m && m.size) {
      nodes.add(n);
      for (const s of m.values()) {
        live.push({targetId: n.id, kind: 'transition', name: s.name || String(s.id), from: '', to: '', durationMs: s.duration, delayMs: s.delay, ease: 'custom'});
      }
    }
  };
  for (const n of Array.from(nodes)) {
    const m = schedulesOf(n);
    if (!m || m.size === 0) nodes.delete(n);
    else walk(n);
  }
  decls.length = 0;
  for (const d of live) decls.push(d);
}

function trackNode(doc: VDocument, node: VNode): void {
  let nodes = LIVE.get(doc);
  if (!nodes) LIVE.set(doc, (nodes = new Set()));
  nodes.add(node);
}

const DEFAULT_TIMING = (doc: VDocument): Timing => ({
  time: clockOf(doc).now,
  delay: 0,
  duration: 250,
  ease: resolveEase('cubic-in-out'),
});

function inheritTiming(node: VNode, id: number): Timing {
  for (let n: VNode | null = node; n; n = n.parentNode) {
    const s = schedulesOf(n)?.get(id);
    if (s) return s;
  }
  throw new Error(`transition ${id} not found`);
}

function interpolateFor(a: unknown, b: unknown): (t: number) => unknown {
  if (typeof b === 'number') return interpolateNumber(Number(a), b) as (t: number) => unknown;
  if (b && typeof b === 'object' && 'rgb' in (b as object)) return interpolateRgb(a as string, String(b)) as (t: number) => unknown;
  const c = typeof b === 'string' ? color(b) : null;
  if (c) return interpolateRgb(a as string, String(c)) as (t: number) => unknown;
  return interpolateString(String(a), String(b)) as (t: number) => unknown;
}

type ValueFn = (this: VNode, d: unknown, i: number, group: GroupList) => unknown;

export class Transition {
  readonly _groups: GroupList[];
  readonly _parents: VNode[];
  readonly _name: string;
  readonly _id: number;

  constructor(groups: GroupList[], parents: VNode[], name: string, id: number) {
    this._groups = groups;
    this._parents = parents;
    this._name = name;
    this._id = id;
  }

  private sel(): Selection {
    return new Selection(this._groups, this._parents);
  }

  private eachNode(fn: (node: VNode, d: unknown, i: number, group: GroupList) => void): this {
    for (const group of this._groups) {
      for (let i = 0; i < group.length; i++) {
        const n = group[i];
        if (n instanceof VNode) fn(n, n.__data__, i, group);
      }
    }
    return this;
  }

  // ------------------------------------------------------------ selection-like

  select(selector: string | ValueFn): Transition {
    const sub = this.sel().select(selector as never);
    const id = this._id;
    const name = this._name;
    // Read through a local: Boa loses `this` in arrow functions nested two levels deep.
    const parents = this._groups;
    sub._groups.forEach((group, j) => {
      group.forEach((child, i) => {
        const parent = parents[j][i];
        if (child instanceof VNode && parent instanceof VNode) {
          scheduleNode(child, name, id, i, group, getSchedule(parent, id));
          trackNode(child.ownerDocument, child);
        }
      });
    });
    return new Transition(sub._groups, sub._parents, name, id);
  }

  selectAll(selector: string | ValueFn): Transition {
    const groups: GroupList[] = [];
    const parents: VNode[] = [];
    const id = this._id;
    const name = this._name;
    this.eachNode((node, d, i, group) => {
      const children = new Selection([[node]], [node]).selectAll(
        typeof selector === 'function'
          ? (function (this: VNode) { return (selector as ValueFn).call(node, d, i, group) as Iterable<VNode>; }) as never
          : (selector as never),
      ).nodes();
      const timing = getSchedule(node, id);
      children.forEach((child, k) => {
        scheduleNode(child, name, id, k, children, timing);
        trackNode(child.ownerDocument, child);
      });
      groups.push(children);
      parents.push(node);
    });
    return new Transition(groups, parents, name, id);
  }

  selectChild(match?: string | ((child: VNode, i: number, children: readonly VNode[]) => boolean)): Transition {
    return this.select(function (this: VNode) {
      return new Selection([[this]], [this]).selectChild(match as never).node();
    });
  }

  selectChildren(match?: string | ((child: VNode, i: number, children: readonly VNode[]) => boolean)): Transition {
    return this.selectAll(function (this: VNode) {
      return new Selection([[this]], [this]).selectChildren(match as never).nodes();
    });
  }

  filter(match: string | ValueFn): Transition {
    const sub = this.sel().filter(match as never);
    return new Transition(sub._groups, sub._parents, this._name, this._id);
  }

  merge(other: Transition): Transition {
    if (other._id !== this._id) throw new Error('cannot merge transitions with different ids');
    const groups = this._groups.map((g, j) => {
      const o = other._groups[j] ?? [];
      const n = Math.max(g.length, o.length);
      const out: GroupList = new Array(n);
      for (let i = 0; i < n; i++) out[i] = g[i] || o[i];
      return out;
    });
    for (let j = groups.length; j < this._groups.length; j++) groups.push(this._groups[j]);
    return new Transition(groups, this._parents, this._name, this._id);
  }

  selection(): Selection {
    return this.sel();
  }

  transition(): Transition {
    const id = ++nextId;
    const name = this._name;
    this.eachNode((node, _d, i, group) => {
      const p = getSchedule(node, this._id);
      scheduleNode(node, name, id, i, group, {time: p.time + p.delay + p.duration, delay: 0, duration: p.duration, ease: p.ease});
    });
    return new Transition(this._groups, this._parents, name, id);
  }

  call(fn: (t: Transition, ...args: unknown[]) => void, ...args: unknown[]): this {
    fn(this, ...args);
    return this;
  }

  each(fn: ValueFn): this {
    return this.eachNode((n, d, i, g) => fn.call(n, d, i, g));
  }

  empty(): boolean {
    return this.node() === null;
  }

  nodes(): VNode[] {
    const out: VNode[] = [];
    this.eachNode((n) => out.push(n));
    return out;
  }

  node(): VNode | null {
    for (const g of this._groups) for (const n of g) if (n instanceof VNode) return n;
    return null;
  }

  size(): number {
    return this.nodes().length;
  }

  *[Symbol.iterator](): IterableIterator<VNode> {
    yield* this.nodes();
  }

  // ------------------------------------------------------------ timing

  delay(): number;
  delay(v: number | ValueFn): this;
  delay(v?: number | ValueFn): number | this {
    const id = this._id;
    if (v === undefined) {
      const n = this.node();
      return n ? getSchedule(n, id).delay : 0;
    }
    return this.eachNode((n, d, i, g) => {
      initSchedule(n, id).delay = Number(typeof v === "function" ? v.call(n, d, i, g) : v);
    });
  }

  duration(): number;
  duration(v: number | ValueFn): this;
  duration(v?: number | ValueFn): number | this {
    const id = this._id;
    if (v === undefined) {
      const n = this.node();
      return n ? getSchedule(n, id).duration : 0;
    }
    return this.eachNode((n, d, i, g) => {
      setSchedule(n, id).duration = Number(typeof v === "function" ? v.call(n, d, i, g) : v);
    });
  }

  ease(): (t: number) => number;
  ease(fn: ((t: number) => number) | string): this;
  ease(fn?: ((t: number) => number) | string): ((t: number) => number) | this {
    const id = this._id;
    if (fn === undefined) {
      const n = this.node();
      return n ? getSchedule(n, id).ease : resolveEase('cubic-in-out');
    }
    const e = resolveEase(fn);
    return this.eachNode((n) => {
      setSchedule(n, id).ease = e;
    });
  }

  easeVarying(factory: ValueFn): this {
    if (typeof factory !== 'function') throw new Error('easeVarying expects a function');
    const id = this._id;
    return this.eachNode((n, d, i, g) => {
      const e = factory.call(n, d, i, g);
      if (typeof e !== 'function') throw new Error('easeVarying factory must return a function');
      setSchedule(n, id).ease = e as (t: number) => number;
    });
  }

  // ------------------------------------------------------------ tweens

  tween(name: string): TweenFactory | undefined;
  tween(name: string, factory: TweenFactory | null): this;
  tween(name: string, factory?: TweenFactory | null): TweenFactory | undefined | this {
    const id = this._id;
    const key = String(name);
    if (factory === undefined) {
      const n = this.node();
      return n ? getSchedule(n, id).tween.find((t) => t.name === key)?.value : undefined;
    }
    if (factory !== null && typeof factory !== 'function') throw new Error('tween factory must be a function');
    return this.eachNode((n) => {
      const s = setSchedule(n, id);
      const list = s.tween.filter((t) => t.name !== key);
      if (factory) list.push({name: key, value: factory});
      s.tween = list;
    });
  }

  attr(name: string, value: unknown): this {
    const key = String(name);
    const isFn = typeof value === 'function';
    return this.attrTween(key, function (this: VNode, d, i, g) {
      const v1 = isFn ? (value as ValueFn).call(this, d, i, g) : value;
      if (v1 == null) {
        this.removeAttribute(key);
        return null;
      }
      const s0 = this.getAttribute(key);
      const s1 = String(v1);
      if (s0 === s1) return null;
      const interp = interpolateFor(s0, v1);
      return (t: number) => interp(t);
    }, true);
  }

  attrTween(name: string): TweenFactory | undefined;
  attrTween(name: string, factory: ((this: VNode, d: unknown, i: number, g: GroupList) => ((t: number) => unknown) | null) | null, _raw?: boolean): this;
  attrTween(name: string, factory?: ((this: VNode, d: unknown, i: number, g: GroupList) => ((t: number) => unknown) | null) | null): TweenFactory | undefined | this {
    const key = 'attr.' + name;
    if (factory === undefined) {
      const f = this.tween(key) as unknown as {_value?: TweenFactory} | undefined;
      return f?._value ?? (f as unknown as TweenFactory);
    }
    if (factory === null) return this.tween(key, null);
    const tf: TweenFactory & {_value?: unknown} = function (this: VNode, d, i, g) {
      const interp = factory.call(this, d, i, g);
      if (!interp) return null;
      const node = this;
      return (t: number) => node.setAttribute(name, interp.call(node, t) as string);
    };
    tf._value = factory;
    return this.tween(key, tf);
  }

  style(name: string, value: unknown, priority?: string): this {
    const key = String(name);
    const isFn = typeof value === 'function';
    const t = this.styleTween(key, function (this: VNode, d, i, g) {
      const v1 = isFn ? (value as ValueFn).call(this, d, i, g) : value;
      const s0 = this.getStyle(key) || this.getAttribute(key) || '';
      if (v1 == null) {
        this.setStyle(key, null);
        return null;
      }
      const s1 = String(v1);
      if (s0 === s1) return null;
      const interp = interpolateFor(s0, v1);
      return (tt: number) => interp(tt);
    }, priority);
    if (value == null) {
      // A null end value removes the property when the transition ends.
      t.on(`end.style.${key}`, function (this: VNode) { this.setStyle(key, null); });
    }
    return t;
  }

  styleTween(name: string): TweenFactory | undefined;
  styleTween(name: string, factory: ((this: VNode, d: unknown, i: number, g: GroupList) => ((t: number) => unknown) | null) | null, priority?: string): this;
  styleTween(name: string, factory?: ((this: VNode, d: unknown, i: number, g: GroupList) => ((t: number) => unknown) | null) | null, _priority?: string): TweenFactory | undefined | this {
    const key = 'style.' + name;
    if (factory === undefined) {
      const f = this.tween(key) as unknown as {_value?: TweenFactory} | undefined;
      return f?._value ?? (f as unknown as TweenFactory);
    }
    if (factory === null) return this.tween(key, null);
    const tf: TweenFactory & {_value?: unknown} = function (this: VNode, d, i, g) {
      const interp = factory.call(this, d, i, g);
      if (!interp) return null;
      const node = this;
      return (t: number) => node.setStyle(name, interp.call(node, t));
    };
    tf._value = factory;
    return this.tween(key, tf);
  }

  text(value: unknown): this {
    const isFn = typeof value === 'function';
    return this.tween('text', function (this: VNode, d, i, g) {
      const v = isFn ? (value as ValueFn).call(this, d, i, g) : value;
      this.setText(v == null ? '' : v);
      return null;
    });
  }

  textTween(): TweenFactory | undefined;
  textTween(factory: ((this: VNode, d: unknown, i: number, g: GroupList) => ((t: number) => unknown) | null) | null): this;
  textTween(factory?: ((this: VNode, d: unknown, i: number, g: GroupList) => ((t: number) => unknown) | null) | null): TweenFactory | undefined | this {
    if (factory === undefined) {
      const f = this.tween('text') as unknown as {_value?: TweenFactory} | undefined;
      return f?._value ?? (f as unknown as TweenFactory);
    }
    if (factory === null) return this.tween('text', null);
    const tf: TweenFactory & {_value?: unknown} = function (this: VNode, d, i, g) {
      const interp = factory.call(this, d, i, g);
      if (!interp) return null;
      const node = this;
      return (t: number) => node.setText(interp.call(node, t));
    };
    tf._value = factory;
    return this.tween('text', tf);
  }

  remove(): this {
    const id = this._id;
    return this.on('end.remove', function (this: VNode) {
      const m = schedulesOf(this);
      if (m) for (const k of m.keys()) if (k !== id) return;
      this.remove();
    });
  }

  // ------------------------------------------------------------ events

  on(type: string): Listener | undefined;
  on(type: string, listener: Listener | null): this;
  on(type: string, listener?: Listener | null): Listener | undefined | this {
    const id = this._id;
    const keys = String(type).trim().split(/\s+/).filter(Boolean);
    if (listener === undefined) {
      const n = this.node();
      if (!n) return undefined;
      const m = getSchedule(n, id).on;
      for (const k of keys) if (m.has(k)) return m.get(k);
      return undefined;
    }
    return this.eachNode((n) => {
      const s = keys.some((k) => k.split('.')[0] === 'start') ? initSchedule(n, id) : setSchedule(n, id);
      const m = new Map(s.on);
      for (const k of keys) {
        if (listener) m.set(k, listener);
        else m.delete(k);
      }
      s.on = m;
    });
  }

  end(): Promise<void> {
    const id = this._id;
    let pending = this.size();
    return new Promise((resolve, reject) => {
      if (pending === 0) {
        resolve();
        return;
      }
      const key = `.end${id}`;
      this.eachNode((n) => {
        const s = setSchedule(n, id);
        const m = new Map(s.on);
        m.set('cancel' + key, () => reject());
        m.set('interrupt' + key, () => reject());
        m.set('end' + key, () => { if (--pending === 0) resolve(); });
        s.on = m;
      });
    });
  }
}

/** `selection.transition(name | transition)`. */
export function selectionTransition(sel: Selection, nameOrTransition?: unknown): Transition {
  let id: number;
  let name: string;
  let timingFor: (node: VNode) => Timing;
  if (nameOrTransition instanceof Transition) {
    id = nameOrTransition._id;
    name = nameOrTransition._name;
    timingFor = (node) => inheritTiming(node, id);
  } else {
    id = ++nextId;
    name = nameOrTransition == null ? '' : String(nameOrTransition);
    const doc = sel.node()?.ownerDocument ?? getActiveDocument();
    const timing = DEFAULT_TIMING(doc);
    timingFor = () => timing;
  }
  sel._groups.forEach((group) => {
    group.forEach((node, i) => {
      if (node instanceof VNode) {
        scheduleNode(node, name, id, i, group, timingFor(node));
        trackNode(node.ownerDocument, node);
      }
    });
  });
  return new Transition(sel._groups, sel._parents, name, id);
}

registerTransitionHook((sel, name) => selectionTransition(sel, name), (node, name) => interrupt(node, name));

/** `d3.transition(name | transition)`: a transition on the root element. */
export function transition(nameOrTransition?: unknown): Transition {
  const doc = getActiveDocument();
  return selectionTransition(new Selection([[doc.svgRoot]], [doc.bodyNode]), nameOrTransition);
}
transition.prototype = Transition.prototype;

/** `d3.active(node, name)`: the active transition of that name on `node`, or null. */
export function active(node: VNode, name?: string): Transition | null {
  const m = schedulesOf(node);
  const key = name == null ? '' : String(name);
  if (!m) return null;
  for (const s of m.values()) {
    if (s.state > State.Scheduled && s.name === key) return new Transition([[node]], [node.parentNode ?? node], key, s.id);
  }
  return null;
}

/** `d3.interrupt(node, name)`: stops the active transition and cancels scheduled ones. */
export function interrupt(node: VNode, name?: string): void {
  const m = schedulesOf(node);
  if (!m) return;
  const key = name == null ? '' : String(name);
  for (const [id, s] of Array.from(m)) {
    if (s.name !== key) continue;
    const wasActive = s.state > State.Starting && s.state < State.Ending;
    s.state = State.Ended;
    s.timer.stop();
    emitEvent(s, node, wasActive ? 'interrupt' : 'cancel');
    m.delete(id);
  }
  syncTweenDeclarations(node.ownerDocument);
}
