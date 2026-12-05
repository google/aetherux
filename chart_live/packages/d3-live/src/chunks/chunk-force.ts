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
 * On-demand `force` + `quadtree` + `polygon` chunk: upstream `d3-force`, `d3-quadtree` and
 * `d3-polygon`, with `simulation.tick(n)` running in the native force kernel (`accel.ts`) when the
 * host binds one. The kernel is a bit-exact port of `d3-force`, so results are identical either
 * way; this module only mirrors what each built-in force cached at initialization (by recording
 * the values its accessors returned to D3) and hands that to the kernel.
 *
 * Anything the kernel cannot mirror exactly falls back to upstream `tick`: custom forces, a custom
 * `randomSource`, non-numeric node fields, renumbered nodes, forces initialized with other nodes,
 * and parameters that are neither numbers nor strings.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {
  forceCenter as rawForceCenter,
  forceCollide as rawForceCollide,
  forceLink as rawForceLink,
  forceManyBody as rawForceManyBody,
  forceRadial as rawForceRadial,
  forceSimulation as rawForceSimulation,
  forceX as rawForceX,
  forceY as rawForceY,
} from 'd3-force';
import {quadtree} from 'd3-quadtree';
import {
  polygonArea,
  polygonCentroid,
  polygonContains,
  polygonHull,
  polygonLength,
} from 'd3-polygon';
import {getShared, registerChunk} from './shared-runtime';

type Accessor = (d: unknown, i: number, data: unknown) => unknown;
type Method = (this: unknown, ...args: unknown[]) => unknown;
type D3Force = ((alpha: number) => void) & {[method: string]: unknown};

interface ForceNode {
  index?: unknown;
  x?: unknown;
  y?: unknown;
  vx?: unknown;
  vy?: unknown;
  fx?: unknown;
  fy?: unknown;
}

interface ForceLinkItem {
  source: unknown;
  target: unknown;
}

/** What a force needs to describe itself to the kernel (`force_wire`). */
interface ForceMirror {
  /** The nodes / random source D3 last initialized the force with. */
  nodes: unknown;
  random: unknown;
  /** Whether the force reads the simulation's random source. */
  readonly usesRandom: boolean;
  /** False once a parameter is something this mirror cannot reproduce exactly. */
  exact: boolean;
  /** Appends the force's `force_wire` values for `nodes`, or returns false. */
  encode(nodes: ForceNode[], out: number[]): boolean;
}

const MIRROR = Symbol('d3_live.force_mirror');
const FORCE_WIRE_VERSION = 1;
const MAX_TICKS_PER_CALL = 10_000;

function constant(v: number): Accessor {
  return () => v;
}

/** An accessor that also records, by index, each value D3 caches from it. */
function recording(fn: Accessor, values: number[]): Accessor {
  return (d, i, data) => (values[i] = +(fn(d, i, data) as number));
}

function accessorOf(v: unknown): Accessor {
  return typeof v === 'function' ? (v as Accessor) : constant(+(v as number));
}

/** Whether D3's arithmetic on `v` is reproducible from `+v` (numbers and strings). */
function plain(v: unknown): boolean {
  return typeof v === 'number' || typeof v === 'string';
}

function attach(f: D3Force, mirror: ForceMirror): D3Force {
  Object.defineProperty(f, MIRROR, {value: mirror, enumerable: false});
  return f;
}

function method(f: D3Force, name: string): Method {
  return f[name] as Method;
}

/**
 * Wraps `f.initialize` so the mirror knows which nodes (and random source) D3 cached values for.
 * `after` runs once D3 has initialized.
 */
function trackInitialize(f: D3Force, mirror: ForceMirror, after?: () => void): void {
  const initialize = method(f, 'initialize');
  f['initialize'] = function (nodes: unknown, random?: unknown) {
    const result = initialize.call(f, nodes, random);
    mirror.nodes = nodes;
    mirror.random = random;
    after?.();
    return result;
  };
}

/** Pushes `values[0..n)`, or returns false when D3 cached fewer. */
function pushAll(out: number[], values: number[], n: number): boolean {
  if (values.length < n) return false;
  for (let i = 0; i < n; i++) out.push(values[i]);
  return true;
}

function forceCenter(x?: unknown, y?: unknown) {
  const f = (rawForceCenter as (x?: unknown, y?: unknown) => D3Force)(x, y);
  const mirror: ForceMirror = {
    nodes: undefined,
    random: undefined,
    usesRandom: false,
    exact: true,
    encode(_nodes, out) {
      const cx = (f['x'] as () => unknown)();
      const cy = (f['y'] as () => unknown)();
      const strength = (f['strength'] as () => unknown)();
      if (!plain(cx) || !plain(cy) || typeof strength !== 'number') return false;
      out.push(1, +(cx as number), +(cy as number), strength);
      return true;
    },
  };
  trackInitialize(f, mirror);
  return attach(f, mirror);
}

function forceManyBody() {
  const f = (rawForceManyBody as () => D3Force)();
  const strengths: number[] = [];
  let theta2 = 0.81;
  let distanceMin2 = 1;
  let distanceMax2 = Infinity;
  let userStrength: Accessor = constant(-30);
  const mirror: ForceMirror = {
    nodes: undefined,
    random: undefined,
    usesRandom: true,
    exact: true,
    encode(nodes, out) {
      out.push(2, theta2, distanceMin2, distanceMax2);
      return pushAll(out, strengths, nodes.length);
    },
  };
  const setStrength = method(f, 'strength');
  setStrength.call(f, recording(userStrength, strengths));
  f['strength'] = function (...args: unknown[]) {
    if (!args.length) return userStrength;
    userStrength = accessorOf(args[0]);
    setStrength.call(f, recording(userStrength, strengths));
    return f;
  };
  // D3 keeps the squares; record them with D3's own expression.
  for (const [name, set] of [
    ['theta', (v: number) => (theta2 = v)],
    ['distanceMin', (v: number) => (distanceMin2 = v)],
    ['distanceMax', (v: number) => (distanceMax2 = v)],
  ] as const) {
    const upstream = method(f, name);
    f[name] = function (...args: unknown[]) {
      if (!args.length) return upstream.call(f);
      const v = args[0];
      if (plain(v)) set((v as number) * (v as number));
      else mirror.exact = false;
      return upstream.call(f, v);
    };
  }
  trackInitialize(f, mirror);
  return attach(f, mirror);
}

function forceLink(links?: unknown) {
  const f = (rawForceLink as (links?: unknown) => D3Force)(links);
  const strengths: number[] = [];
  const distances: number[] = [];
  let bias: number[] = [];
  let count: number[] = [];
  let initializing = false;
  let userStrength: Accessor | null = null;
  let userDistance: Accessor = constant(30);

  function countLinks(ls: ForceLinkItem[]): number[] {
    const c: number[] = [];
    for (const l of ls) {
      const s = (l.source as ForceNode).index as number;
      const t = (l.target as ForceNode).index as number;
      c[s] = (c[s] || 0) + 1;
      c[t] = (c[t] || 0) + 1;
    }
    return c;
  }

  // D3's `defaultStrength`, reading the link counts of the latest full initialization.
  const defaultStrength: Accessor = (link, i, ls) => {
    if (i === 0 && initializing) count = countLinks(ls as ForceLinkItem[]);
    const l = link as ForceLinkItem;
    return (
      1 /
      Math.min(
        count[(l.source as ForceNode).index as number],
        count[(l.target as ForceNode).index as number],
      )
    );
  };

  const mirror: ForceMirror = {
    nodes: undefined,
    random: undefined,
    usesRandom: true,
    exact: true,
    encode(nodes, out) {
      const ls = (f['links'] as () => ForceLinkItem[])();
      const iterations = (f['iterations'] as () => unknown)();
      const m = ls.length;
      if (
        typeof iterations !== 'number' ||
        strengths.length < m ||
        distances.length < m ||
        bias.length < m
      ) {
        return false;
      }
      out.push(3, iterations, m);
      for (let i = 0; i < m; i++) {
        const s = ls[i].source as ForceNode;
        const t = ls[i].target as ForceNode;
        if (typeof s !== 'object' || s === null || typeof t !== 'object' || t === null) {
          return false;
        }
        const si = s.index;
        const ti = t.index;
        if (
          typeof si !== 'number' ||
          typeof ti !== 'number' ||
          nodes[si] !== s ||
          nodes[ti] !== t
        ) {
          return false;
        }
        out.push(si, ti, strengths[i], distances[i], bias[i]);
      }
      return true;
    },
  };

  const afterInitialize = () => {
    if (!mirror.nodes) return;
    const ls = (f['links'] as () => ForceLinkItem[])();
    count = countLinks(ls);
    bias = ls.map((l) => {
      const s = count[(l.source as ForceNode).index as number];
      return s / (s + count[(l.target as ForceNode).index as number]);
    });
  };

  const setStrength = method(f, 'strength');
  const setDistance = method(f, 'distance');
  setStrength.call(f, recording(defaultStrength, strengths));
  setDistance.call(f, recording(userDistance, distances));
  f['strength'] = function (...args: unknown[]) {
    if (!args.length) return userStrength ?? defaultStrength;
    userStrength = accessorOf(args[0]);
    setStrength.call(f, recording(userStrength, strengths));
    return f;
  };
  f['distance'] = function (...args: unknown[]) {
    if (!args.length) return userDistance;
    userDistance = accessorOf(args[0]);
    setDistance.call(f, recording(userDistance, distances));
    return f;
  };
  const setLinks = method(f, 'links');
  f['links'] = function (...args: unknown[]) {
    if (!args.length) return setLinks.call(f);
    initializing = true;
    try {
      setLinks.call(f, args[0]);
    } finally {
      initializing = false;
    }
    afterInitialize();
    return f;
  };
  const initialize = method(f, 'initialize');
  f['initialize'] = function (nodes: unknown, random?: unknown) {
    initializing = true;
    try {
      initialize.call(f, nodes, random);
    } finally {
      initializing = false;
    }
    mirror.nodes = nodes;
    mirror.random = random;
    afterInitialize();
  };
  return attach(f, mirror);
}

function forceCollide(radius?: unknown) {
  const f = (rawForceCollide as () => D3Force)();
  const radii: number[] = [];
  let userRadius: Accessor =
    typeof radius === 'function' ? (radius as Accessor) : constant(radius == null ? 1 : +radius);
  const mirror: ForceMirror = {
    nodes: undefined,
    random: undefined,
    usesRandom: true,
    exact: true,
    encode(nodes, out) {
      const iterations = (f['iterations'] as () => unknown)();
      const strength = (f['strength'] as () => unknown)();
      if (typeof iterations !== 'number' || typeof strength !== 'number') return false;
      out.push(4, iterations, strength);
      return pushAll(out, radii, nodes.length);
    },
  };
  const setRadius = method(f, 'radius');
  setRadius.call(f, recording(userRadius, radii));
  f['radius'] = function (...args: unknown[]) {
    if (!args.length) return userRadius;
    userRadius = accessorOf(args[0]);
    setRadius.call(f, recording(userRadius, radii));
    return f;
  };
  trackInitialize(f, mirror);
  return attach(f, mirror);
}

/** `d3.forceX` / `d3.forceY`: per-node targets and strengths (0 where the target is NaN). */
function positionForce(raw: () => D3Force, axis: 'x' | 'y', kind: number, target?: unknown) {
  const f = raw();
  const targets: number[] = [];
  const strengths: number[] = [];
  let userTarget: Accessor =
    typeof target === 'function' ? (target as Accessor) : constant(target == null ? 0 : +target);
  let userStrength: Accessor = constant(0.1);
  const mirror: ForceMirror = {
    nodes: undefined,
    random: undefined,
    usesRandom: false,
    exact: true,
    encode(nodes, out) {
      const n = nodes.length;
      if (targets.length < n || strengths.length < n) return false;
      out.push(kind);
      pushAll(out, targets, n);
      for (let i = 0; i < n; i++) out.push(isNaN(targets[i]) ? 0 : strengths[i]);
      return true;
    },
  };
  const setTarget = method(f, axis);
  const setStrength = method(f, 'strength');
  setTarget.call(f, recording(userTarget, targets));
  setStrength.call(f, recording(userStrength, strengths));
  f[axis] = function (...args: unknown[]) {
    if (!args.length) return userTarget;
    userTarget = accessorOf(args[0]);
    setTarget.call(f, recording(userTarget, targets));
    return f;
  };
  f['strength'] = function (...args: unknown[]) {
    if (!args.length) return userStrength;
    userStrength = accessorOf(args[0]);
    setStrength.call(f, recording(userStrength, strengths));
    return f;
  };
  trackInitialize(f, mirror);
  return attach(f, mirror);
}

function forceX(x?: unknown) {
  return positionForce(rawForceX as () => D3Force, 'x', 5, x);
}

function forceY(y?: unknown) {
  return positionForce(rawForceY as () => D3Force, 'y', 6, y);
}

function forceRadial(radius?: unknown, x?: unknown, y?: unknown) {
  const f = (rawForceRadial as (r: unknown, x?: unknown, y?: unknown) => D3Force)(0, x, y);
  const radii: number[] = [];
  const strengths: number[] = [];
  let userRadius: Accessor = accessorOf(radius);
  let userStrength: Accessor = constant(0.1);
  const mirror: ForceMirror = {
    nodes: undefined,
    random: undefined,
    usesRandom: false,
    exact: true,
    encode(nodes, out) {
      const n = nodes.length;
      const cx = (f['x'] as () => unknown)();
      const cy = (f['y'] as () => unknown)();
      if (!plain(cx) || !plain(cy) || radii.length < n || strengths.length < n) return false;
      out.push(7, +(cx as number), +(cy as number));
      pushAll(out, radii, n);
      for (let i = 0; i < n; i++) out.push(isNaN(radii[i]) ? 0 : strengths[i]);
      return true;
    },
  };
  const setRadius = method(f, 'radius');
  const setStrength = method(f, 'strength');
  setRadius.call(f, recording(userRadius, radii));
  setStrength.call(f, recording(userStrength, strengths));
  f['radius'] = function (...args: unknown[]) {
    if (!args.length) return userRadius;
    userRadius = accessorOf(args[0]);
    setRadius.call(f, recording(userRadius, radii));
    return f;
  };
  f['strength'] = function (...args: unknown[]) {
    if (!args.length) return userStrength;
    userStrength = accessorOf(args[0]);
    setStrength.call(f, recording(userStrength, strengths));
    return f;
  };
  trackInitialize(f, mirror);
  return attach(f, mirror);
}

/** `d3-force`'s `lcg.js` with readable state, installed as each simulation's random source. */
function makeLcg(): {next: () => number; state: {s: number}} {
  const state = {s: 1};
  const next = () => (state.s = (1664525 * state.s + 1013904223) % 4294967296) / 4294967296;
  return {next, state};
}

function isNodeNumber(v: unknown): boolean {
  return typeof v === 'number';
}

/** `fx` / `fy` as the kernel's NaN-for-null, or undefined when it cannot be encoded. */
function fixed(v: unknown): number | undefined {
  if (v == null) return NaN;
  return typeof v === 'number' && !isNaN(v) ? v : undefined;
}

function forceSimulation(initialNodes?: unknown) {
  const sim = (rawForceSimulation as (n?: unknown) => Record<string, unknown>)(initialNodes);
  const call = (name: string, ...args: unknown[]) =>
    (sim[name] as (...a: unknown[]) => unknown)(...args);
  const random = makeLcg();
  const upstreamRandomSource = sim['randomSource'] as Method;
  // No forces exist yet, so this re-initializes nothing.
  upstreamRandomSource.call(sim, random.next);
  let customRandom = false;
  sim['randomSource'] = function (...args: unknown[]) {
    if (!args.length) return upstreamRandomSource.call(sim);
    customRandom = args[0] !== random.next;
    return upstreamRandomSource.call(sim, args[0]);
  };

  // D3 keeps `1 - velocityDecay`; record it with D3's own expression.
  let velocityDecay = 0.6;
  let velocityDecayExact = true;
  const upstreamVelocityDecay = sim['velocityDecay'] as Method;
  sim['velocityDecay'] = function (...args: unknown[]) {
    if (!args.length) return upstreamVelocityDecay.call(sim);
    const v = args[0];
    if (plain(v)) velocityDecay = 1 - (v as number);
    else velocityDecayExact = false;
    return upstreamVelocityDecay.call(sim, v);
  };

  // The simulation's forces in D3's `Map` order (same keys, same insertion semantics).
  const forces = new Map<unknown, unknown>();
  const upstreamForce = sim['force'] as Method;
  sim['force'] = function (this: unknown, name: unknown, f?: unknown) {
    if (arguments.length < 2) return upstreamForce.call(sim, name);
    const result = upstreamForce.call(sim, name, f);
    if (f == null) forces.delete(name);
    else forces.set(name, f);
    return result;
  };

  const tryNative = (ticks: number): boolean => {
    const kernel = getShared().getAccelKernels().force;
    if (!kernel || customRandom || !velocityDecayExact) return false;
    const nodes = call('nodes') as ForceNode[];
    if (!Array.isArray(nodes)) return false;
    const n = nodes.length;
    const state = new Float64Array(n * 6);
    for (let i = 0; i < n; i++) {
      const d = nodes[i];
      if (typeof d !== 'object' || d === null || d.index !== i) return false;
      if (!isNodeNumber(d.x) || !isNodeNumber(d.y)) return false;
      if (!isNodeNumber(d.vx) || !isNodeNumber(d.vy)) return false;
      const fx = fixed(d.fx);
      const fy = fixed(d.fy);
      if (fx === undefined || fy === undefined) return false;
      state.set([d.x as number, d.y as number, d.vx as number, d.vy as number, fx, fy], i * 6);
    }
    const alphaTarget = call('alphaTarget');
    const alphaDecay = call('alphaDecay');
    let alpha = call('alpha');
    if (
      typeof alpha !== 'number' ||
      typeof alphaTarget !== 'number' ||
      typeof alphaDecay !== 'number'
    ) {
      return false;
    }
    const wire: number[] = [];
    for (const f of forces.values()) {
      const mirror = (f as {[MIRROR]?: ForceMirror})[MIRROR];
      if (
        !mirror ||
        !mirror.exact ||
        mirror.nodes !== nodes ||
        (mirror.usesRandom && mirror.random !== random.next) ||
        !mirror.encode(nodes, wire)
      ) {
        return false;
      }
    }
    let randomState = random.state.s;
    let current = state;
    try {
      for (let left = ticks; left > 0; left -= MAX_TICKS_PER_CALL) {
        const batch = Math.min(left, MAX_TICKS_PER_CALL);
        const config = Float64Array.from([
          FORCE_WIRE_VERSION,
          batch,
          alpha,
          alphaTarget,
          alphaDecay,
          velocityDecay,
          randomState,
          forces.size,
          ...wire,
        ]);
        const res = kernel(current, config);
        alpha = res.alpha;
        randomState = res.randomState;
        const next = new Float64Array(n * 6);
        for (let i = 0; i < n; i++) {
          next.set(res.nodes.subarray(i * 4, i * 4 + 4), i * 6);
          next[i * 6 + 4] = current[i * 6 + 4];
          next[i * 6 + 5] = current[i * 6 + 5];
        }
        current = next;
      }
    } catch {
      // Over a limit or unexpected input: upstream D3 runs the same ticks instead.
      return false;
    }
    for (let i = 0; i < n; i++) {
      const d = nodes[i];
      d.x = current[i * 6];
      d.y = current[i * 6 + 1];
      d.vx = current[i * 6 + 2];
      d.vy = current[i * 6 + 3];
    }
    random.state.s = randomState;
    call('alpha', alpha);
    return true;
  };

  const upstreamTick = sim['tick'] as Method;
  sim['tick'] = function (...args: unknown[]) {
    const iterations = args[0];
    // Upstream runs `for (k = 0; k < iterations; ++k)`: ceil for positive finite numbers.
    const ticks =
      iterations === undefined
        ? 1
        : typeof iterations === 'number' && iterations > 0 && isFinite(iterations)
          ? Math.ceil(iterations)
          : 0;
    if (ticks > 0 && tryNative(ticks)) return sim;
    return upstreamTick.apply(sim, args);
  };

  return sim;
}

const forceExports = {
  forceSimulation,
  forceManyBody,
  forceLink,
  forceCenter,
  forceCollide,
  forceX,
  forceY,
  forceRadial,
  quadtree,
  polygonArea,
  polygonCentroid,
  polygonHull,
  polygonContains,
  polygonLength,
};

registerChunk('force', forceExports);

// `chunkId` / `chunkExports` let a second Core copy adopt this chunk from the ESM module cache.
export {forceExports, forceExports as chunkExports};
export const chunkId = 'force';
