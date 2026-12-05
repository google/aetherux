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
 * Assembles the `d3` v7.9.0 namespace: Core modules eagerly defined, plus transparent lazy
 * getters on `d3` for the 7 specialist chunks (`geo`, `chromatic`, `delaunay`, `hierarchy`,
 * `force`, `behaviors`, `data`).
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import * as arrayPkg from 'd3-array';
import * as colorPkg from 'd3-color';
import * as easePkg from 'd3-ease';
import * as formatPkg from 'd3-format';
import {
  interpolate,
  interpolateArray,
  interpolateBasis,
  interpolateBasisClosed,
  interpolateCubehelix,
  interpolateCubehelixLong,
  interpolateDate,
  interpolateDiscrete,
  interpolateHcl,
  interpolateHclLong,
  interpolateHsl,
  interpolateHslLong,
  interpolateHue,
  interpolateLab,
  interpolateNumber,
  interpolateNumberArray,
  interpolateObject,
  interpolateRgb,
  interpolateRgbBasis,
  interpolateRgbBasisClosed,
  interpolateRound,
  interpolateString,
  interpolateZoom,
  piecewise,
  quantize,
} from 'd3-interpolate';
import * as pathPkg from 'd3-path';
import * as scalePkg from 'd3-scale';
import * as shapePkg from 'd3-shape';
import * as timePkg from 'd3-time';
import * as timeFormatPkg from 'd3-time-format';
import {getAccelKernels} from './accel';
import {axisBottom, axisLeft, axisRight, axisTop} from './axis';
import {
  CHUNK_EXPORTS,
  CHUNK_IDS,
  requiredChunksForCode,
  type ChunkId,
} from './chunks/manifest';
import {installSharedRuntime} from './chunks/shared-runtime';
import {dispatch, pointer, pointers} from './dispatch';
import {getDefaultRandomSource, randomLcg} from './random-lcg';
import {InternMap, InternSet, SafeMap, SafeSet} from './safe-collections';
import * as selectionMod from './selection';
import {getActiveDocument, select, Selection} from './selection';
import {
  interpolateTransformCss,
  interpolateTransformSvg,
} from './shims/transform-parse';
import {
  active,
  interrupt,
  interval,
  now,
  timeout,
  timer,
  timerFlush,
  Transition,
  transition,
} from './transition';
import {getHostBridge, VNode} from './vdom';

function splitHexRamp(hex: string): string[] {
  const n = (hex.length / 6) | 0;
  const out = new Array<string>(n);
  for (let i = 0; i < n; i++) {
    out[i] = '#' + hex.slice(i * 6, (i + 1) * 6);
  }
  return out;
}

export const schemeCategory10: readonly string[] = splitHexRamp(
  '1f77b4ff7f0e2ca02cd627289467bd8c564be377c27f7f7fbcbd2217becf',
);
export const schemeTableau10: readonly string[] = splitHexRamp(
  '4e79a7f28e2ce1575976b7b259a14fedc949af7aa1ff9da79c755fbab0ab',
);

const interpolateCore: Readonly<Record<string, unknown>> = {
  interpolate,
  interpolateArray,
  interpolateBasis,
  interpolateBasisClosed,
  interpolateCubehelix,
  interpolateCubehelixLong,
  interpolateDate,
  interpolateDiscrete,
  interpolateHcl,
  interpolateHclLong,
  interpolateHsl,
  interpolateHslLong,
  interpolateHue,
  interpolateLab,
  interpolateNumber,
  interpolateNumberArray,
  interpolateObject,
  interpolateRgb,
  interpolateRgbBasis,
  interpolateRgbBasisClosed,
  interpolateRound,
  interpolateString,
  interpolateTransformCss,
  interpolateTransformSvg,
  interpolateZoom,
  piecewise,
  quantize,
};

function unsupportedFetch(methodName: string) {
  return (..._args: unknown[]): never => {
    getActiveDocument().reportDiagnostic(
      'DL301',
      'error',
      `d3.${methodName}() network fetching is disabled in D3-Live.`,
      'Pass parsed records via the `data` prop, or parse inline text with d3.csvParse() / d3.tsvParse().',
    );
    throw new Error(
      `DL301: d3.${methodName}() network fetching is disabled; pass \`data\` instead.`,
    );
  };
}

// Bind `d3.shuffle` lazily through `getDefaultRandomSource()` so `req.seed` governs shuffles.
const seededShuffle = (
  arrayPkg.shuffler as (rng: () => number) => (...args: unknown[]) => unknown
)(() => getDefaultRandomSource()());

const coreExports: Record<string, unknown> = {
  version: '7.9.0-d3-live',
  ...(arrayPkg as unknown as Record<string, unknown>),
  InternMap,
  InternSet,
  shuffle: seededShuffle,
  ...(colorPkg as unknown as Record<string, unknown>),
  ...(easePkg as unknown as Record<string, unknown>),
  ...(formatPkg as unknown as Record<string, unknown>),
  ...interpolateCore,
  ...(pathPkg as unknown as Record<string, unknown>),
  ...(scalePkg as unknown as Record<string, unknown>),
  schemeCategory10,
  schemeTableau10,
  ...(shapePkg as unknown as Record<string, unknown>),
  ...(timePkg as unknown as Record<string, unknown>),
  ...(timeFormatPkg as unknown as Record<string, unknown>),
  randomLcg,
  dispatch,
  pointer,
  pointers,
  select: selectionMod.select,
  selectAll: selectionMod.selectAll,
  create: selectionMod.create,
  selection: selectionMod.selection,
  local: selectionMod.local,
  namespace: selectionMod.namespace,
  namespaces: selectionMod.namespaces,
  creator: selectionMod.creator,
  matcher: selectionMod.matcher,
  selector: selectionMod.selector,
  selectorAll: selectionMod.selectorAll,
  style: selectionMod.style,
  window: selectionMod.window,
  axisTop,
  axisRight,
  axisBottom,
  axisLeft,
  transition,
  active,
  interrupt,
  timer,
  timeout,
  interval,
  timerFlush,
  now,
  json: unsupportedFetch('json'),
  csv: unsupportedFetch('csv'),
  tsv: unsupportedFetch('tsv'),
  dsv: unsupportedFetch('dsv'),
  text: unsupportedFetch('text'),
  xml: unsupportedFetch('xml'),
  html: unsupportedFetch('html'),
  svg: unsupportedFetch('svg'),
  image: unsupportedFetch('image'),
  buffer: unsupportedFetch('buffer'),
  blob: unsupportedFetch('blob'),
};

const d3Obj: Record<string, unknown> = {};
for (const [k, v] of Object.entries(coreExports)) {
  Object.defineProperty(d3Obj, k, {
    value: v,
    enumerable: true,
    writable: false,
    configurable: false,
  });
}

const loadedChunks = new SafeSet<ChunkId>();
const chunkValues: Record<string, unknown> = Object.create(null) as Record<
  string,
  unknown
>;
const inflightLoads = new SafeMap<ChunkId, Promise<void>>();

function isChunkId(id: unknown): id is ChunkId {
  return (
    typeof id === 'string' &&
    Object.prototype.hasOwnProperty.call(CHUNK_EXPORTS, id)
  );
}

const sharedInterpolate = Object.freeze({...interpolateCore});

// First registration wins. Chunks reach this only through the frozen global hub (or directly when
// bundled with Core), which author scripts cannot reach: they see a lexical `globalThis` shim.
function acceptChunk(
  chunkId: ChunkId,
  exportsObj: Readonly<Record<string, unknown>>,
): void {
  if (!isChunkId(chunkId) || loadedChunks.has(chunkId)) return;
  if (!exportsObj || typeof exportsObj !== 'object') return;
  loadedChunks.add(chunkId);
  for (const sym of CHUNK_EXPORTS[chunkId]) {
    const val = exportsObj[sym];
    chunkValues[sym] = val;
    Object.defineProperty(d3Obj, sym, {
      value: val,
      enumerable: true,
      writable: false,
      configurable: false,
    });
  }
}

installSharedRuntime(
  {
    getHostBridge,
    getAccelKernels,
    getDefaultRandomSource,
    SafeMap,
    SafeSet,
    select,
    Selection,
    VNode,
    timer,
    timeout,
    interval,
    now,
    interrupt,
    Transition,
    array: arrayPkg as unknown as Readonly<Record<string, unknown>>,
    color: colorPkg as unknown as Readonly<Record<string, unknown>>,
    interpolate: sharedInterpolate,
    path: pathPkg as unknown as Readonly<Record<string, unknown>>,
    dispatch: Object.freeze({dispatch, pointer, pointers}),
    linkHorizontal: (shapePkg as unknown as Record<string, unknown>)[
      'linkHorizontal'
    ],
  },
  acceptChunk,
);

function resolveChunkSymbol(chunkId: ChunkId, sym: string): unknown {
  if (loadedChunks.has(chunkId)) {
    return chunkValues[sym];
  }
  try {
    getActiveDocument().reportDiagnostic(
      'DL305',
      'error',
      `d3.${sym} requires on-demand chunk "${chunkId}" which has not been loaded yet.`,
      'On the web, call `await compileAsync(req)` or `await preloadChunks(req.code)` before `compile()`. Avoid reaching d3 members through computed names the host cannot see.',
    );
  } catch {
    // No active document when inspected outside `compile()`.
  }
  throw new Error(
    `DL305: d3.${sym} requires lazy chunk "${chunkId}"; call await preloadChunks(code) or compileAsync(req).`,
  );
}

for (const chunkId of CHUNK_IDS) {
  if (loadedChunks.has(chunkId)) continue;
  for (const sym of CHUNK_EXPORTS[chunkId]) {
    Object.defineProperty(d3Obj, sym, {
      enumerable: true,
      configurable: true,
      get() {
        return resolveChunkSymbol(chunkId, sym);
      },
    });
  }
}

Object.preventExtensions(d3Obj);

export function isChunkLoaded(id: ChunkId): boolean {
  return loadedChunks.has(id);
}

export function loadedChunkIds(): ChunkId[] {
  return Array.from(loadedChunks);
}

export type ChunkLoaderFn = (id: ChunkId) => Promise<unknown>;

function defaultEsmChunkLoader(id: ChunkId): Promise<unknown> {
  // Resolved relative to the ESM bundle URL (`d3-live-core.min.mjs` / `d3-live-element.min.mjs`).
  const url = './d3-live-chunk-' + id + '.min.mjs';
  return import(url);
}

/**
 * Asynchronously loads any unloaded specialist chunks needed by `codeOrChunks` (web ESM).
 * A no-op in hosted realms (Boa, the web sandbox), whose host evaluates chunks as top-level
 * scripts before running author code.
 */
export async function preloadChunks(
  codeOrChunks: string | readonly ChunkId[],
  loader: ChunkLoaderFn = defaultEsmChunkLoader,
): Promise<void> {
  const ids =
    typeof codeOrChunks === 'string'
      ? requiredChunksForCode(codeOrChunks)
      : codeOrChunks.filter(isChunkId);
  if (getHostBridge()) return;
  const tasks: Array<Promise<void>> = [];
  for (const id of ids) {
    if (loadedChunks.has(id)) continue;
    const existing = inflightLoads.get(id);
    if (existing) {
      tasks.push(existing);
      continue;
    }
    const p = loader(id)
      .then((mod) => {
        // A chunk module another Core copy already imported is served from the module cache
        // without re-running its registration; adopt its exports directly.
        const m = mod as {chunkId?: unknown; chunkExports?: unknown} | null;
        if (
          !loadedChunks.has(id) &&
          m &&
          typeof m === 'object' &&
          m.chunkId === id &&
          m.chunkExports &&
          typeof m.chunkExports === 'object'
        ) {
          acceptChunk(id, m.chunkExports as Readonly<Record<string, unknown>>);
        }
        if (!loadedChunks.has(id)) {
          throw new Error(`D3-Live chunk "${id}" loaded but did not register.`);
        }
      })
      .finally(() => {
        inflightLoads.delete(id);
      });
    inflightLoads.set(id, p);
    tasks.push(p);
  }
  if (tasks.length > 0) {
    await Promise.all(tasks);
  }
}

export {CHUNK_IDS, requiredChunksForCode as requiredChunks, type ChunkId};

export const d3Namespace = d3Obj;
export type D3Namespace = typeof d3Namespace;
