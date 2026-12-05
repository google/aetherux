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
 * On-demand `delaunay` + `contour` chunk wrapping upstream `d3-delaunay` and `d3-contour`,
 * with native kernel fast-paths (`accel.ts`: Delaunay for large point clouds `n >= 256` and
 * contours for large scalar/density grids).
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {
  contourDensity as rawContourDensity,
  contours as rawContours,
} from 'd3-contour';
import {Delaunay as RawDelaunay, Voronoi} from 'd3-delaunay';
import {ascending, blur2, extent, max, nice, ticks} from './shared-array';
import {getShared, registerChunk} from './shared-runtime';

const NATIVE_DELAUNAY_MIN_COORDS = 512; // >= 256 points
const NATIVE_CONTOUR_MIN_WORK = 16_000; // e.g. >= 80x80x3 or default contourDensity (270x155x20)

function buildNativeTriangulation(
  coords: Float64Array,
  rawTris: Uint32Array,
  rawHull: Uint32Array,
): {triangles: Uint32Array; halfedges: Int32Array; hull: Uint32Array} | null {
  const m = rawTris.length;
  const triangles = new Uint32Array(m);
  // Flip `(a, b, c)` from positive math-CCW (`chart-accel`) to Delaunator's screen-CCW (`(a, c, b)`).
  for (let i = 0; i + 2 < m; i += 3) {
    triangles[i] = rawTris[i];
    triangles[i + 1] = rawTris[i + 2];
    triangles[i + 2] = rawTris[i + 1];
  }
  // Reverse hull to match Delaunator's exterior-ray orientation (`voronoi.js` `(y0 - y1, x1 - x0)`).
  const hLen = rawHull.length;
  const hull = new Uint32Array(hLen);
  for (let i = 0; i < hLen; i++) {
    hull[i] = rawHull[hLen - 1 - i];
  }
  // Reconstruct twin `halfedges` in `O(T)` by indexing directed edges `u -> v`.
  const halfedges = new Int32Array(m).fill(-1);
  const nPts = (coords.length >>> 1) + 1;
  const directed = new Map<number, number>();
  for (let e = 0; e < m; e++) {
    const u = triangles[e];
    const v = triangles[e % 3 === 2 ? e - 2 : e + 1];
    const edgeKey = u * nPts + v;
    if (directed.has(edgeKey)) {
      // Non-manifold edge on degenerate input; let caller fall back to exact Delaunator.
      return null;
    }
    const twinKey = v * nPts + u;
    const twin = directed.get(twinKey);
    if (twin !== undefined) {
      halfedges[e] = twin;
      halfedges[twin] = e;
    } else {
      directed.set(edgeKey, e);
    }
  }
  // A complete triangulation has exactly one unpaired halfedge per hull edge. Anything else (a
  // hole from a skipped near-degenerate triangle, or hull/triangle disagreement on collinear
  // points) falls back to exact Delaunator rather than handing d3-delaunay a broken mesh.
  let boundary = 0;
  for (let e = 0; e < m; e++) {
    if (halfedges[e] === -1) boundary++;
  }
  if (boundary !== hLen) return null;
  return {triangles, halfedges, hull};
}

interface RawDelaunayCtor {
  new (points: ArrayLike<number>): Record<string, unknown>;
  prototype: Record<string, unknown>;
  from(
    points: Iterable<unknown>,
    fx?: (p: unknown, i: number, data: unknown) => number,
    fy?: (p: unknown, i: number, data: unknown) => number,
    that?: unknown,
  ): unknown;
}

interface DelaunatorLike {
  coords: ArrayLike<number>;
  triangles: Uint32Array;
  halfedges: Int32Array;
  hull: Uint32Array;
  update(): void;
}

const UpstreamDelaunay = RawDelaunay as unknown as RawDelaunayCtor;

function makeNativeDelaunator(
  f64: Float64Array,
  built: {triangles: Uint32Array; halfedges: Int32Array; hull: Uint32Array},
): DelaunatorLike {
  return {
    coords: f64,
    triangles: built.triangles,
    halfedges: built.halfedges,
    hull: built.hull,
    update() {
      const fn = getShared().getAccelKernels().delaunay;
      if (fn && this.coords.length >= NATIVE_DELAUNAY_MIN_COORDS) {
        const arr =
          this.coords instanceof Float64Array
            ? this.coords
            : Float64Array.from(this.coords);
        this.coords = arr;
        try {
          const r = fn(arr);
          if (r.triangles.length >= 3 && r.hull.length >= 3) {
            const b = buildNativeTriangulation(arr, r.triangles, r.hull);
            if (b !== null) {
              this.triangles = b.triangles;
              this.halfedges = b.halfedges;
              this.hull = b.hull;
              return;
            }
          }
        } catch {
          // Non-finite or degenerate inputs fall through to upstream Delaunay.
        }
      }
      const fb = new UpstreamDelaunay(this.coords);
      this.coords = fb['points'] as ArrayLike<number>;
      this.triangles = fb['triangles'] as Uint32Array;
      this.halfedges = fb['halfedges'] as Int32Array;
      this.hull = fb['hull'] as Uint32Array;
    },
  };
}

const Delaunay = function (points: ArrayLike<number>) {
  const nativeDelaunay = getShared().getAccelKernels().delaunay;
  if (nativeDelaunay && points.length >= NATIVE_DELAUNAY_MIN_COORDS) {
    const f64 =
      points instanceof Float64Array ? points : Float64Array.from(points);
    try {
      const res = nativeDelaunay(f64);
      if (res.triangles.length >= 3 && res.hull.length >= 3) {
        const built = buildNativeTriangulation(f64, res.triangles, res.hull);
        if (built !== null) {
          const inst = Object.create(UpstreamDelaunay.prototype) as Record<
            string,
            unknown
          >;
          inst['_delaunator'] = makeNativeDelaunator(f64, built);
          inst['inedges'] = new Int32Array(f64.length / 2);
          inst['_hullIndex'] = new Int32Array(f64.length / 2);
          inst['points'] = f64;
          (inst['_init'] as () => void)();
          return inst;
        }
      }
    } catch {
      // Non-finite or degenerate inputs fall through to upstream Delaunay.
    }
  }
  return new UpstreamDelaunay(points);
} as unknown as RawDelaunayCtor;

Delaunay.prototype = UpstreamDelaunay.prototype;
Delaunay.from = function (
  points: Iterable<unknown>,
  fx: (p: unknown, i: number, data: unknown) => number = (p) =>
    (p as number[])[0],
  fy: (p: unknown, i: number, data: unknown) => number = (p) =>
    (p as number[])[1],
  that?: unknown,
) {
  let flat: Float64Array;
  if (points && typeof (points as ArrayLike<unknown>).length === 'number') {
    const arr = points as ArrayLike<unknown>;
    const n = arr.length;
    flat = new Float64Array(n * 2);
    for (let i = 0; i < n; i++) {
      const p = arr[i];
      flat[i * 2] = fx.call(that, p, i, arr);
      flat[i * 2 + 1] = fy.call(that, p, i, arr);
    }
  } else {
    const vals: number[] = [];
    let i = 0;
    for (const p of points) {
      vals.push(fx.call(that, p, i, points), fy.call(that, p, i, points));
      i++;
    }
    flat = Float64Array.from(vals);
  }
  return new Delaunay(flat);
};

interface ContourMultiPolygon {
  type: 'MultiPolygon';
  value: number;
  coordinates: number[][][][];
}

function finiteNumber(x: unknown): number | undefined {
  const n = +(x as number);
  return Number.isFinite(n) ? n : undefined;
}

function resolveThresholds(
  values: ArrayLike<number>,
  thresholdFn: (vals: ArrayLike<number>) => unknown,
): number[] {
  const raw = thresholdFn(values);
  if (!Array.isArray(raw)) {
    const e = extent(values, finiteNumber) as [
      number | undefined,
      number | undefined,
    ];
    if (e[0] === undefined || e[1] === undefined) return [];
    const niced = nice(e[0], e[1], raw) as [number, number];
    const tz = (ticks(niced[0], niced[1], raw) as number[]).slice();
    while (tz.length > 0 && tz[tz.length - 1] >= e[1]) tz.pop();
    while (tz.length > 1 && tz[1] < e[0]) tz.shift();
    return tz;
  }
  return raw
    .slice()
    .map(Number)
    .sort((a, b) => ascending(a, b) as number);
}

function contours() {
  const inner = (
    rawContours as () => Record<string, unknown> &
      ((v: ArrayLike<number>) => ContourMultiPolygon[])
  )();
  let customSmooth = false;

  const wrapper = ((values: ArrayLike<number>): ContourMultiPolygon[] => {
    const nativeContours = getShared().getAccelKernels().contours;
    if (nativeContours && !customSmooth) {
      const [dx, dy] = (inner['size'] as () => [number, number])();
      const threshSpec = (
        inner['thresholds'] as () => (vals: ArrayLike<number>) => unknown
      )();
      const tz = resolveThresholds(values, threshSpec);
      if (
        dx > 0 &&
        dy > 0 &&
        values.length >= dx * dy &&
        dx * dy <= 1_000_000 &&
        tz.length <= 1024 &&
        dx * dy * Math.max(1, tz.length) >= NATIVE_CONTOUR_MIN_WORK &&
        tz.every((v) => Number.isFinite(v))
      ) {
        const bands = nativeContours(values, dx, dy, tz);
        return bands.map((b) => ({
          type: 'MultiPolygon',
          value: b.value,
          coordinates: b.coordinates,
        }));
      }
    }
    return inner(values);
  }) as Record<string, unknown> &
    ((v: ArrayLike<number>) => ContourMultiPolygon[]);

  wrapper['contour'] = (values: ArrayLike<number>, value: number) => {
    const nativeContours = getShared().getAccelKernels().contours;
    const v = value == null ? NaN : +value;
    if (nativeContours && !customSmooth && Number.isFinite(v)) {
      const [dx, dy] = (inner['size'] as () => [number, number])();
      if (
        dx > 0 &&
        dy > 0 &&
        values.length >= dx * dy &&
        dx * dy <= 1_000_000 &&
        dx * dy >= NATIVE_CONTOUR_MIN_WORK
      ) {
        const bands = nativeContours(values, dx, dy, [v]);
        return {
          type: 'MultiPolygon',
          value,
          coordinates: bands[0]?.coordinates ?? [],
        };
      }
    }
    return (
      inner['contour'] as (
        vals: ArrayLike<number>,
        t: number,
      ) => ContourMultiPolygon
    )(values, value);
  };

  wrapper['size'] = function (...args: unknown[]) {
    if (!args.length) return (inner['size'] as () => [number, number])();
    (inner['size'] as (s: unknown) => unknown)(args[0]);
    return wrapper;
  };

  wrapper['smooth'] = function (...args: unknown[]) {
    if (!args.length) return (inner['smooth'] as () => boolean)();
    const next = Boolean(args[0]);
    customSmooth = !next;
    (inner['smooth'] as (s: boolean) => unknown)(next);
    return wrapper;
  };

  wrapper['thresholds'] = function (...args: unknown[]) {
    if (!args.length) return (inner['thresholds'] as () => unknown)();
    (inner['thresholds'] as (t: unknown) => unknown)(args[0]);
    return wrapper;
  };

  return wrapper;
}

function contourDensity() {
  const inner = (
    rawContourDensity as () => Record<string, unknown> &
      ((data: Iterable<unknown>) => ContourMultiPolygon[])
  )();

  const wrapper = ((data: Iterable<unknown>): ContourMultiPolygon[] => {
    const nativeContours = getShared().getAccelKernels().contours;
    if (!nativeContours) return inner(data);
    const [dx, dy] = (inner['size'] as () => [number, number])();
    const cellSize = (inner['cellSize'] as () => number)();
    const k = Math.round(Math.log2(cellSize));
    const bw = (inner['bandwidth'] as () => number)();
    const r = (Math.sqrt(4 * bw * bw + 1) - 1) / 2;
    const o = r * 3;
    const n = (dx + o * 2) >> k;
    const m = (dy + o * 2) >> k;
    if (n <= 0 || m <= 0 || n * m < NATIVE_CONTOUR_MIN_WORK / 4) {
      return inner(data);
    }
    const pow2k = Math.pow(2, -k);
    const scaleBack = Math.pow(2, k);
    const pow4k = Math.pow(2, 2 * k);
    const fx = (
      inner['x'] as () => (
        d: unknown,
        i: number,
        data: Iterable<unknown>,
      ) => number
    )();
    const fy = (
      inner['y'] as () => (
        d: unknown,
        i: number,
        data: Iterable<unknown>,
      ) => number
    )();
    const fw = (
      inner['weight'] as () => (
        d: unknown,
        i: number,
        data: Iterable<unknown>,
      ) => number
    )();
    const values = new Float32Array(n * m);
    let idx = -1;
    for (const d of data) {
      const xi = (fx(d, ++idx, data) + o) * pow2k;
      const yi = (fy(d, idx, data) + o) * pow2k;
      const wi = +fw(d, idx, data);
      if (wi && xi >= 0 && xi < n && yi >= 0 && yi < m) {
        const x0 = Math.floor(xi);
        const y0 = Math.floor(yi);
        const xt = xi - x0 - 0.5;
        const yt = yi - y0 - 0.5;
        // Unguarded like upstream `d3-contour`: an `x0 + 1 === n` write wraps into the next row
        // (and writes past the end are dropped by the typed array), keeping output identical.
        values[x0 + y0 * n] += (1 - xt) * (1 - yt) * wi;
        values[x0 + 1 + y0 * n] += xt * (1 - yt) * wi;
        values[x0 + 1 + (y0 + 1) * n] += xt * yt * wi;
        values[x0 + (y0 + 1) * n] += (1 - xt) * yt * wi;
      }
    }
    blur2({data: values, width: n, height: m}, r * pow2k);
    const threshFn = (
      inner['thresholds'] as () => (vals: Float32Array) => unknown
    )();
    let tzRaw = threshFn(values);
    if (!Array.isArray(tzRaw)) {
      const maxVal = (max(values) as number | undefined) ?? 0;
      tzRaw = ticks(Number.MIN_VALUE, maxVal / pow4k, tzRaw);
    }
    const tz = (tzRaw as number[]).map(Number);
    const transformBand = (
      coords: number[][][][],
      val: number,
    ): ContourMultiPolygon => {
      for (const poly of coords) {
        for (const ring of poly) {
          for (const pt of ring) {
            pt[0] = pt[0] * scaleBack - o;
            pt[1] = pt[1] * scaleBack - o;
          }
        }
      }
      return {
        type: 'MultiPolygon',
        value: val,
        coordinates: coords,
      };
    };
    if (
      n * m > 1_000_000 ||
      tz.length > 1024 ||
      n * m * Math.max(1, tz.length) < NATIVE_CONTOUR_MIN_WORK ||
      !tz.every((v) => Number.isFinite(v))
    ) {
      // Reuse already-built `values` grid so single-pass iterables are never iterated twice.
      const jsBands = (
        rawContours as () => {
          size(s: [number, number]): {
            thresholds(t: number[]): (v: Float32Array) => ContourMultiPolygon[];
          };
        }
      )()
        .size([n, m])
        .thresholds(tz.map((t) => t * pow4k))(values);
      return jsBands.map((b, bi) => transformBand(b.coordinates, +tz[bi]));
    }
    // Like upstream, bands come back in ascending threshold order but are labeled by the
    // thresholds' original order.
    const bands = nativeContours(
      values,
      n,
      m,
      tz.map((t) => t * pow4k).sort((a, b) => a - b),
    );
    return bands.map((b, bi) => transformBand(b.coordinates, +tz[bi]));
  }) as Record<string, unknown> &
    ((data: Iterable<unknown>) => ContourMultiPolygon[]);

  wrapper['contours'] = (data: Iterable<unknown>) =>
    (inner['contours'] as (d: Iterable<unknown>) => unknown)(data);

  for (const method of [
    'x',
    'y',
    'weight',
    'size',
    'cellSize',
    'thresholds',
    'bandwidth',
  ]) {
    wrapper[method] = function (...args: unknown[]) {
      if (!args.length) return (inner[method] as () => unknown)();
      (inner[method] as (v: unknown) => unknown)(args[0]);
      return wrapper;
    };
  }
  return wrapper;
}

const delaunayExports = {
  Delaunay,
  Voronoi,
  contours,
  contourDensity,
};

registerChunk('delaunay', delaunayExports);

// `chunkId` / `chunkExports` let a second Core copy adopt this chunk from the ESM module cache.
export {delaunayExports as chunkExports, delaunayExports};
export const chunkId = 'delaunay';
