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
 * @fileoverview The headless Mermaid-Live API: Mermaid source to SVG, a report
 * (diagnostics and hit targets) and the CL2D / AE2D scenes, through the
 * compiler built to WebAssembly (`mermaid_live.wasm`, the `mermaid-live-ffi`
 * crate's C ABI). Works in browsers, workers, Node and Deno.
 */

/** Theme flags (`MERMAID_LIVE_THEME_*`). */
const THEMES = {
  light: 0,
  default: 0,
  dark: 1,
  'css-vars': 2,
  auto: 2
};
const STREAMING = 1 << 4;
const EDGE_HITS = 1 << 5;
const OUTPUT = {
  svg: 0,
  cl2d: 1,
  ae2d: 2,
  report: 3
};

/** @type {?Promise<!WebAssembly.Instance>} */
let instancePromise = null;
/** @type {?(string|!URL|!ArrayBuffer|!Uint8Array|!WebAssembly.Module)} */
let wasmSource = null;

/**
 * Sets where the compiler comes from (a URL, its bytes or a compiled module)
 * before the first render. By default it is `mermaid_live.wasm` next to this
 * module.
 * @param {string|!URL|!ArrayBuffer|!Uint8Array|!WebAssembly.Module} source
 */
export function setWasmSource(source) {
  wasmSource = source;
  instancePromise = null;
}

/**
 * @param {string|!URL|!ArrayBuffer|!Uint8Array|!WebAssembly.Module} source
 * @return {!Promise<!WebAssembly.Instance>}
 */
async function instantiate(source) {
  if (source instanceof WebAssembly.Module) {
    return WebAssembly.instantiate(source, {});
  }
  if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) {
    return (await WebAssembly.instantiate(source, {})).instance;
  }
  const url =
      source instanceof URL ? source : new URL(String(source), import.meta.url);
  if (url.protocol === 'file:') {
    // Node: read the file (fetch() has no file: support there). Resolved via
    // package.json `imports` so browser bundlers swap in a stub with no
    // `node:fs/promises` reference, while unbundled browsers over HTTP(S) never
    // evaluate this branch.
    const {readFile} = await import('#read-file');
    return (await WebAssembly.instantiate(await readFile(url), {})).instance;
  }
  const response = fetch(url);
  if (WebAssembly.instantiateStreaming) {
    try {
      return (await WebAssembly.instantiateStreaming(response, {})).instance;
    } catch (e) {
      // A server without `application/wasm`: fall back to bytes.
    }
  }
  const bytes = await (await fetch(url)).arrayBuffer();
  return (await WebAssembly.instantiate(bytes, {})).instance;
}

/** @return {!Promise<!WebAssembly.Instance>} */
function compiler() {
  if (!instancePromise) {
    instancePromise = instantiate(
        wasmSource ?? new URL('./mermaid_live.wasm', import.meta.url));
    // A failed load is retried on the next call.
    instancePromise.catch(() => {
      instancePromise = null;
    });
  }
  return instancePromise;
}

/**
 * Loads the compiler now, so the first render is not slowed by the download.
 * @return {!Promise<void>}
 */
export async function init() {
  await compiler();
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * One call into the compiler: renders `code`, copies the requested outputs
 * out of Wasm memory and frees everything.
 * @param {string} code
 * @param {{theme: (string|undefined), streaming: (boolean|undefined),
 *     edgeHits: (boolean|undefined)}} options
 * @param {!Array<string>} outputs keys of OUTPUT
 * @return {!Promise<!Object<string, !Uint8Array>>}
 */
async function call(code, options, outputs) {
  const theme = THEMES[options.theme ?? 'light'];
  if (theme === undefined)
    throw new RangeError(`unknown theme "${options.theme}"`);
  const flags = theme | (options.streaming ? STREAMING : 0) |
      (options.edgeHits ? EDGE_HITS : 0);
  const instance = await compiler();
  const x = instance.exports;
  const bytes = encoder.encode(code);
  const out = {};
  let input = 0;
  let result = 0;
  try {
    input = bytes.length ? x.mermaid_live_alloc(bytes.length) : 0;
    if (bytes.length && !input) throw new Error('Mermaid-Live: out of memory');
    if (bytes.length)
      new Uint8Array(x.memory.buffer, input, bytes.length).set(bytes);
    result = x.mermaid_live_render(input, bytes.length, flags);
    if (!result) throw new Error('Mermaid-Live: render failed');
    const lenPtr = x.mermaid_live_alloc(4);
    try {
      for (const name of outputs) {
        const ptr = x.mermaid_live_result_data(result, OUTPUT[name], lenPtr);
        const len = new DataView(x.memory.buffer).getUint32(lenPtr, true);
        out[name] = ptr ? new Uint8Array(x.memory.buffer, ptr, len).slice() :
                          new Uint8Array();
      }
    } finally {
      x.mermaid_live_dealloc(lenPtr, 4);
    }
  } catch (e) {
    if (e instanceof WebAssembly.RuntimeError) {
      // A trap (wasm32 cannot unwind a panic) leaves the instance unusable.
      instancePromise = null;
    }
    throw e;
  } finally {
    if (instancePromise) {
      if (result) x.mermaid_live_result_free(result);
      if (input) x.mermaid_live_dealloc(input, bytes.length);
    }
  }
  return out;
}

/**
 * @typedef {{
 *   code: string, severity: string, line: number, column: number,
 *   message: string, suggestedFix: ?string,
 * }}
 */
export let Diagnostic;

/**
 * A target's bounds are always set; `polygon` (`[x0, y0, x1, y1, ...]`), when
 * present, is its exact outline: a closed polygon, or with a positive
 * `strokeSlop` an open polyline that hits within that distance.
 * @typedef {{
 *   kind: string, id: string, label: string, x: number, y: number,
 *   width: number, height: number, callback: ?string, tooltip: ?string,
 *   polygon: (!Array<number>|undefined), strokeSlop: (number|undefined),
 *   from: (string|undefined), to: (string|undefined),
 * }}
 */
export let HitTarget;

/**
 * @typedef {{
 *   kind: string, drawn: boolean, width: number, height: number,
 *   nodeCount: number, edgeCount: number,
 *   diagnostics: !Array<!Diagnostic>, hits: !Array<!HitTarget>,
 * }}
 */
export let Report;

/**
 * Renders `code` to SVG.
 * @param {string} code Mermaid source.
 * @param {{theme: (string|undefined), streaming: (boolean|undefined),
 *     edgeHits: (boolean|undefined)}=} options
 *     `theme` is `light`, `dark` or `css-vars` (`auto`); `streaming` treats
 *     `code` as a prefix still arriving; `edgeHits` adds edges, transitions
 *     and relationships to `report.hits` (`kind: 'edge'`, with `from`, `to`).
 * @return {!Promise<{svg: string, report: !Report}>} `svg` is empty when
 *     nothing was drawn (see `report.diagnostics`).
 */
export async function render(code, options = {}) {
  const out = await call(String(code), options, ['svg', 'report']);
  return {
    svg: decoder.decode(out.svg),
    report: JSON.parse(decoder.decode(out.report))
  };
}

/**
 * Checks `code` without keeping a drawing: kind, counts, diagnostics.
 * @param {string} code
 * @param {{streaming: (boolean|undefined)}=} options
 * @return {!Promise<!Report>}
 */
export async function validate(code, options = {}) {
  const out = await call(String(code), options, ['report']);
  return JSON.parse(decoder.decode(out.report));
}

/**
 * Renders `code` to the binary scene formats: CL2D (the chart canvas format)
 * and AE2D (Aether's display list).
 * @param {string} code
 * @param {{theme: (string|undefined), streaming: (boolean|undefined)}=} options
 * @return {!Promise<{cl2d: !Uint8Array, ae2d: !Uint8Array, report: !Report}>}
 */
export async function renderScene(code, options = {}) {
  const out = await call(String(code), options, ['cl2d', 'ae2d', 'report']);
  return {
    cl2d: out.cl2d,
    ae2d: out.ae2d,
    report: JSON.parse(decoder.decode(out.report))
  };
}

/**
 * Whether `h`'s outline is an open polyline.
 * @param {!HitTarget} h
 * @return {boolean}
 */
function isPolyline(h) {
  const n = h.polygon?.length ?? 0;
  return h.strokeSlop > 0 && n >= 4 && n % 2 === 0;
}

/**
 * Whether `h`'s outline is a closed polygon.
 * @param {!HitTarget} h
 * @return {boolean}
 */
function isPolygon(h) {
  const n = h.polygon?.length ?? 0;
  return !(h.strokeSlop > 0) && n >= 6 && n % 2 === 0;
}

/**
 * Whether `(x, y)` hits `h`: inside its bounds, then inside its outline if it
 * has one (the rules of `chart-scene/src/hit.rs`).
 * @param {!HitTarget} h
 * @param {number} x
 * @param {number} y
 * @return {boolean}
 */
export function hitContains(h, x, y) {
  if (!(x >= h.x && x <= h.x + h.width && y >= h.y && y <= h.y + h.height)) {
    return false;
  }
  const v = h.polygon;
  if (isPolyline(h)) {
    const slop2 = h.strokeSlop * h.strokeSlop;
    for (let i = 0; i + 3 < v.length; i += 2) {
      const dx = v[i + 2] - v[i];
      const dy = v[i + 3] - v[i + 1];
      const len2 = dx * dx + dy * dy;
      const t = len2 > 0 ?
          Math.min(
              1, Math.max(0, ((x - v[i]) * dx + (y - v[i + 1]) * dy) / len2)) :
          0;
      const qx = v[i] + t * dx - x;
      const qy = v[i + 1] + t * dy - y;
      if (qx * qx + qy * qy <= slop2) return true;
    }
    return false;
  }
  if (isPolygon(h)) {
    // The even-odd rule, casting a ray toward +x.
    let inside = false;
    for (let i = 0, j = v.length - 2; i < v.length; j = i, i += 2) {
      const [xi, yi, xj, yj] = [v[i], v[i + 1], v[j], v[j + 1]];
      if ((yi > y) !== (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) {
        inside = !inside;
      }
    }
    return inside;
  }
  return true;
}

/**
 * `h`'s tap priority: nodes (and everything else) 0, edges 1, groups 2; lower
 * wins.
 * @param {!HitTarget} h
 * @return {number}
 */
export function hitRank(h) {
  return h.kind === 'edge' ? 1 : h.kind === 'subgraph' ? 2 : 0;
}

/**
 * `h`'s size for choosing among overlapping targets: its outline's area (a
 * polyline's length times twice its slop), else `width * height`.
 * @param {!HitTarget} h
 * @return {number}
 */
export function hitArea(h) {
  const v = h.polygon;
  let a = 0;
  if (isPolyline(h)) {
    for (let i = 0; i + 3 < v.length; i += 2) {
      a += Math.hypot(v[i + 2] - v[i], v[i + 3] - v[i + 1]);
    }
    a *= 2 * h.strokeSlop;
  } else if (isPolygon(h)) {
    let twice = 0;
    for (let i = 0, j = v.length - 2; i < v.length; j = i, i += 2) {
      twice += v[j] * v[i + 1] - v[i] * v[j + 1];
    }
    a = Math.abs(twice / 2);
  }
  return a > 0 ? a : h.width * h.height;
}

/**
 * The hit target at `(x, y)` in diagram units: nodes beat edges beat groups
 * (subgraphs and composite states), then the smallest (by outline area), then
 * the last (topmost in paint order).
 * @param {!Array<!HitTarget>} hits
 * @param {number} x
 * @param {number} y
 * @return {?HitTarget}
 */
export function hitTest(hits, x, y) {
  let best = null;
  let bestKey = null;
  for (const h of hits) {
    if (!hitContains(h, x, y)) continue;
    const key = [hitRank(h), hitArea(h)];
    if (!bestKey || key[0] < bestKey[0] ||
        (key[0] === bestKey[0] && key[1] <= bestKey[1])) {
      best = h;
      bestKey = key;
    }
  }
  return best;
}
