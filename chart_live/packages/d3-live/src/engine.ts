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

/** Core `D3LiveEngine`: sandbox hardening, script compilation, hit testing, event dispatch, and tween stepping. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {nativeKernels} from './accel';
import {advanceClock} from './transition';
import {ENV_NAMES, makeEnv} from './env';
import {
  CHUNK_IDS,
  d3Namespace,
  isChunkLoaded,
  loadedChunkIds,
  preloadChunks,
  requiredChunks,
  type ChunkId,
  type ChunkLoaderFn,
} from './d3-namespace';
import {round3} from './numfmt';
import {randomLcg, setDefaultRandomSource} from './random-lcg';
import {
  SafeMap,
  SafeSet,
  SafeWeakMap,
  SafeWeakSet,
} from './safe-collections';
import {Selection, setActiveDocument} from './selection';
import {resolveTheme} from './theme';
import {
  type D3Diagnostic,
  type D3NodePatch,
  type D3PickRegion,
  type D3Scene,
  getHostBridge,
  VDocument,
  VNode,
} from './vdom';

// Capture `Function` before optional `installSandboxHardening()` locks down dynamic constructors.
const CapturedFunction: FunctionConstructor = globalThis.Function;
// Indirect (global) eval, captured for the same reason. See `compileUserScript`.
const CapturedEval: ((src: string) => unknown) | undefined =
  typeof globalThis.eval === 'function' ? globalThis.eval : undefined;

let sandboxHardened = false;

function lockProperty(
  target: unknown,
  key: string,
  blocked: () => never,
): void {
  if (!target || (typeof target !== 'object' && typeof target !== 'function')) {
    return;
  }
  try {
    Object.defineProperty(target, key, {
      value: blocked,
      writable: false,
      configurable: false,
    });
    return;
  } catch {
    // Fall back to direct property assignment if non-configurable but writable.
  }
  try {
    (target as Record<string, unknown>)[key] = blocked;
  } catch {
    // Already frozen/locked.
  }
}

export function installSandboxHardening(): boolean {
  if (sandboxHardened) return true;
  sandboxHardened = true;
  const blocked = (): never => {
    throw new EvalError(
      'Dynamic code generation is disabled in the D3-Live sandbox.',
    );
  };
  lockProperty(globalThis, 'eval', blocked);
  lockProperty(globalThis, 'Function', blocked);
  const prototypes: unknown[] = [
    CapturedFunction.prototype,
    Object.getPrototypeOf(function* () {}),
    Object.getPrototypeOf(async () => {}),
    Object.getPrototypeOf(async function* () {}),
  ];
  for (const proto of prototypes) {
    lockProperty(proto, 'constructor', blocked);
    if (proto && typeof proto === 'object') {
      lockProperty(Object.getPrototypeOf(proto), 'constructor', blocked);
    }
  }
  // Install GC-safe Map/Set/WeakMap/WeakSet tables so author scripts cannot trigger embedded engine GC bugs.
  (globalThis as Record<string, unknown>)['Map'] = SafeMap;
  (globalThis as Record<string, unknown>)['Set'] = SafeSet;
  (globalThis as Record<string, unknown>)['WeakMap'] = SafeWeakMap;
  (globalThis as Record<string, unknown>)['WeakSet'] = SafeWeakSet;
  return true;
}

export interface CompileRequest {
  readonly sceneId?: string;
  readonly code: string;
  readonly data?: unknown;
  readonly state?: Record<string, unknown>;
  readonly width?: number;
  readonly height?: number;
  readonly theme?: string | Record<string, unknown>;
  readonly seed?: number;
  readonly maxNodes?: number;
  readonly trusted?: boolean;
  readonly currentColor?: string | number;
  readonly emitAe2d?: boolean;
  readonly includeSvg?: boolean;
}

export interface EmittedChartEvent {
  readonly name: string;
  readonly payload: unknown;
}

export interface CompileResult {
  readonly ok: boolean;
  readonly sceneId: string;
  readonly scene: D3Scene | null;
  readonly svg?: string;
  readonly ae2d?: Uint8Array;
  readonly diagnostics: readonly D3Diagnostic[];
  readonly emitted: readonly EmittedChartEvent[];
  readonly isStaticEligible: boolean;
}

export interface InputEventSpec {
  readonly type:
    | 'click'
    | 'pointerdown'
    | 'pointermove'
    | 'pointerup'
    | 'pointerenter'
    | 'pointerleave'
    | 'mouseover'
    | 'mouseout'
    | 'mousemove'
    | 'zoom'
    | 'dragstart'
    | 'drag'
    | 'dragend'
    | 'brush';
  readonly x?: number;
  readonly y?: number;
  readonly cx?: number;
  readonly cy?: number;
  readonly dx?: number;
  readonly dy?: number;
  readonly k?: number;
  readonly dk?: number;
  readonly targetId?: string;
  readonly selection?: unknown;
}

export interface DispatchResult {
  readonly ok: boolean;
  readonly sceneId: string;
  readonly hit: D3PickRegion | null;
  readonly mutated: boolean;
  readonly patches: readonly D3NodePatch[] | null;
  readonly scene: D3Scene;
  readonly svg?: string;
  readonly ae2d?: Uint8Array;
  readonly diagnostics: readonly D3Diagnostic[];
  readonly emitted: readonly EmittedChartEvent[];
}

interface MountedSession {
  readonly sceneId: string;
  readonly doc: VDocument;
  readonly nodeById: SafeMap<string, VNode>;
  width: number;
  height: number;
  trusted: boolean;
  currentColor: string | number | undefined;
  lastScene: D3Scene;
  emittedQueue: EmittedChartEvent[];
  /** The node under the pointer, for synthesized enter/leave (`mouseover`/`mouseout`). */
  hoverNode?: VNode;
}

const sessions = new SafeMap<string, MountedSession>();
const MAX_SESSIONS = 64;

function indexNodes(root: VNode, map: SafeMap<string, VNode>): void {
  map.set(root.id, root);
  if (root.authorId) map.set(root.authorId, root);
  map.set(root.internalId, root);
  for (const ch of root.children) indexNodes(ch, map);
}

function pointToSegDistSq(
  px: number,
  py: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): number {
  const dx = x1 - x0;
  const dy = y1 - y0;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= 1e-12) return (px - x0) ** 2 + (py - y0) ** 2;
  const t = Math.max(0, Math.min(1, ((px - x0) * dx + (py - y0) * dy) / lenSq));
  return (px - (x0 + t * dx)) ** 2 + (py - (y0 + t * dy)) ** 2;
}

function pointInFlatPolygon(
  poly: readonly number[],
  px: number,
  py: number,
): boolean {
  let inside = false;
  const n = poly.length;
  if (n < 6) return false;
  let j = n - 2;
  for (let i = 0; i + 1 < n; i += 2) {
    const xi = poly[i];
    const yi = poly[i + 1];
    const xj = poly[j];
    const yj = poly[j + 1];
    if (pointToSegDistSq(px, py, xj, yj, xi, yi) <= 1e-6) return true;
    if (yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) {
      inside = !inside;
    }
    j = i;
  }
  return inside;
}

function invertNodeLocalPoint(
  node: VNode,
  worldX: number,
  worldY: number,
): [number, number] {
  const chain: VNode[] = [];
  let cur: VNode | null = node;
  while (cur && cur.tag !== 'svg') {
    chain.push(cur);
    cur = cur.parentNode;
  }
  let x = worldX;
  let y = worldY;
  for (let i = chain.length - 1; i >= 0; i--) {
    const tf = chain[i].getAttribute('transform');
    if (!tf) continue;
    for (const m of tf.matchAll(/(translate|scale|rotate)\s*\(([^)]*)\)/g)) {
      const nums = m[2]
        .split(/[\s,]+/)
        .filter(Boolean)
        .map(Number);
      if (m[1] === 'translate') {
        x -= nums[0] || 0;
        y -= nums[1] || 0;
      } else if (m[1] === 'scale') {
        const sx = nums[0] ?? 1;
        const sy = nums[1] ?? sx;
        if (sx !== 0) x /= sx;
        if (sy !== 0) y /= sy;
      } else if (m[1] === 'rotate') {
        const rad = (-(nums[0] || 0) * Math.PI) / 180;
        const cx = nums[1] || 0;
        const cy = nums[2] || 0;
        const dx = x - cx;
        const dy = y - cy;
        const c = Math.cos(rad);
        const s = Math.sin(rad);
        x = cx + dx * c - dy * s;
        y = cy + dx * s + dy * c;
      }
    }
  }
  return [x, y];
}

function regionContainsPoint(
  pick: D3PickRegion,
  session: MountedSession,
  x: number,
  y: number,
): boolean {
  if (
    x < pick.x ||
    x > pick.x + pick.width ||
    y < pick.y ||
    y > pick.y + pick.height
  ) {
    return false;
  }
  if (pick.strokeSlop > 0 && pick.polygon.length >= 4) {
    const r2 = pick.strokeSlop * pick.strokeSlop;
    for (let i = 0; i + 3 < pick.polygon.length; i += 2) {
      if (
        pointToSegDistSq(
          x,
          y,
          pick.polygon[i],
          pick.polygon[i + 1],
          pick.polygon[i + 2],
          pick.polygon[i + 3],
        ) <= r2
      ) {
        return true;
      }
    }
    return false;
  }
  const targetNode = session.nodeById.get(pick.nodeId);
  if (targetNode?.tag === 'path') {
    const d = targetNode.getAttribute('d') ?? '';
    const moveMatches = d.match(/[Mm]/g);
    const host = getHostBridge();
    if (moveMatches && moveMatches.length > 1 && host?.pointInPath) {
      const [lx, ly] = invertNodeLocalPoint(targetNode, x, y);
      const fillRule =
        targetNode.getStyle('fill-rule') ||
        targetNode.getAttribute('fill-rule') ||
        'nonzero';
      return host.pointInPath(d, lx, ly, fillRule);
    }
  }
  if (pick.polygon.length >= 6) {
    return pointInFlatPolygon(pick.polygon, x, y);
  }
  return true;
}

function rankKind(kind: string): number {
  if (kind === 'mark' || kind === 'node') return 0;
  if (kind === 'edge') return 1;
  return 2;
}

export function hitTest(
  sceneId: string,
  x: number,
  y: number,
): D3PickRegion | null {
  const session = sessions.get(sceneId);
  if (!session) return null;
  let best: D3PickRegion | null = null;
  let bestArea = Infinity;
  let bestRank = 99;
  for (const pick of session.lastScene.picks) {
    if (!regionContainsPoint(pick, session, x, y)) continue;
    const r = rankKind(pick.kind);
    const area = Math.max(1, pick.width * pick.height);
    // Prefer marks over edges over groups; for overlapping marks, topmost (later in paint order)
    // wins unless the new hit is a much larger container (`area > bestArea * 4`).
    if (
      best === null ||
      r < bestRank ||
      (r === bestRank && area <= bestArea * 4)
    ) {
      best = pick;
      bestRank = r;
      bestArea = area;
    }
  }
  return best;
}

let inEvalUserScript = false;
/** The seeded generator of the render in progress (see `executeUserScript`). */
let scriptRandom: () => number = Math.random;

const SCRIPT_PARAMS = ['d3', 'svg', 'data', 'state', 'width', 'height', 'theme', 'emit', '__env'];

/**
 * Compiles the author's script into a function of `SCRIPT_PARAMS`.
 *
 * The script runs in a block inside the function, after lexical `document`, `window`, timer and
 * `performance` bindings from `__env` (see env.ts). The block lets scripts redeclare those names
 * and the parameters themselves (`const data = [...]`, `const svg = ...`), as they can in a
 * browser module.
 *
 * `Function(...)` parses the body on its own, so early errors and wrapper escapes (`}); ...`)
 * are rejected exactly as in a browser. The function that runs is then created by global eval of
 * the same body in a function expression: Boa's dynamic-function path mis-resolves `let`/`const`
 * bindings captured by nested closures (a panic in `PutLexicalValue`), while its eval path does
 * not. Hosts without eval run the `Function` result. The eval is strict, so a body that closes the
 * wrapper early runs at global scope without the script's parameters and declares nothing global:
 * it gains nothing the function body could not already do.
 */
function compileUserScript(code: string): (...args: unknown[]) => void {
  const body = `"use strict";\nconst {${ENV_NAMES.join(', ')}} = __env;\n{\n${code}\n}`;
  const checked = CapturedFunction(...SCRIPT_PARAMS, body) as (...args: unknown[]) => void;
  if (!CapturedEval) return checked;
  return CapturedEval(
    `"use strict";(function (${SCRIPT_PARAMS.join(', ')}) {\n${body}\n})`,
  ) as (...args: unknown[]) => void;
}

function executeUserScript(
  code: string,
  svgSel: Selection,
  dataVal: unknown,
  stateVal: Record<string, unknown>,
  width: number,
  height: number,
  themeVal: unknown,
  emitFn: (name: string, payload?: unknown) => void,
): void {
  if (inEvalUserScript) {
    throw new EvalError('Recursive D3-Live script evaluation is forbidden.');
  }
  getHostBridge()?.charge?.(1);
  inEvalUserScript = true;
  // Seed `Math.random` too while the script runs (random clip-path ids, jitter), so a render is
  // reproducible across engines. Event handlers see the host's generator.
  const hostRandom = Math.random;
  try {
    Math.random = scriptRandom;
    const fn = compileUserScript(code);
    const doc = (svgSel.node() as VNode).ownerDocument;
    fn(d3Namespace, svgSel, dataVal, stateVal, width, height, themeVal, emitFn, makeEnv(doc, width, height));
  } finally {
    Math.random = hostRandom;
    inEvalUserScript = false;
  }
}

function checkHasDynamicHandlers(root: VNode): boolean {
  const walk = (n: VNode): boolean => {
    if (n.listeners.size > 0) return true;
    for (const ch of n.children) {
      if (walk(ch)) return true;
    }
    return false;
  };
  return walk(root);
}

/**
 * Typed arrays in an emitted payload become index-keyed objects, as `JSON.stringify` makes them,
 * so every host sees the same shape (Boa's value bridge would otherwise drop their elements).
 */
function plainPayload(v: unknown, depth = 0): unknown {
  if (v === null || typeof v !== 'object' || depth > 32) return v;
  if (ArrayBuffer.isView(v) && !(v instanceof DataView)) {
    const out: Record<string, unknown> = {};
    const view = v as unknown as ArrayLike<unknown>;
    for (let i = 0; i < view.length; i++) out[String(i)] = view[i];
    return out;
  }
  if (Array.isArray(v)) {
    let changed = false;
    const mapped = v.map((x) => {
      const y = plainPayload(x, depth + 1);
      if (y !== x) changed = true;
      return y;
    });
    return changed ? mapped : v;
  }
  if (Object.getPrototypeOf(v) === Object.prototype) {
    let changed = false;
    const out: Record<string, unknown> = {};
    for (const [k, x] of Object.entries(v)) {
      const y = plainPayload(x, depth + 1);
      if (y !== x) changed = true;
      out[k] = y;
    }
    return changed ? out : v;
  }
  return v;
}

export function compile(req: CompileRequest): CompileResult {
  const sceneId = req.sceneId || 'default';
  const width = Math.max(1, Math.round(Number(req.width) || 360));
  const height = Math.max(1, Math.round(Number(req.height) || 240));
  const maxNodes = req.maxNodes ?? 10000;
  const code = String(req.code ?? '');

  if (code.length > 524288) {
    return {
      ok: false,
      sceneId,
      scene: null,
      diagnostics: [
        {
          code: 'DL202',
          severity: 'error',
          message: `Script length (${code.length} B) exceeds maximum (524288 B).`,
        },
      ],
      emitted: [],
      isStaticEligible: false,
    };
  }

  const rng = randomLcg(req.seed ?? 0x9e3779b9);
  setDefaultRandomSource(rng);
  scriptRandom = rng;

  const doc = new VDocument(width, height, maxNodes);
  setActiveDocument(doc);
  const emitted: EmittedChartEvent[] = [];
  const emitFn = (name: string, payload: unknown = null) => {
    if (emitted.length < 64) {
      emitted.push({name: String(name), payload: plainPayload(payload)});
    }
  };

  const svgSel = new Selection([[doc.svgRoot]], [doc.bodyNode]);
  const themeObj = resolveTheme(req.theme);

  try {
    executeUserScript(
      code,
      svgSel,
      req.data ?? [],
      req.state ?? {},
      width,
      height,
      themeObj,
      emitFn,
    );
  } catch (err) {
    const msg =
      err instanceof Error ? `${err.name}: ${err.message}` : String(err);
    const alreadyReported = doc.diagnostics.some((d) => d.severity === 'error');
    if (!alreadyReported) {
      const code =
        /DL204|loop iteration|recursion limit|stack size|exceeded .* ceiling/i.test(
          msg,
        )
          ? 'DL204'
          : /DL203|work budget|work units/i.test(msg)
            ? 'DL203'
            : err instanceof SyntaxError || /SyntaxError/i.test(msg)
              ? 'DL101'
              : 'DL102';
      doc.reportDiagnostic(code, 'error', msg);
    }
    return {
      ok: false,
      sceneId,
      scene: null,
      diagnostics: doc.diagnostics,
      emitted,
      isStaticEligible: false,
    };
  }

  const hasErrors = doc.diagnostics.some((d) => d.severity === 'error');
  if (hasErrors) {
    return {
      ok: false,
      sceneId,
      scene: null,
      diagnostics: doc.diagnostics,
      emitted,
      isStaticEligible: false,
    };
  }

  const scene = doc.toScene(sceneId, width, height);
  doc.clearDirtyTracking();

  const nodeById = new SafeMap<string, VNode>();
  indexNodes(doc.svgRoot, nodeById);

  if (!sessions.has(sceneId) && sessions.size >= MAX_SESSIONS) {
    const oldest = sessions.keys().next().value;
    if (oldest !== undefined) sessions.delete(oldest);
  }
  const session: MountedSession = {
    sceneId,
    doc,
    nodeById,
    width,
    height,
    trusted: req.trusted ?? true,
    currentColor: req.currentColor,
    lastScene: scene,
    emittedQueue: emitted,
  };
  sessions.set(sceneId, session);

  let ae2d: Uint8Array | undefined;
  const host = getHostBridge();
  if (req.emitAe2d && host?.lowerScene) {
    const report = host.lowerScene({
      sceneId,
      width: scene.width,
      height: scene.height,
      trusted: session.trusted,
      ...(session.currentColor !== undefined
        ? {currentColor: session.currentColor}
        : {}),
      tree: scene.tree,
    });
    ae2d = report.bytes;
  }

  const isStaticEligible =
    !checkHasDynamicHandlers(doc.svgRoot) &&
    scene.behaviors.length === 0 &&
    scene.tweens.length === 0 &&
    !scene.hasTimers &&
    !scene.measuredText;

  return {
    ok: true,
    sceneId,
    scene,
    ...(req.includeSvg ? {svg: doc.toSvgString(width, height)} : {}),
    ...(ae2d ? {ae2d} : {}),
    diagnostics: doc.diagnostics,
    emitted: emitted.slice(),
    isStaticEligible,
  };
}

export function validate(req: CompileRequest): {
  ok: boolean;
  diagnostics: readonly D3Diagnostic[];
  markCount: number;
  pickCount: number;
  isStaticEligible: boolean;
} {
  const res = compile({
    ...req,
    sceneId: `__validate_${req.sceneId || 'tmp'}`,
    emitAe2d: false,
  });
  drop(`__validate_${req.sceneId || 'tmp'}`);
  let markCount = 0;
  const countMarks = (n: {
    tag: string;
    children: ReadonlyArray<{tag: string; children: readonly unknown[]}>;
  }) => {
    if (
      n.tag !== 'svg' &&
      n.tag !== 'g' &&
      n.tag !== 'defs' &&
      n.tag !== 'clipPath'
    ) {
      markCount += 1;
    }
    for (const c of n.children) countMarks(c as typeof n);
  };
  if (res.scene) countMarks(res.scene.tree);
  return {
    ok: res.ok,
    diagnostics: res.diagnostics,
    markCount,
    pickCount: res.scene?.picks.length ?? 0,
    isStaticEligible: res.isStaticEligible,
  };
}

export function dispatch(
  sceneId: string,
  event: InputEventSpec,
  opts?: {emitAe2d?: boolean; includeSvg?: boolean},
): DispatchResult {
  const session = sessions.get(sceneId);
  if (!session) {
    throw new Error(`Unknown D3-Live sceneId: ${sceneId}`);
  }
  setActiveDocument(session.doc);
  session.doc.clearDirtyTracking();
  session.emittedQueue.length = 0;

  const px = round3(event.x ?? 0);
  const py = round3(event.y ?? 0);
  let hit: D3PickRegion | null = null;
  let targetNode: VNode | undefined;

  if (event.targetId) {
    targetNode = session.nodeById.get(event.targetId);
    hit =
      session.lastScene.picks.find(
        (p) => p.id === event.targetId || p.nodeId === event.targetId,
      ) ?? null;
  } else if (event.type === 'zoom') {
    const zoomEntry = session.lastScene.behaviors.find(
      (b) => b.kind === 'zoom',
    );
    if (zoomEntry) targetNode = session.nodeById.get(zoomEntry.targetNodeId);
  } else if (event.type === 'brush') {
    const brushEntry = session.lastScene.behaviors.find(
      (b) => b.kind === 'brush',
    );
    if (brushEntry) targetNode = session.nodeById.get(brushEntry.targetNodeId);
  } else {
    hit = hitTest(sceneId, px, py);
    if (hit) targetNode = session.nodeById.get(hit.nodeId);
  }

  if (event.type === 'zoom' && targetNode) {
    const rec = targetNode.listeners.get('__zoom');
    if (rec) {
      rec.callback.call(targetNode, event, targetNode.__data__);
    }
  } else if (event.type === 'brush' && targetNode) {
    const rec = targetNode.listeners.get('__brush');
    if (rec) {
      rec.callback.call(targetNode, event, targetNode.__data__);
    }
  } else if (
    (event.type === 'dragstart' ||
      event.type === 'drag' ||
      event.type === 'dragend') &&
    targetNode
  ) {
    let cur: VNode | null = targetNode;
    while (cur) {
      const rec = cur.listeners.get(`__${event.type}`);
      if (rec) {
        rec.callback.call(cur, event, cur.__data__);
        break;
      }
      cur = cur.parentNode;
    }
  } else {
    // Dispatch event and bubble up through ancestor `<g>` / `<svg>` elements.
    const fire = (node: VNode, type: string, aliases: string[]) => {
      const aliasTypes = new SafeSet<string>([type, ...aliases]);
      let stopped = false;
      let cur: VNode | null = node;
      while (cur && !stopped) {
        const domEvent = {
          type,
          x: px,
          y: py,
          offsetX: px,
          offsetY: py,
          clientX: px,
          clientY: py,
          target: node,
          currentTarget: cur,
          stopPropagation() {
            stopped = true;
          },
          preventDefault() {},
        };
        for (const rec of cur.listeners.values()) {
          if (aliasTypes.has(rec.type)) {
            rec.callback.call(cur, domEvent, cur.__data__);
          }
        }
        cur = cur.parentNode;
      }
    };
    const enter = ['mouseover', 'mouseenter'];
    const leave = ['mouseout', 'mouseleave'];
    const t = event.type;
    if (t === 'pointermove' || t === 'pointerleave' || t === 'pointerenter') {
      // Hosts only report moves and leaves: synthesize enter/leave when the hovered node changes.
      const prev = session.hoverNode;
      const next = t === 'pointerleave' ? undefined : targetNode;
      const gone = prev ?? (t === 'pointerleave' ? targetNode : undefined);
      if (gone && gone !== next) fire(gone, 'pointerleave', leave);
      if (next && next !== prev) fire(next, 'pointerenter', enter);
      if (next && t === 'pointermove') fire(next, t, ['mousemove']);
      session.hoverNode = next;
    } else if (targetNode) {
      fire(targetNode, t, t === 'pointerdown' ? ['mousedown'] : t === 'pointerup' ? ['mouseup'] : []);
    }
  }

  return finalizeSessionMutation(session, hit, opts);
}

export function step(
  sceneId: string,
  dtMs: number,
  opts?: {emitAe2d?: boolean; includeSvg?: boolean},
): DispatchResult {
  const session = sessions.get(sceneId);
  if (!session) {
    throw new Error(`Unknown D3-Live sceneId: ${sceneId}`);
  }
  setActiveDocument(session.doc);
  session.doc.clearDirtyTracking();
  session.emittedQueue.length = 0;

  advanceClock(session.doc, Math.max(0, dtMs));

  return finalizeSessionMutation(session, null, opts);
}

function finalizeSessionMutation(
  session: MountedSession,
  hit: D3PickRegion | null,
  opts?: {emitAe2d?: boolean; includeSvg?: boolean},
): DispatchResult {
  const patches = session.doc.collectIncrementalPatches();
  const mutated = patches === null || patches.length > 0;
  if (mutated) {
    session.lastScene = session.doc.toScene(
      session.sceneId,
      session.width,
      session.height,
    );
    if (patches === null) {
      session.nodeById.clear();
      indexNodes(session.doc.svgRoot, session.nodeById);
    }
  }
  session.doc.clearDirtyTracking();

  let ae2d: Uint8Array | undefined;
  const host = getHostBridge();
  if (opts?.emitAe2d && host?.lowerScene) {
    if (patches !== null) {
      ae2d = host.lowerScene({sceneId: session.sceneId, patches}).bytes;
    } else {
      ae2d = host.lowerScene({
        sceneId: session.sceneId,
        width: session.lastScene.width,
        height: session.lastScene.height,
        trusted: session.trusted,
        ...(session.currentColor !== undefined
          ? {currentColor: session.currentColor}
          : {}),
        tree: session.lastScene.tree,
      }).bytes;
    }
  }

  return {
    ok: true,
    sceneId: session.sceneId,
    hit,
    mutated,
    patches,
    scene: session.lastScene,
    ...(opts?.includeSvg
      ? {svg: session.doc.toSvgString(session.width, session.height)}
      : {}),
    ...(ae2d ? {ae2d} : {}),
    diagnostics: session.doc.diagnostics,
    emitted: session.emittedQueue.slice(),
  };
}

export function drop(sceneId: string): boolean {
  const existed = sessions.delete(sceneId);
  const host = getHostBridge();
  if (existed && host?.lowerScene) {
    try {
      host.lowerScene({sceneId, drop: true});
    } catch {
      // Ignore if never lowered on host.
    }
  }
  return existed;
}

export async function compileAsync(
  req: CompileRequest,
  loader?: ChunkLoaderFn,
): Promise<CompileResult> {
  await preloadChunks(String(req.code ?? ''), loader);
  return compile(req);
}

export {
  CHUNK_IDS,
  d3Namespace as d3,
  isChunkLoaded,
  loadedChunkIds,
  nativeKernels,
  preloadChunks,
  requiredChunks,
  type ChunkId,
  type ChunkLoaderFn,
};
