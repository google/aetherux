/**
 * @license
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

/**
 * Native kernels a host may bind as globals before `d3-live` loads: the standalone Rust engine
 * binds them directly, native apps through a kernel extension (`d3-kernels`). Each takes typed
 * arrays and numbers and returns a `Uint8Array` in the byte formats of chart-accel's `wire.rs`;
 * this module encodes and decodes them. Without them (the web), D3 runs unaccelerated.
 *
 * The globals are captured once, when Core loads (before any author script), so a script that
 * later replaces them cannot change other charts' results.
 */

type RawKernel = (...args: unknown[]) => unknown;

/** Delaunay triangles and convex hull, as the native kernel returns them. */
export interface NativeTriangulation {
  readonly triangles: Uint32Array;
  readonly hull: Uint32Array;
}

/** One `d3.contours()` band: threshold value and MultiPolygon coordinates. */
export interface NativeContourBand {
  readonly value: number;
  readonly coordinates: number[][][][];
}

/** Result of the native `d3-force` kernel: alpha, random state and `x, y, vx, vy` per node. */
export interface NativeForceResult {
  readonly alpha: number;
  readonly randomState: number;
  readonly nodes: Float64Array;
}

/** The native kernels bound in this realm (each absent when the host has none). */
export interface AccelKernels {
  readonly delaunay?: (coords: Float64Array) => NativeTriangulation;
  readonly contours?: (
    values: ArrayLike<number>,
    width: number,
    height: number,
    thresholds: ArrayLike<number>,
  ) => NativeContourBand[];
  /** Bit-exact `simulation.tick(n)` (chart-accel `wire.rs` `force_wire` layout). */
  readonly force?: (nodes: Float64Array, config: Float64Array) => NativeForceResult;
}

const DELAUNAY_GLOBAL = '__d3_live_delaunay__';
const CONTOURS_GLOBAL = '__d3_live_contours__';
const FORCE_GLOBAL = '__d3_live_force__';

function rawKernel(name: string): RawKernel | undefined {
  const f = (globalThis as Record<string, unknown>)[name];
  return typeof f === 'function' ? (f as RawKernel) : undefined;
}

function bytesOf(out: unknown, what: string): Uint8Array {
  if (!(out instanceof Uint8Array)) throw new TypeError(`${what}: no result`);
  // Typed-array views below need an aligned start.
  return out.byteOffset % 8 === 0 ? out : out.slice();
}

function asF64(values: ArrayLike<number>): Float64Array {
  return values instanceof Float64Array ? values : Float64Array.from(values);
}

function decodeTriangulation(out: unknown): NativeTriangulation {
  const bytes = bytesOf(out, 'delaunay');
  if (bytes.byteLength < 8) throw new TypeError('delaunay: truncated result');
  const head = new Uint32Array(bytes.buffer, bytes.byteOffset, 2);
  const nt = head[0];
  const nh = head[1];
  if (bytes.byteLength !== 8 + 4 * (nt + nh)) {
    throw new TypeError('delaunay: malformed result');
  }
  return {
    triangles: new Uint32Array(bytes.buffer, bytes.byteOffset + 8, nt),
    hull: new Uint32Array(bytes.buffer, bytes.byteOffset + 8 + 4 * nt, nh),
  };
}

function decodeContours(out: unknown): NativeContourBand[] {
  const bytes = bytesOf(out, 'contours');
  if (bytes.byteLength % 8 !== 0) throw new TypeError('contours: malformed result');
  const f = new Float64Array(bytes.buffer, bytes.byteOffset, bytes.byteLength / 8);
  let at = 0;
  const next = (): number => {
    if (at >= f.length) throw new TypeError('contours: truncated result');
    return f[at++];
  };
  const bands: NativeContourBand[] = [];
  for (let b = next(); b > 0; b--) {
    const value = next();
    const coordinates: number[][][][] = [];
    for (let p = next(); p > 0; p--) {
      const polygon: number[][][] = [];
      for (let r = next(); r > 0; r--) {
        const ring: number[][] = [];
        for (let n = next(); n > 0; n--) ring.push([next(), next()]);
        polygon.push(ring);
      }
      coordinates.push(polygon);
    }
    bands.push({value, coordinates});
  }
  if (at !== f.length) throw new TypeError('contours: malformed result');
  return bands;
}

function decodeForce(out: unknown, n: number): NativeForceResult {
  const bytes = bytesOf(out, 'force');
  if (bytes.byteLength !== 8 * (2 + 4 * n)) throw new TypeError('force: malformed result');
  const f = new Float64Array(bytes.buffer, bytes.byteOffset, bytes.byteLength / 8);
  return {alpha: f[0], randomState: f[1], nodes: f.subarray(2)};
}

function captureKernels(): Readonly<AccelKernels> {
  const delaunay = rawKernel(DELAUNAY_GLOBAL);
  const contours = rawKernel(CONTOURS_GLOBAL);
  const force = rawKernel(FORCE_GLOBAL);
  const kernels: {-readonly [K in keyof AccelKernels]: AccelKernels[K]} = {};
  if (delaunay) {
    kernels.delaunay = (coords) => decodeTriangulation(delaunay(coords));
  }
  if (contours) {
    kernels.contours = (values, width, height, thresholds) =>
      decodeContours(contours(asF64(values), width, height, asF64(thresholds)));
  }
  if (force) {
    kernels.force = (nodes, config) => decodeForce(force(nodes, config), nodes.length / 6);
  }
  return Object.freeze(kernels);
}

const accelKernels = captureKernels();

/** The native kernels captured when Core loaded. */
export function getAccelKernels(): Readonly<AccelKernels> {
  return accelKernels;
}

/** Names of the native kernels bound in this realm (empty on the web). */
export function nativeKernels(): string[] {
  return Object.keys(accelKernels).sort();
}
