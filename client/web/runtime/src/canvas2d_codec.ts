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

// client/web/runtime/src/canvas2d_codec.ts
//
// The web half of the `<canvas>` draw contract, shared by the canvas2d plugin
// (trusted routes, in the page) and the sandbox runner (untrusted routes, in
// the frame) so the two cannot drift. It mirrors the host `ctx` that core
// gives mobile draw functions (`CANVAS_JS` in core/src/boa_runtime.rs):
//
//  * `createRecordingContext` is the `AeCanvas2D` facade. It exposes exactly
//    the core API surface (including `fillRoundRect`, `drawPath`, `width` /
//    `height`), validates arguments the way core does, mirrors properties
//    through save/restore, enforces the command cap and the per-frame time
//    ceiling, and records into a plain command list. Nothing is drawn until
//    the whole frame succeeds, so an over-budget or throwing frame leaves the
//    previous frame on screen, as on mobile.
//  * `replayCommands` draws a recording onto a real 2D context, applying the
//    device-pixel ratio and resolving `var(--token)` / `currentColor` paints.
//  * `makeFrame`, `readonlyView` and `resolveCanvasDrawFn` build the
//    `(ctx, frame, state, props)` arguments and find the draw function by
//    name without evaluating any source text.

import {AE} from './constants';

export type CanvasCommand =
  | ['set', string, unknown]
  | ['call', string, unknown[]];

export interface RecordedGradient {
  __ae_grad: 'linear' | 'radial';
  coords: number[];
  stops: Array<[number, string]>;
}

export interface CanvasTextMetrics {
  width: number;
  actualBoundingBoxAscent: number;
  actualBoundingBoxDescent: number;
}

export interface RecordOptions {
  width: number;
  height: number;
  /** Measures `text` in the CSS `font`. */
  measure: (font: string, text: string) => CanvasTextMetrics;
  /** Current time in ms (performance.now in the page). */
  now: () => number;
  /** Absolute time (same clock as `now`) past which ops throw. */
  deadline: number;
  /** Optional per-list caps (clamped to `SECURITY_CANVAS_MAX_*`). */
  limits?: Partial<ListLimits>;
}

export interface ListLimits {
  commands: number;
  bytes: number;
  cost: number;
}

export interface Recording {
  ctx: object;
  commands: CanvasCommand[];
  /** Set once the command, byte or cost cap dropped an op. */
  truncated(): boolean;
  /** Size of the recording in the AE2W encoding (`encodeCommands`). */
  bytes(): number;
  /** Raster cost of the recording (`commandCost`). */
  cost(): number;
}

const DEFAULTS: Record<string, string | number> = {
  fillStyle: '#000000',
  strokeStyle: '#000000',
  lineWidth: 1,
  lineCap: 'butt',
  lineJoin: 'miter',
  miterLimit: 10,
  lineDashOffset: 0,
  globalAlpha: 1,
  globalCompositeOperation: 'source-over',
  font: '10px sans-serif',
  textAlign: 'start',
  textBaseline: 'alphabetic',
  shadowColor: 'rgba(0, 0, 0, 0)',
  shadowBlur: 0,
  shadowOffsetX: 0,
  shadowOffsetY: 0,
};

/** Read-back, fingerprinting and cross-origin surfaces core leaves out. */
export const UNSUPPORTED_CANVAS_APIS = [
  'getImageData',
  'putImageData',
  'createImageData',
  'drawImage',
  'createPattern',
  'isPointInStroke',
  'toDataURL',
  'toBlob',
];

function fin(...xs: number[]): boolean {
  for (const x of xs) if (!Number.isFinite(x)) return false;
  return true;
}

/** Thrown when a frame runs past `SECURITY_CANVAS_EXECUTION_CEILING_MS`. */
export class CanvasBudgetError extends RangeError {
  constructor(op: string) {
    super(
      `RuntimeLimit: ${op}: script exceeded the ${AE.SECURITY_CANVAS_EXECUTION_CEILING_MS}ms execution ceiling`,
    );
    this.name = 'CanvasBudgetError';
  }
}

export function createRecordingContext(opts: RecordOptions): Recording {
  const commands: CanvasCommand[] = [];
  const gradients = new WeakSet<object>();
  let gradientCount = 0;
  let truncated = false;
  const maxCommands = Math.min(
    opts.limits?.commands ?? AE.SECURITY_CANVAS_MAX_COMMANDS,
    AE.SECURITY_CANVAS_MAX_COMMANDS,
  );
  const maxBytes = Math.min(
    opts.limits?.bytes ?? AE.SECURITY_CANVAS_MAX_BYTES,
    AE.SECURITY_CANVAS_MAX_BYTES,
  );
  const maxCost = Math.min(
    opts.limits?.cost ?? AE.SECURITY_CANVAS_MAX_COST,
    AE.SECURITY_CANVAS_MAX_COST,
  );
  const props: Record<string, unknown> = {...DEFAULTS};
  let lineDash: number[] = [];
  let ctm: [number, number, number, number, number, number] = [
    1, 0, 0, 1, 0, 0,
  ];
  const stack: Array<{
    props: Record<string, unknown>;
    lineDash: number[];
    ctm: [number, number, number, number, number, number];
  }> = [];
  let droppedSaves = 0;
  const hitSegs: PathSeg2D[] = [];
  // Bytes and raster cost in the AE2W encoding, matching core's `can_append_cost`.
  const strings = new Set<string>();
  const fresh: string[] = [];
  let bytes = AE2W_HEADER_BYTES + 2;
  let totalCost = 0;

  const checkDeadline = (op: string): void => {
    if (opts.now() > opts.deadline) throw new CanvasBudgetError(op);
  };
  const emit = (cmd: CanvasCommand): void => {
    checkDeadline(cmd[1]);
    if (truncated) return;
    fresh.length = 0;
    const byteCost = commandBytes(cmd, strings, fresh);
    const opCost = commandCost(cmd);
    if (
      byteCost < 0 ||
      commands.length >= maxCommands ||
      bytes + byteCost > maxBytes ||
      totalCost + opCost > maxCost
    ) {
      truncated = true;
      return;
    }
    for (const s of fresh) strings.add(s);
    bytes += byteCost;
    totalCost += opCost;
    commands.push(cmd);
  };
  const call = (name: string, args: unknown[]): void => {
    emit(['call', name, args]);
  };
  const set = (name: string, value: unknown): void => {
    emit(['set', name, value]);
  };
  const unsupported = (name: string) => () => {
    throw new TypeError('ctx.' + name + ' is not supported in Aether <canvas>');
  };
  const gradientRecords = new WeakMap<object, RecordedGradient>();
  const makeGradient = (kind: 'linear' | 'radial', coords: number[]) => {
    const rec: RecordedGradient = {__ae_grad: kind, coords, stops: []};
    const live =
      gradientCount < AE.SECURITY_CANVAS_MAX_GRADIENTS && fin(...coords);
    if (live) gradientCount++;
    const g = Object.freeze({
      addColorStop(offset: unknown, color: unknown) {
        checkDeadline('addColorStop');
        const o = Number(offset);
        if (!live || !Number.isFinite(o) || o < 0 || o > 1) return g;
        // Core keeps the first 32 stops of a gradient.
        if (rec.stops.length >= AE.CANVAS_MAX_GRADIENT_STOPS) return g;
        rec.stops.push([o, String(color)]);
        return g;
      },
    });
    if (live) gradientRecords.set(g, rec);
    if (live) gradients.add(g);
    return g;
  };

  let cur: [number, number] | null = null;
  let start: [number, number] | null = null;
  const ctmPt = (x: number, y: number): [number, number] => [
    ctm[0] * x + ctm[2] * y + ctm[4],
    ctm[1] * x + ctm[3] * y + ctm[5],
  ];
  const pushSeg = (seg: PathSeg2D): void => {
    if (hitSegs.length < AE.SECURITY_CANVAS_MAX_COMMANDS * 4) hitSegs.push(seg);
  };
  const concatCtm = (
    a: number,
    b: number,
    c: number,
    d: number,
    e: number,
    f: number,
  ): void => {
    ctm = [
      ctm[0] * a + ctm[2] * b,
      ctm[1] * a + ctm[3] * b,
      ctm[0] * c + ctm[2] * d,
      ctm[1] * c + ctm[3] * d,
      ctm[0] * e + ctm[2] * f + ctm[4],
      ctm[1] * e + ctm[3] * f + ctm[5],
    ];
  };
  const recordArcSegs = (
    cx: number,
    cy: number,
    rx: number,
    ry: number,
    rot: number,
    a0: number,
    a1: number,
    ccw: boolean,
  ): void => {
    const TAU = Math.PI * 2;
    let d = a1 - a0;
    let sweep: number;
    if (!ccw) {
      if (d >= TAU) sweep = TAU;
      else {
        d %= TAU;
        sweep = d < 0 ? d + TAU : d;
      }
    } else if (-d >= TAU) {
      sweep = -TAU;
    } else {
      d %= TAU;
      sweep = d > 0 ? d - TAU : d;
    }
    const cr = Math.cos(rot);
    const sr = Math.sin(rot);
    const pt = (ang: number): [number, number] => {
      const u = rx * Math.cos(ang);
      const v = ry * Math.sin(ang);
      return ctmPt(cx + u * cr - v * sr, cy + u * sr + v * cr);
    };
    const tan = (ang: number, k: number): [number, number] => {
      const u = -rx * Math.sin(ang) * k;
      const v = ry * Math.cos(ang) * k;
      const dx = u * cr - v * sr;
      const dy = u * sr + v * cr;
      return [ctm[0] * dx + ctm[2] * dy, ctm[1] * dx + ctm[3] * dy];
    };
    const p0 = pt(a0);
    if (cur === null) pushSeg(['M', p0[0], p0[1]]);
    else pushSeg(['L', p0[0], p0[1]]);
    if ((rx === 0 && ry === 0) || sweep === 0) return;
    const n = Math.max(1, Math.ceil(Math.abs(sweep) / (Math.PI / 2) - 1e-9));
    const step = sweep / n;
    const k = (4 / 3) * Math.tan(step / 4);
    for (let i = 0; i < n; i++) {
      const s = a0 + step * i;
      const e = s + step;
      const ps = pt(s);
      const pe = pt(e);
      const ts = tan(s, k);
      const te = tan(e, k);
      pushSeg([
        'C',
        ps[0] + ts[0],
        ps[1] + ts[1],
        pe[0] - te[0],
        pe[1] - te[1],
        pe[0],
        pe[1],
      ]);
    }
  };
  const moveTo = (x: number, y: number) => {
    call('moveTo', [x, y]);
    const p = ctmPt(x, y);
    pushSeg(['M', p[0], p[1]]);
    cur = [x, y];
    start = [x, y];
  };
  const lineTo = (x: number, y: number) => {
    if (cur === null) return moveTo(x, y);
    call('lineTo', [x, y]);
    const p = ctmPt(x, y);
    pushSeg(['L', p[0], p[1]]);
    cur = [x, y];
  };

  const ctx: Record<string, unknown> = {
    save() {
      call('save', []);
      if (stack.length >= AE.SECURITY_CANVAS_MAX_SAVE_DEPTH) {
        droppedSaves++;
        return;
      }
      stack.push({
        props: {...props},
        lineDash: lineDash.slice(),
        ctm: [...ctm] as [number, number, number, number, number, number],
      });
    },
    restore() {
      if (droppedSaves > 0) {
        droppedSaves--;
        call('restore', []);
        return;
      }
      const snap = stack.pop();
      if (!snap) return;
      call('restore', []);
      Object.assign(props, snap.props);
      lineDash = snap.lineDash;
      ctm = snap.ctm;
    },
    transform(
      a: unknown,
      b: unknown,
      c: unknown,
      d: unknown,
      e: unknown,
      f: unknown,
    ) {
      const m = [a, b, c, d, e, f].map(Number);
      if (fin(...m)) {
        concatCtm(m[0], m[1], m[2], m[3], m[4], m[5]);
        call('transform', m);
      }
    },
    setTransform(...args: unknown[]) {
      let m: number[];
      const a0 = args[0];
      if (a0 !== null && typeof a0 === 'object') {
        const o = a0 as Record<string, unknown>;
        m = [
          o['a'] !== undefined ? Number(o['a']) : 1,
          Number(o['b'] || 0),
          Number(o['c'] || 0),
          o['d'] !== undefined ? Number(o['d']) : 1,
          Number(o['e'] || 0),
          Number(o['f'] || 0),
        ];
      } else if (args.length === 0) {
        m = [1, 0, 0, 1, 0, 0];
      } else {
        m = args.slice(0, 6).map(Number);
      }
      if (m.length === 6 && fin(...m)) {
        ctm = [m[0], m[1], m[2], m[3], m[4], m[5]];
        call('setTransform', m);
      }
    },
    resetTransform() {
      ctm = [1, 0, 0, 1, 0, 0];
      call('resetTransform', []);
    },
    translate(x: unknown, y: unknown) {
      const a = [Number(x), Number(y)];
      if (fin(...a)) {
        concatCtm(1, 0, 0, 1, a[0], a[1]);
        call('translate', a);
      }
    },
    rotate(r: unknown) {
      const a = Number(r);
      if (fin(a)) {
        const c = Math.cos(a);
        const s = Math.sin(a);
        concatCtm(c, s, -s, c, 0, 0);
        call('rotate', [a]);
      }
    },
    scale(sx: unknown, sy?: unknown) {
      const a = [Number(sx), Number(sy !== undefined ? sy : sx)];
      if (fin(...a)) {
        concatCtm(a[0], 0, 0, a[1], 0, 0);
        call('scale', a);
      }
    },
    beginPath() {
      call('beginPath', []);
      hitSegs.length = 0;
      cur = null;
      start = null;
    },
    moveTo(x: unknown, y: unknown) {
      const a = [Number(x), Number(y)];
      if (fin(...a)) moveTo(a[0], a[1]);
    },
    lineTo(x: unknown, y: unknown) {
      const a = [Number(x), Number(y)];
      if (fin(...a)) lineTo(a[0], a[1]);
    },
    quadraticCurveTo(...args: unknown[]) {
      const a = args.slice(0, 4).map(Number);
      if (a.length < 4 || !fin(...a)) return;
      if (cur === null) moveTo(a[0], a[1]);
      call('quadraticCurveTo', a);
      const cp = ctmPt(a[0], a[1]);
      const ep = ctmPt(a[2], a[3]);
      pushSeg(['Q', cp[0], cp[1], ep[0], ep[1]]);
      cur = [a[2], a[3]];
    },
    bezierCurveTo(...args: unknown[]) {
      const a = args.slice(0, 6).map(Number);
      if (a.length < 6 || !fin(...a)) return;
      if (cur === null) moveTo(a[0], a[1]);
      call('bezierCurveTo', a);
      const c1 = ctmPt(a[0], a[1]);
      const c2 = ctmPt(a[2], a[3]);
      const ep = ctmPt(a[4], a[5]);
      pushSeg(['C', c1[0], c1[1], c2[0], c2[1], ep[0], ep[1]]);
      cur = [a[4], a[5]];
    },
    arc(
      x: unknown,
      y: unknown,
      r: unknown,
      s: unknown,
      e: unknown,
      ccw?: unknown,
    ) {
      const a = [x, y, r, s, e].map(Number);
      if (!fin(...a)) return;
      if (a[2] < 0) throw new RangeError('IndexSizeError: negative radius');
      const anti = Boolean(ccw);
      recordArcSegs(a[0], a[1], a[2], a[2], 0, a[3], a[4], anti);
      call('arc', [...a, anti]);
      cur = [a[0] + a[2] * Math.cos(a[4]), a[1] + a[2] * Math.sin(a[4])];
      if (start === null) {
        start = [a[0] + a[2] * Math.cos(a[3]), a[1] + a[2] * Math.sin(a[3])];
      }
    },
    ellipse(...args: unknown[]) {
      const a = args.slice(0, 7).map(Number);
      if (a.length < 7 || !fin(...a)) return;
      if (a[2] < 0 || a[3] < 0)
        throw new RangeError('IndexSizeError: negative radius');
      const anti = Boolean(args[7]);
      recordArcSegs(a[0], a[1], a[2], a[3], a[4], a[5], a[6], anti);
      call('ellipse', [...a, anti]);
      cur = null;
    },
    arcTo(...args: unknown[]) {
      const a = args.slice(0, 5).map(Number);
      if (a.length < 5 || !fin(...a)) return;
      if (a[4] < 0) throw new RangeError('IndexSizeError: negative radius');
      if (cur === null) moveTo(a[0], a[1]);
      const [x0, y0] = cur as [number, number];
      let ax = x0 - a[0];
      let ay = y0 - a[1];
      let bx = a[2] - a[0];
      let by = a[3] - a[1];
      const la = Math.hypot(ax, ay);
      const lb = Math.hypot(bx, by);
      const cross = ax * by - ay * bx;
      if (
        a[4] === 0 ||
        la === 0 ||
        lb === 0 ||
        Math.abs(cross) < 1e-9 * la * lb
      ) {
        const p = ctmPt(a[0], a[1]);
        pushSeg(['L', p[0], p[1]]);
      } else {
        ax /= la;
        ay /= la;
        bx /= lb;
        by /= lb;
        const half =
          Math.acos(Math.max(-1, Math.min(1, ax * bx + ay * by))) / 2;
        const dist = a[4] / Math.tan(half);
        const mx = ax + bx;
        const my = ay + by;
        const ml = Math.hypot(mx, my);
        const cd = a[4] / Math.sin(half);
        const cx = a[0] + (mx / ml) * cd;
        const cy = a[1] + (my / ml) * cd;
        const a0 = Math.atan2(a[1] + ay * dist - cy, a[0] + ax * dist - cx);
        let sweep =
          Math.atan2(a[1] + by * dist - cy, a[0] + bx * dist - cx) - a0;
        while (sweep > Math.PI) sweep -= Math.PI * 2;
        while (sweep < -Math.PI) sweep += Math.PI * 2;
        recordArcSegs(cx, cy, a[4], a[4], 0, a0, a0 + sweep, sweep < 0);
      }
      call('arcTo', a);
      cur = null;
    },
    rect(...args: unknown[]) {
      const a = args.slice(0, 4).map(Number);
      if (a.length < 4 || !fin(...a)) return;
      call('rect', a);
      const p0 = ctmPt(a[0], a[1]);
      const p1 = ctmPt(a[0] + a[2], a[1]);
      const p2 = ctmPt(a[0] + a[2], a[1] + a[3]);
      const p3 = ctmPt(a[0], a[1] + a[3]);
      pushSeg(['M', p0[0], p0[1]]);
      pushSeg(['L', p1[0], p1[1]]);
      pushSeg(['L', p2[0], p2[1]]);
      pushSeg(['L', p3[0], p3[1]]);
      pushSeg(['Z']);
      cur = [a[0], a[1]];
      start = [a[0], a[1]];
    },
    roundRect(x: unknown, y: unknown, w: unknown, h: unknown, radii?: unknown) {
      const a = [x, y, w, h].map(Number);
      let r: unknown = Array.isArray(radii) ? radii[0] : radii;
      if (r !== null && typeof r === 'object') r = (r as {x?: unknown}).x;
      const rn = Number(r || 0);
      if (!fin(...a, rn)) return;
      if (rn < 0) throw new RangeError('IndexSizeError: negative radius');
      const rc = Math.min(rn, Math.abs(a[2]) / 2, Math.abs(a[3]) / 2);
      call('roundRect', [...a, rc]);
      const p0 = ctmPt(a[0], a[1]);
      const p1 = ctmPt(a[0] + a[2], a[1]);
      const p2 = ctmPt(a[0] + a[2], a[1] + a[3]);
      const p3 = ctmPt(a[0], a[1] + a[3]);
      if (rc === 0) {
        pushSeg(['M', p0[0], p0[1]]);
        pushSeg(['L', p1[0], p1[1]]);
        pushSeg(['L', p2[0], p2[1]]);
        pushSeg(['L', p3[0], p3[1]]);
        pushSeg(['Z']);
      } else {
        const sx = a[2] < 0 ? -1 : 1;
        const sy = a[3] < 0 ? -1 : 1;
        const rx = rc * sx;
        const ry = rc * sy;
        const k = 1 - 0.5522848;
        const [x0, y0, x1, y1] = [a[0], a[1], a[0] + a[2], a[1] + a[3]];
        const m0 = ctmPt(x0 + rx, y0);
        pushSeg(['M', m0[0], m0[1]]);
        const l0 = ctmPt(x1 - rx, y0);
        pushSeg(['L', l0[0], l0[1]]);
        const c0a = ctmPt(x1 - rx * k, y0);
        const c0b = ctmPt(x1, y0 + ry * k);
        const c0e = ctmPt(x1, y0 + ry);
        pushSeg(['C', c0a[0], c0a[1], c0b[0], c0b[1], c0e[0], c0e[1]]);
        const l1 = ctmPt(x1, y1 - ry);
        pushSeg(['L', l1[0], l1[1]]);
        const c1a = ctmPt(x1, y1 - ry * k);
        const c1b = ctmPt(x1 - rx * k, y1);
        const c1e = ctmPt(x1 - rx, y1);
        pushSeg(['C', c1a[0], c1a[1], c1b[0], c1b[1], c1e[0], c1e[1]]);
        const l2 = ctmPt(x0 + rx, y1);
        pushSeg(['L', l2[0], l2[1]]);
        const c2a = ctmPt(x0 + rx * k, y1);
        const c2b = ctmPt(x0, y1 - ry * k);
        const c2e = ctmPt(x0, y1 - ry);
        pushSeg(['C', c2a[0], c2a[1], c2b[0], c2b[1], c2e[0], c2e[1]]);
        const l3 = ctmPt(x0, y0 + ry);
        pushSeg(['L', l3[0], l3[1]]);
        const c3a = ctmPt(x0, y0 + ry * k);
        const c3b = ctmPt(x0 + rx * k, y0);
        pushSeg(['C', c3a[0], c3a[1], c3b[0], c3b[1], m0[0], m0[1]]);
        pushSeg(['Z']);
      }
      cur = [a[0], a[1]];
      start = [a[0], a[1]];
    },
    closePath() {
      call('closePath', []);
      if (start !== null) {
        pushSeg(['Z']);
        cur = [start[0], start[1]];
      }
    },
    fill(rule?: unknown) {
      call('fill', [rule === 'evenodd' ? 'evenodd' : 'nonzero']);
    },
    stroke() {
      call('stroke', []);
    },
    clip(rule?: unknown) {
      call('clip', [rule === 'evenodd' ? 'evenodd' : 'nonzero']);
    },
    clearRect(...args: unknown[]) {
      const a = args.slice(0, 4).map(Number);
      if (a.length === 4 && fin(...a)) call('clearRect', a);
    },
    fillRect(...args: unknown[]) {
      const a = args.slice(0, 4).map(Number);
      if (a.length === 4 && fin(...a)) call('fillRect', a);
    },
    strokeRect(...args: unknown[]) {
      const a = args.slice(0, 4).map(Number);
      if (a.length === 4 && fin(...a)) call('strokeRect', a);
    },
    fillRoundRect(
      x: unknown,
      y: unknown,
      w: unknown,
      h: unknown,
      rx?: unknown,
      ry?: unknown,
    ) {
      const rxn = Number(rx || 0);
      const a = [
        Number(x),
        Number(y),
        Number(w),
        Number(h),
        rxn,
        Number(ry !== undefined ? ry : rxn),
      ];
      if (fin(...a)) call('fillRoundRect', a);
    },
    fillText(text: unknown, x: unknown, y: unknown) {
      const a = [Number(x), Number(y)];
      if (fin(...a)) call('fillText', [String(text), a[0], a[1]]);
    },
    // Core has no stroked-text opcode and draws outlines filled; so does
    // the web, so a canvas looks the same everywhere.
    strokeText(text: unknown, x: unknown, y: unknown) {
      const a = [Number(x), Number(y)];
      if (fin(...a)) call('fillText', [String(text), a[0], a[1]]);
    },
    measureText(text: unknown) {
      checkDeadline('measureText');
      return Object.freeze({
        ...opts.measure(String(props['font']), String(text)),
      });
    },
    setLineDash(segments: unknown) {
      if (!Array.isArray(segments)) return;
      let copy: number[] = [];
      for (const s of segments) {
        const n = Number(s);
        if (!Number.isFinite(n) || n < 0) return;
        copy.push(n);
      }
      // As core: at most 16 entries, an odd list doubled (then cut to 16),
      // and an all-zero list is a solid line.
      copy = copy.slice(0, AE.CANVAS_MAX_DASH_ENTRIES);
      if (copy.length % 2 === 1)
        copy = copy.concat(copy).slice(0, AE.CANVAS_MAX_DASH_ENTRIES);
      if (copy.every((n) => n === 0)) copy = [];
      lineDash = copy;
      call('setLineDash', [copy.slice()]);
    },
    getLineDash() {
      return lineDash.slice();
    },
    createLinearGradient(...args: unknown[]) {
      return makeGradient('linear', args.slice(0, 4).map(Number));
    },
    createRadialGradient(...args: unknown[]) {
      return makeGradient('radial', args.slice(0, 6).map(Number));
    },
    drawPath(d: unknown) {
      appendSvgPath(String(d), {
        moveTo: (x, y) => moveTo(x, y),
        lineTo: (x, y) => lineTo(x, y),
        cubicTo: (a, b, c, e, x, y) => {
          if (cur === null) moveTo(a, b);
          call('bezierCurveTo', [a, b, c, e, x, y]);
          const c1 = ctmPt(a, b);
          const c2 = ctmPt(c, e);
          const ep = ctmPt(x, y);
          pushSeg(['C', c1[0], c1[1], c2[0], c2[1], ep[0], ep[1]]);
          cur = [x, y];
        },
        quadTo: (a, b, x, y) => {
          if (cur === null) moveTo(a, b);
          call('quadraticCurveTo', [a, b, x, y]);
          const cp = ctmPt(a, b);
          const ep = ctmPt(x, y);
          pushSeg(['Q', cp[0], cp[1], ep[0], ep[1]]);
          cur = [x, y];
        },
        close: () => {
          call('closePath', []);
          if (start !== null) {
            pushSeg(['Z']);
            cur = [start[0], start[1]];
          }
        },
      });
    },
    isPointInPath(x: unknown, y: unknown, fillRule?: unknown): boolean {
      checkDeadline('isPointInPath');
      return pointInPath2D(
        hitSegs,
        Number(x),
        Number(y),
        typeof fillRule === 'string' && fillRule.toLowerCase() === 'evenodd',
      );
    },
  };
  for (const name of UNSUPPORTED_CANVAS_APIS) ctx[name] = unsupported(name);

  const numProp = (
    name: string,
    valid?: (n: number) => boolean,
  ): PropertyDescriptor => ({
    get: () => props[name],
    set: (v: unknown) => {
      const n = Number(v);
      if (!Number.isFinite(n) || (valid && !valid(n))) return;
      props[name] = n;
      set(name, n);
    },
    enumerable: true,
  });
  const strProp = (name: string): PropertyDescriptor => ({
    get: () => props[name],
    set: (v: unknown) => {
      props[name] = String(v);
      set(name, props[name]);
    },
    enumerable: true,
  });
  const paintProp = (name: string): PropertyDescriptor => ({
    get: () => props[name],
    set: (v: unknown) => {
      if (v !== null && typeof v === 'object') {
        // Only gradients this frame created; anything else is ignored.
        const rec = gradients.has(v) ? gradientRecords.get(v) : undefined;
        if (!rec) return;
        props[name] = v;
        // The stops as of now, as core snapshots a gradient when it is set.
        set(name, {
          __ae_grad: rec.__ae_grad,
          coords: rec.coords.slice(),
          stops: rec.stops.slice(),
        });
        return;
      }
      props[name] = String(v);
      set(name, props[name]);
    },
    enumerable: true,
  });
  Object.defineProperties(ctx, {
    width: {get: () => opts.width, enumerable: true},
    height: {get: () => opts.height, enumerable: true},
    fillStyle: paintProp('fillStyle'),
    strokeStyle: paintProp('strokeStyle'),
    lineWidth: numProp('lineWidth', (n) => n > 0),
    lineCap: strProp('lineCap'),
    lineJoin: strProp('lineJoin'),
    miterLimit: numProp('miterLimit', (n) => n > 0),
    lineDashOffset: numProp('lineDashOffset'),
    globalAlpha: numProp('globalAlpha', (n) => n >= 0 && n <= 1),
    globalCompositeOperation: strProp('globalCompositeOperation'),
    font: strProp('font'),
    textAlign: strProp('textAlign'),
    textBaseline: strProp('textBaseline'),
    shadowBlur: numProp('shadowBlur', (n) => n >= 0),
    shadowOffsetX: numProp('shadowOffsetX'),
    shadowOffsetY: numProp('shadowOffsetY'),
    shadowColor: strProp('shadowColor'),
  });

  return {
    ctx: Object.freeze(ctx),
    commands,
    truncated: () => truncated,
    bytes: () => bytes,
    cost: () => totalCost,
  };
}

interface PathSink {
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  cubicTo(
    c1x: number,
    c1y: number,
    c2x: number,
    c2y: number,
    x: number,
    y: number,
  ): void;
  quadTo(cx: number, cy: number, x: number, y: number): void;
  close(): void;
}

/**
 * Appends SVG path data to `sink` (M/L/H/V/C/S/Q/T/A/Z, absolute and
 * relative). Arcs become cubics. Parsing stops at the first malformed
 * segment, keeping what came before, as SVG renderers do.
 */
export function appendSvgPath(d: string, sink: PathSink): void {
  const tokens =
    d.match(
      /[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g,
    ) || [];
  let i = 0;
  let cmd = '';
  let x = 0;
  let y = 0;
  let sx = 0;
  let sy = 0;
  let lastCtrl: [number, number] | null = null;
  let lastCmd = '';
  const isCmd = (t: string | undefined) =>
    t !== undefined && /^[A-Za-z]$/.test(t);
  const num = (): number => {
    const t = tokens[i];
    if (t === undefined || isCmd(t)) throw new Error('path');
    i++;
    return Number(t);
  };
  const flag = (): boolean => {
    const t = tokens[i];
    if (t === '0' || t === '1') {
      i++;
      return t === '1';
    }
    // Compact flags ("a1 1 0 01 5 5"): split off the first digit.
    if (t !== undefined && /^[01]/.test(t) && !isCmd(t)) {
      tokens[i] = t.slice(1);
      return t[0] === '1';
    }
    throw new Error('path');
  };
  try {
    while (i < tokens.length) {
      if (isCmd(tokens[i])) {
        cmd = tokens[i++];
      } else if (!cmd) {
        return;
      }
      const rel = cmd === cmd.toLowerCase();
      const ox = rel ? x : 0;
      const oy = rel ? y : 0;
      switch (cmd.toUpperCase()) {
        case 'M': {
          x = ox + num();
          y = oy + num();
          sink.moveTo(x, y);
          sx = x;
          sy = y;
          lastCtrl = null;
          // Subsequent pairs are implicit linetos.
          cmd = rel ? 'l' : 'L';
          break;
        }
        case 'L':
          x = ox + num();
          y = oy + num();
          sink.lineTo(x, y);
          lastCtrl = null;
          break;
        case 'H':
          x = ox + num();
          sink.lineTo(x, y);
          lastCtrl = null;
          break;
        case 'V':
          y = oy + num();
          sink.lineTo(x, y);
          lastCtrl = null;
          break;
        case 'C': {
          const c1x = ox + num();
          const c1y = oy + num();
          const c2x = ox + num();
          const c2y = oy + num();
          x = ox + num();
          y = oy + num();
          sink.cubicTo(c1x, c1y, c2x, c2y, x, y);
          lastCtrl = [c2x, c2y];
          break;
        }
        case 'S': {
          const refl: [number, number] | null =
            lastCtrl && /[CS]/i.test(lastCmd) ? lastCtrl : null;
          const c1x = refl ? 2 * x - refl[0] : x;
          const c1y = refl ? 2 * y - refl[1] : y;
          const c2x = ox + num();
          const c2y = oy + num();
          x = ox + num();
          y = oy + num();
          sink.cubicTo(c1x, c1y, c2x, c2y, x, y);
          lastCtrl = [c2x, c2y];
          break;
        }
        case 'Q': {
          const cx = ox + num();
          const cy = oy + num();
          x = ox + num();
          y = oy + num();
          sink.quadTo(cx, cy, x, y);
          lastCtrl = [cx, cy];
          break;
        }
        case 'T': {
          const refl: [number, number] | null =
            lastCtrl && /[QT]/i.test(lastCmd) ? lastCtrl : null;
          const cx: number = refl ? 2 * x - refl[0] : x;
          const cy: number = refl ? 2 * y - refl[1] : y;
          x = ox + num();
          y = oy + num();
          sink.quadTo(cx, cy, x, y);
          lastCtrl = [cx, cy];
          break;
        }
        case 'A': {
          const rx = Math.abs(num());
          const ry = Math.abs(num());
          const rot = num();
          const large = flag();
          const sweep = flag();
          const ex = ox + num();
          const ey = oy + num();
          arcToCubics(x, y, rx, ry, rot, large, sweep, ex, ey, sink);
          x = ex;
          y = ey;
          lastCtrl = null;
          break;
        }
        case 'Z':
          sink.close();
          x = sx;
          y = sy;
          lastCtrl = null;
          break;
        default:
          return;
      }
      lastCmd = cmd;
    }
  } catch (_) {
    // Malformed tail: keep the segments already appended.
  }
}

/** SVG endpoint arc to cubics (SVG 1.1 implementation notes F.6). */
function arcToCubics(
  x1: number,
  y1: number,
  rx: number,
  ry: number,
  rotDeg: number,
  large: boolean,
  sweep: boolean,
  x2: number,
  y2: number,
  sink: PathSink,
): void {
  if (x1 === x2 && y1 === y2) return;
  if (rx === 0 || ry === 0) {
    sink.lineTo(x2, y2);
    return;
  }
  const phi = (rotDeg * Math.PI) / 180;
  const cp = Math.cos(phi);
  const sp = Math.sin(phi);
  const dx = (x1 - x2) / 2;
  const dy = (y1 - y2) / 2;
  const x1p = cp * dx + sp * dy;
  const y1p = -sp * dx + cp * dy;
  const lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if (lambda > 1) {
    const s = Math.sqrt(lambda);
    rx *= s;
    ry *= s;
  }
  const num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
  const den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
  let coef = Math.sqrt(Math.max(0, num / den));
  if (large === sweep) coef = -coef;
  const cxp = (coef * (rx * y1p)) / ry;
  const cyp = (coef * -(ry * x1p)) / rx;
  const cx = cp * cxp - sp * cyp + (x1 + x2) / 2;
  const cy = sp * cxp + cp * cyp + (y1 + y2) / 2;
  const ang = (ux: number, uy: number, vx: number, vy: number) => {
    const a = Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
    return a;
  };
  const t1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry);
  let dt = ang(
    (x1p - cxp) / rx,
    (y1p - cyp) / ry,
    (-x1p - cxp) / rx,
    (-y1p - cyp) / ry,
  );
  if (!sweep && dt > 0) dt -= 2 * Math.PI;
  if (sweep && dt < 0) dt += 2 * Math.PI;
  const n = Math.max(1, Math.ceil(Math.abs(dt) / (Math.PI / 2) - 1e-9));
  const step = dt / n;
  const k = (4 / 3) * Math.tan(step / 4);
  const pt = (a: number): [number, number] => {
    const u = rx * Math.cos(a);
    const v = ry * Math.sin(a);
    return [cx + u * cp - v * sp, cy + u * sp + v * cp];
  };
  const tan = (a: number): [number, number] => {
    const u = -rx * Math.sin(a) * k;
    const v = ry * Math.cos(a) * k;
    return [u * cp - v * sp, u * sp + v * cp];
  };
  for (let j = 0; j < n; j++) {
    const s = t1 + step * j;
    const e = s + step;
    const ps = pt(s);
    const pe = pt(e);
    const ts = tan(s);
    const te = tan(e);
    sink.cubicTo(
      ps[0] + ts[0],
      ps[1] + ts[1],
      pe[0] - te[0],
      pe[1] - te[1],
      pe[0],
      pe[1],
    );
  }
}

const REPLAY_METHODS = new Set([
  'save',
  'restore',
  'transform',
  'translate',
  'rotate',
  'scale',
  'beginPath',
  'moveTo',
  'lineTo',
  'quadraticCurveTo',
  'bezierCurveTo',
  'arc',
  'ellipse',
  'arcTo',
  'rect',
  'roundRect',
  'closePath',
  'fill',
  'stroke',
  'clip',
  'clearRect',
  'fillRect',
  'strokeRect',
  'fillText',
  'setLineDash',
]);
const REPLAY_PROPS = new Set(Object.keys(DEFAULTS));
const PAINT_PROPS = new Set(['fillStyle', 'strokeStyle', 'shadowColor']);

function roundRectPath(
  p: {
    moveTo(x: number, y: number): void;
    arcTo(...a: number[]): void;
    lineTo(x: number, y: number): void;
    closePath(): void;
  },
  x: number,
  y: number,
  w: number,
  h: number,
  rx: number,
  ry: number,
): void {
  const r = Math.max(0, Math.min(rx, ry, Math.abs(w) / 2, Math.abs(h) / 2));
  if (r === 0) {
    p.moveTo(x, y);
    p.lineTo(x + w, y);
    p.lineTo(x + w, y + h);
    p.lineTo(x, y + h);
    p.closePath();
    return;
  }
  p.moveTo(x + r, y);
  p.arcTo(x + w, y, x + w, y + h, r);
  p.arcTo(x + w, y + h, x, y + h, r);
  p.arcTo(x, y + h, x, y, r);
  p.arcTo(x, y, x + w, y, r);
  p.closePath();
}

/**
 * Draws `commands` onto `ctx`: clears the backing store, applies the
 * device-pixel ratio as the base transform (so `setTransform` /
 * `resetTransform` stay in logical units, as on mobile), and balances any
 * saves the frame left open. `resolvePaint` maps `var(--token)` /
 * `currentColor` to a concrete color.
 */
export function replayCommands(
  ctx: CanvasRenderingContext2D,
  commands: readonly CanvasCommand[],
  dpr: number,
  resolvePaint: (value: string) => string = (v) => v,
): void {
  const c = ctx as unknown as Record<string, unknown>;
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(
    0,
    0,
    ctx.canvas ? ctx.canvas.width : 0,
    ctx.canvas ? ctx.canvas.height : 0,
  );
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  let depth = 0;
  const revive = (val: unknown): unknown => {
    if (
      val !== null &&
      typeof val === 'object' &&
      (val as RecordedGradient).__ae_grad
    ) {
      const g = val as RecordedGradient;
      const k = g.coords || [];
      let grad: CanvasGradient | null = null;
      try {
        grad =
          g.__ae_grad === 'linear'
            ? ctx.createLinearGradient(
                k[0] || 0,
                k[1] || 0,
                k[2] || 0,
                k[3] || 0,
              )
            : ctx.createRadialGradient(
                k[0] || 0,
                k[1] || 0,
                k[2] || 0,
                k[3] || 0,
                k[4] || 0,
                k[5] || 0,
              );
        for (const s of g.stops || [])
          grad.addColorStop(Number(s[0]) || 0, resolvePaint(String(s[1])));
      } catch (_) {
        return null;
      }
      return grad;
    }
    return typeof val === 'string' ? resolvePaint(val) : val;
  };
  for (const entry of commands) {
    if (!Array.isArray(entry)) continue;
    const kind = entry[0];
    const name = String(entry[1]);
    try {
      if (kind === 'set') {
        if (!REPLAY_PROPS.has(name)) continue;
        const v = PAINT_PROPS.has(name) ? revive(entry[2]) : entry[2];
        if (v !== null) c[name] = v;
        continue;
      }
      if (kind !== 'call') continue;
      const a = (Array.isArray(entry[2]) ? entry[2] : []) as number[];
      switch (name) {
        case 'setTransform':
          ctx.setTransform(
            a[0] * dpr,
            a[1] * dpr,
            a[2] * dpr,
            a[3] * dpr,
            a[4] * dpr,
            a[5] * dpr,
          );
          break;
        case 'resetTransform':
          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
          break;
        case 'fillRoundRect':
          if (typeof Path2D === 'function') {
            const p = new Path2D();
            roundRectPath(p, a[0], a[1], a[2], a[3], a[4], a[5]);
            ctx.fill(p);
          }
          break;
        case 'roundRect':
          if (
            typeof (ctx as unknown as {roundRect?: unknown}).roundRect ===
            'function'
          ) {
            ctx.roundRect(a[0], a[1], a[2], a[3], a[4]);
          } else {
            roundRectPath(ctx, a[0], a[1], a[2], a[3], a[4], a[4]);
          }
          break;
        case 'fill':
          ctx.fill(String(a[0]) as CanvasFillRule);
          break;
        case 'clip':
          ctx.clip(String(a[0]) as CanvasFillRule);
          break;
        case 'setLineDash':
          ctx.setLineDash((entry[2] as unknown[])[0] as number[]);
          break;
        case 'save':
          depth++;
          ctx.save();
          break;
        case 'restore':
          if (depth > 0) {
            depth--;
            ctx.restore();
          }
          break;
        default:
          if (REPLAY_METHODS.has(name) && typeof c[name] === 'function') {
            (c[name] as (...args: unknown[]) => void).apply(ctx, a);
          }
      }
    } catch (_) {
      // One bad op (e.g. an unparsable color) does not lose the frame.
    }
  }
  while (depth-- > 0) ctx.restore();
  ctx.restore();
}

// ── AE2W: the binary form of a recording ────────────────────────────────
// What a sandboxed draw function's frame crosses the frame boundary as (a
// transferred ArrayBuffer, not a structured-cloned command array), and the
// size model the recorder's byte cap counts in. It mirrors core's AE2D
// (little-endian, a 1-byte opcode then a fixed payload, f32 numbers, a
// sticky cap at SECURITY_CANVAS_MAX_BYTES) but keeps the web's richer ops
// (setTransform, ellipse, arcTo, roundRect) and its paints as strings, which
// the page resolves (`var(--token)`, `currentColor`) only at replay.
//
//   header (16): magic "AE2W" | version u16 | flags u16 | count u32 |
//                string-table offset u32
//   ops:         u8 opcode, then the payload its spec below describes
//   strings:     u16 count, then per string u16 byte length + UTF-8 bytes;
//                ops refer to strings by u16 index, so a repeated color or
//                font costs 2 bytes after its first use.

export const AE2W_MAGIC = 0x57324541; // "AE2W" read as a little-endian u32
export const AE2W_VERSION = 1;
export const AE2W_HEADER_BYTES = 16;
/** Header flag: the cap dropped ops; the ones kept are still well-formed. */
export const AE2W_FLAG_TRUNCATED = 0x0001;
const MAX_STRING_BYTES = 0xffff;

// Payload specs: f = f32, b = u8 boolean, r = u8 fill rule (1 = evenodd),
// s = u16 string index, D = u8 count + f32 dash entries, p = a paint
// (u8 tag: 0 string + s, 1 linear / 2 radial + 4 / 6 f32 coords + u8 stop
// count + per stop f32 offset and s color).
const CALL_SPECS: ReadonlyArray<readonly [string, string]> = [
  ['save', ''],
  ['restore', ''],
  ['transform', 'ffffff'],
  ['setTransform', 'ffffff'],
  ['resetTransform', ''],
  ['translate', 'ff'],
  ['rotate', 'f'],
  ['scale', 'ff'],
  ['beginPath', ''],
  ['moveTo', 'ff'],
  ['lineTo', 'ff'],
  ['quadraticCurveTo', 'ffff'],
  ['bezierCurveTo', 'ffffff'],
  ['arc', 'fffffb'],
  ['ellipse', 'fffffffb'],
  ['arcTo', 'fffff'],
  ['rect', 'ffff'],
  ['roundRect', 'fffff'],
  ['closePath', ''],
  ['fill', 'r'],
  ['stroke', ''],
  ['clip', 'r'],
  ['clearRect', 'ffff'],
  ['fillRect', 'ffff'],
  ['strokeRect', 'ffff'],
  ['fillRoundRect', 'ffffff'],
  ['fillText', 'sff'],
  ['setLineDash', 'D'],
];
const SET_SPECS: ReadonlyArray<readonly [string, string]> = [
  ['fillStyle', 'p'],
  ['strokeStyle', 'p'],
  ['lineWidth', 'f'],
  ['lineCap', 's'],
  ['lineJoin', 's'],
  ['miterLimit', 'f'],
  ['lineDashOffset', 'f'],
  ['globalAlpha', 'f'],
  ['globalCompositeOperation', 's'],
  ['font', 's'],
  ['textAlign', 's'],
  ['textBaseline', 's'],
  ['shadowColor', 's'],
  ['shadowBlur', 'f'],
  ['shadowOffsetX', 'f'],
  ['shadowOffsetY', 'f'],
];
const OP_CALL_BASE = 0x01;
const OP_SET_BASE = 0x40;

interface OpInfo {
  op: number;
  name: string;
  spec: string;
  set: boolean;
}
const OPS_BY_NAME = new Map<string, OpInfo>();
const OPS_BY_CODE: Array<OpInfo | undefined> = [];
CALL_SPECS.forEach(([name, spec], i) => {
  const info = {op: OP_CALL_BASE + i, name, spec, set: false};
  OPS_BY_NAME.set('call:' + name, info);
  OPS_BY_CODE[info.op] = info;
});
SET_SPECS.forEach(([name, spec], i) => {
  const info = {op: OP_SET_BASE + i, name, spec, set: true};
  OPS_BY_NAME.set('set:' + name, info);
  OPS_BY_CODE[info.op] = info;
});

/** UTF-8 length of `s` as TextEncoder writes it (lone surrogates: 3). */
export function utf8Length(s: string): number {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      const d = s.charCodeAt(i + 1);
      if (d >= 0xdc00 && d <= 0xdfff) {
        n += 4;
        i++;
      } else {
        n += 3;
      }
    } else n += 3;
  }
  return n;
}

function isGradient(v: unknown): v is RecordedGradient {
  return (
    v !== null &&
    typeof v === 'object' &&
    ((v as RecordedGradient).__ae_grad === 'linear' ||
      (v as RecordedGradient).__ae_grad === 'radial')
  );
}

/**
 * Bytes `cmd` adds to an AE2W buffer whose string table already holds
 * `seen`; strings it would add are appended to `fresh`. -1 when `cmd` cannot
 * be encoded (an unknown op, or a string longer than 64 KiB).
 */
export function commandBytes(
  cmd: CanvasCommand,
  seen: ReadonlySet<string>,
  fresh: string[],
): number {
  const info = OPS_BY_NAME.get(cmd[0] + ':' + cmd[1]);
  if (!info) return -1;
  let n = 1;
  let bad = false;
  const str = (v: unknown): void => {
    const s = String(v);
    n += 2;
    if (seen.has(s) || fresh.includes(s)) return;
    const len = utf8Length(s);
    if (len > MAX_STRING_BYTES) bad = true;
    n += 2 + len;
    fresh.push(s);
  };
  const args: unknown[] = info.set
    ? [cmd[2]]
    : Array.isArray(cmd[2])
      ? (cmd[2] as unknown[])
      : [];
  for (let i = 0; i < info.spec.length; i++) {
    const a = args[i];
    switch (info.spec[i]) {
      case 'f':
        n += 4;
        break;
      case 'b':
      case 'r':
        n += 1;
        break;
      case 's':
        str(a);
        break;
      case 'D':
        n +=
          1 +
          4 *
            Math.min(
              Array.isArray(a) ? a.length : 0,
              AE.CANVAS_MAX_DASH_ENTRIES,
            );
        break;
      case 'p':
        n += 1;
        if (isGradient(a)) {
          n += (a.__ae_grad === 'linear' ? 16 : 24) + 1;
          const stops = (a.stops || []).slice(0, AE.CANVAS_MAX_GRADIENT_STOPS);
          for (const st of stops) {
            n += 4;
            str(st[1]);
          }
        } else {
          str(a);
        }
        break;
    }
  }
  return bad ? -1 : n;
}

/**
 * Raster cost of `cmd`, matching `Canvas2DEncoder` (`core/src/canvas2d.rs`):
 * 1 per command, plus curve/arc segment weights, 1 per glyph of text, and 1 per
 * gradient stop (`conformance/testdata/canvas_budget_corpus.json`).
 */
export function commandCost(cmd: CanvasCommand): number {
  if (cmd[0] === 'call') {
    const args = Array.isArray(cmd[2]) ? cmd[2] : [];
    switch (cmd[1]) {
      case 'quadraticCurveTo':
        return 2;
      case 'bezierCurveTo':
      case 'arcTo':
        return 3;
      case 'arc':
      case 'ellipse':
      case 'rect':
        return 4;
      case 'roundRect':
        return 9;
      case 'fillText': {
        const text = truncateUtf8(String(args[0] ?? ''), MAX_STRING_BYTES);
        return 1 + codePointCount(text);
      }
      default:
        return 1;
    }
  }
  if (
    cmd[0] === 'set' &&
    (cmd[1] === 'fillStyle' || cmd[1] === 'strokeStyle') &&
    isGradient(cmd[2])
  ) {
    const stops = Math.min(
      (cmd[2].stops || []).length,
      AE.CANVAS_MAX_GRADIENT_STOPS,
    );
    return 1 + stops;
  }
  return 1;
}

function codePointCount(s: string): number {
  let count = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      const d = s.charCodeAt(i + 1);
      if (d >= 0xdc00 && d <= 0xdfff) i++;
    }
    count++;
  }
  return count;
}

function truncateUtf8(s: string, maxBytes: number): string {
  let bytes = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    let step = 3;
    let units = 1;
    if (c < 0x80) step = 1;
    else if (c < 0x800) step = 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      const d = s.charCodeAt(i + 1);
      if (d >= 0xdc00 && d <= 0xdfff) {
        step = 4;
        units = 2;
      }
    }
    if (bytes + step > maxBytes) return s.slice(0, i);
    bytes += step;
    if (units === 2) i++;
  }
  return s;
}

type PathSeg2D =
  | ['M', number, number]
  | ['L', number, number]
  | ['Q', number, number, number, number]
  | ['C', number, number, number, number, number, number]
  | ['Z'];

function pointOnSeg2D(
  px: number,
  py: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): boolean {
  const eps = 1e-7;
  if (
    px < Math.min(x0, x1) - eps ||
    px > Math.max(x0, x1) + eps ||
    py < Math.min(y0, y1) - eps ||
    py > Math.max(y0, y1) + eps
  ) {
    return false;
  }
  const dx = x1 - x0;
  const dy = y1 - y0;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= eps * eps) return Math.hypot(px - x0, py - y0) <= eps;
  const cross = (px - x0) * dy - (py - y0) * dx;
  return cross * cross <= eps * eps * lenSq;
}

function flattenQuad2D(
  x0: number,
  y0: number,
  cx: number,
  cy: number,
  x1: number,
  y1: number,
  depth: number,
  emit: (nx: number, ny: number) => void,
): void {
  if (depth < 6) {
    const dx = cx - 0.5 * (x0 + x1);
    const dy = cy - 0.5 * (y0 + y1);
    if (dx * dx + dy * dy > 0.0025) {
      const q0x = 0.5 * (x0 + cx);
      const q0y = 0.5 * (y0 + cy);
      const q1x = 0.5 * (cx + x1);
      const q1y = 0.5 * (cy + y1);
      const mx = 0.5 * (q0x + q1x);
      const my = 0.5 * (q0y + q1y);
      flattenQuad2D(x0, y0, q0x, q0y, mx, my, depth + 1, emit);
      flattenQuad2D(mx, my, q1x, q1y, x1, y1, depth + 1, emit);
      return;
    }
  }
  emit(x1, y1);
}

function flattenCubic2D(
  x0: number,
  y0: number,
  c1x: number,
  c1y: number,
  c2x: number,
  c2y: number,
  x1: number,
  y1: number,
  depth: number,
  emit: (nx: number, ny: number) => void,
): void {
  if (depth < 6) {
    const ux = 3 * c1x - 2 * x0 - x1;
    const uy = 3 * c1y - 2 * y0 - y1;
    const vx = 3 * c2x - 2 * x1 - x0;
    const vy = 3 * c2y - 2 * y1 - y0;
    const mx = Math.max(Math.abs(ux), Math.abs(vx));
    const my = Math.max(Math.abs(uy), Math.abs(vy));
    if (mx * mx + my * my > 16 * 0.0025) {
      const x01 = 0.5 * (x0 + c1x);
      const y01 = 0.5 * (y0 + c1y);
      const x12 = 0.5 * (c1x + c2x);
      const y12 = 0.5 * (c1y + c2y);
      const x23 = 0.5 * (c2x + x1);
      const y23 = 0.5 * (c2y + y1);
      const x012 = 0.5 * (x01 + x12);
      const y012 = 0.5 * (y01 + y12);
      const x123 = 0.5 * (x12 + x23);
      const y123 = 0.5 * (y12 + y23);
      const midx = 0.5 * (x012 + x123);
      const midy = 0.5 * (y012 + y123);
      flattenCubic2D(x0, y0, x01, y01, x012, y012, midx, midy, depth + 1, emit);
      flattenCubic2D(midx, midy, x123, y123, x23, y23, x1, y1, depth + 1, emit);
      return;
    }
  }
  emit(x1, y1);
}

export function pointInPath2D(
  segs: readonly PathSeg2D[],
  px: number,
  py: number,
  evenodd: boolean,
): boolean {
  if (!Number.isFinite(px) || !Number.isFinite(py) || segs.length === 0) {
    return false;
  }
  const eps = 1e-7;
  let winding = 0;
  let crossings = 0;
  let subStart: [number, number] | null = null;
  let cur: [number, number] | null = null;
  let onBoundary = false;

  const addEdge = (x0: number, y0: number, x1: number, y1: number) => {
    if (onBoundary) return;
    if (pointOnSeg2D(px, py, x0, y0, x1, y1)) {
      onBoundary = true;
      return;
    }
    if ((y0 <= py && y1 > py) || (y1 <= py && y0 > py)) {
      const side = (x1 - x0) * (py - y0) - (px - x0) * (y1 - y0);
      if (y1 > y0) {
        if (side > 0) winding++;
      } else if (side < 0) {
        winding--;
      }
      const xInt = x0 + ((py - y0) * (x1 - x0)) / (y1 - y0);
      if (xInt > px) crossings++;
    }
  };

  for (const seg of segs) {
    switch (seg[0]) {
      case 'M':
        if (
          subStart &&
          cur &&
          (Math.abs(cur[0] - subStart[0]) > eps ||
            Math.abs(cur[1] - subStart[1]) > eps)
        ) {
          addEdge(cur[0], cur[1], subStart[0], subStart[1]);
        }
        subStart = [seg[1], seg[2]];
        cur = [seg[1], seg[2]];
        break;
      case 'L':
        if (cur) addEdge(cur[0], cur[1], seg[1], seg[2]);
        else subStart = [seg[1], seg[2]];
        cur = [seg[1], seg[2]];
        break;
      case 'Q': {
        const c: [number, number] = cur ?? [seg[1], seg[2]];
        if (!cur) subStart = [c[0], c[1]];
        let prev: [number, number] = [c[0], c[1]];
        flattenQuad2D(
          c[0],
          c[1],
          seg[1],
          seg[2],
          seg[3],
          seg[4],
          0,
          (nx, ny) => {
            addEdge(prev[0], prev[1], nx, ny);
            prev = [nx, ny];
          },
        );
        cur = [seg[3], seg[4]];
        break;
      }
      case 'C': {
        const c: [number, number] = cur ?? [seg[1], seg[2]];
        if (!cur) subStart = [c[0], c[1]];
        let prev: [number, number] = [c[0], c[1]];
        flattenCubic2D(
          c[0],
          c[1],
          seg[1],
          seg[2],
          seg[3],
          seg[4],
          seg[5],
          seg[6],
          0,
          (nx, ny) => {
            addEdge(prev[0], prev[1], nx, ny);
            prev = [nx, ny];
          },
        );
        cur = [seg[5], seg[6]];
        break;
      }
      case 'Z':
        if (subStart && cur) {
          addEdge(cur[0], cur[1], subStart[0], subStart[1]);
          cur = [subStart[0], subStart[1]];
        }
        break;
    }
    if (onBoundary) return true;
  }
  if (
    subStart &&
    cur &&
    (Math.abs(cur[0] - subStart[0]) > eps ||
      Math.abs(cur[1] - subStart[1]) > eps)
  ) {
    addEdge(cur[0], cur[1], subStart[0], subStart[1]);
  }
  if (onBoundary) return true;
  return evenodd ? (crossings & 1) === 1 : winding !== 0;
}

export function encodeCommands(
  commands: readonly CanvasCommand[],
  truncated = false,
  limits?: Partial<ListLimits>,
): ArrayBuffer {
  const maxCommands = Math.min(
    limits?.commands ?? AE.SECURITY_CANVAS_MAX_COMMANDS,
    AE.SECURITY_CANVAS_MAX_COMMANDS,
  );
  const maxBytes = Math.min(
    limits?.bytes ?? AE.SECURITY_CANVAS_MAX_BYTES,
    AE.SECURITY_CANVAS_MAX_BYTES,
  );
  const maxCost = Math.min(
    limits?.cost ?? AE.SECURITY_CANVAS_MAX_COST,
    AE.SECURITY_CANVAS_MAX_COST,
  );
  const seen = new Set<string>();
  const table: string[] = [];
  const index = new Map<string, number>();
  const fresh: string[] = [];
  const kept: CanvasCommand[] = [];
  let total = AE2W_HEADER_BYTES + 2;
  let tableBytes = 2;
  let totalCost = 0;
  for (const cmd of commands) {
    fresh.length = 0;
    const byteCost = commandBytes(cmd, seen, fresh);
    const opCost = commandCost(cmd);
    if (
      byteCost < 0 ||
      kept.length >= maxCommands ||
      total + byteCost > maxBytes ||
      totalCost + opCost > maxCost
    ) {
      truncated = true;
      break;
    }
    for (const s of fresh) {
      seen.add(s);
      index.set(s, table.length);
      table.push(s);
      tableBytes += 2 + utf8Length(s);
    }
    total += byteCost;
    totalCost += opCost;
    kept.push(cmd);
  }
  const buf = new ArrayBuffer(total);
  const dv = new DataView(buf);
  const u8 = new Uint8Array(buf);
  const tableOffset = total - tableBytes;
  dv.setUint32(0, AE2W_MAGIC, true);
  dv.setUint16(4, AE2W_VERSION, true);
  dv.setUint16(6, truncated ? AE2W_FLAG_TRUNCATED : 0, true);
  dv.setUint32(8, kept.length, true);
  dv.setUint32(12, tableOffset, true);
  let o = AE2W_HEADER_BYTES;
  const f32 = (v: unknown) => {
    const x = Number(v);
    dv.setFloat32(o, Number.isFinite(x) ? x : 0, true);
    o += 4;
  };
  const sref = (v: unknown) => {
    dv.setUint16(o, index.get(String(v)) as number, true);
    o += 2;
  };
  for (const cmd of kept) {
    const info = OPS_BY_NAME.get(cmd[0] + ':' + cmd[1]) as OpInfo;
    u8[o++] = info.op;
    const args: unknown[] = info.set
      ? [cmd[2]]
      : Array.isArray(cmd[2])
        ? (cmd[2] as unknown[])
        : [];
    for (let i = 0; i < info.spec.length; i++) {
      const a = args[i];
      switch (info.spec[i]) {
        case 'f':
          f32(a);
          break;
        case 'b':
          u8[o++] = a ? 1 : 0;
          break;
        case 'r':
          u8[o++] = a === 'evenodd' ? 1 : 0;
          break;
        case 's':
          sref(a);
          break;
        case 'D': {
          const d = (Array.isArray(a) ? a : []).slice(
            0,
            AE.CANVAS_MAX_DASH_ENTRIES,
          );
          u8[o++] = d.length;
          for (const x of d) f32(x);
          break;
        }
        case 'p':
          if (isGradient(a)) {
            const linear = a.__ae_grad === 'linear';
            u8[o++] = linear ? 1 : 2;
            for (let k = 0; k < (linear ? 4 : 6); k++) f32((a.coords || [])[k]);
            const stops = (a.stops || []).slice(
              0,
              AE.CANVAS_MAX_GRADIENT_STOPS,
            );
            u8[o++] = stops.length;
            for (const st of stops) {
              f32(st[0]);
              sref(st[1]);
            }
          } else {
            u8[o++] = 0;
            sref(a);
          }
          break;
      }
    }
  }
  dv.setUint16(o, table.length, true);
  o += 2;
  const enc = new TextEncoder();
  for (const s of table) {
    const r = enc.encodeInto(s, u8.subarray(o + 2));
    dv.setUint16(o, r.written as number, true);
    o += 2 + (r.written as number);
  }
  return buf;
}

export interface DecodedFrame {
  commands: CanvasCommand[];
  truncated: boolean;
}

/**
 * Decodes an AE2W buffer. The buffer comes from the sandbox, so everything
 * is bounds-checked; a malformed buffer yields null (the page keeps the
 * previous frame). Decoded commands go through `replayCommands`, which
 * only ever calls the allow-listed 2D methods and properties.
 */
export function decodeCommands(input: unknown): DecodedFrame | null {
  const buf = input as ArrayBuffer;
  // Not `instanceof`: a transferred buffer belongs to the receiving realm,
  // which need not be this module's.
  if (Object.prototype.toString.call(input) !== '[object ArrayBuffer]')
    return null;
  const len = buf.byteLength;
  if (len < AE2W_HEADER_BYTES + 2 || len > AE.SECURITY_CANVAS_MAX_BYTES)
    return null;
  const dv = new DataView(buf);
  if (dv.getUint32(0, true) !== AE2W_MAGIC) return null;
  if (dv.getUint16(4, true) !== AE2W_VERSION) return null;
  const truncated = (dv.getUint16(6, true) & AE2W_FLAG_TRUNCATED) !== 0;
  const count = dv.getUint32(8, true);
  const tableOffset = dv.getUint32(12, true);
  if (count > AE.SECURITY_CANVAS_MAX_COMMANDS) return null;
  if (tableOffset < AE2W_HEADER_BYTES || tableOffset + 2 > len) return null;
  const u8 = new Uint8Array(buf);
  const dec = new TextDecoder();
  const table: string[] = [];
  let o = tableOffset;
  const nStrings = dv.getUint16(o, true);
  o += 2;
  for (let i = 0; i < nStrings; i++) {
    if (o + 2 > len) return null;
    const n = dv.getUint16(o, true);
    o += 2;
    if (o + n > len) return null;
    table.push(dec.decode(u8.subarray(o, o + n)));
    o += n;
  }
  const commands: CanvasCommand[] = [];
  o = AE2W_HEADER_BYTES;
  const need = (n: number) => {
    if (o + n > tableOffset) throw new RangeError('AE2W');
  };
  const f32 = (): number => {
    need(4);
    const v = dv.getFloat32(o, true);
    o += 4;
    return v;
  };
  const byte = (): number => {
    need(1);
    return u8[o++];
  };
  const sref = (): string => {
    need(2);
    const i = dv.getUint16(o, true);
    o += 2;
    if (i >= table.length) throw new RangeError('AE2W');
    return table[i];
  };
  try {
    while (o < tableOffset) {
      if (commands.length >= count) return null;
      const info = OPS_BY_CODE[byte()];
      if (!info) return null;
      const args: unknown[] = [];
      for (let i = 0; i < info.spec.length; i++) {
        switch (info.spec[i]) {
          case 'f':
            args.push(f32());
            break;
          case 'b':
            args.push(byte() !== 0);
            break;
          case 'r':
            args.push(byte() === 1 ? 'evenodd' : 'nonzero');
            break;
          case 's':
            args.push(sref());
            break;
          case 'D': {
            const n = byte();
            if (n > AE.CANVAS_MAX_DASH_ENTRIES) return null;
            const d: number[] = [];
            for (let k = 0; k < n; k++) d.push(f32());
            args.push(d);
            break;
          }
          case 'p': {
            const tag = byte();
            if (tag === 0) {
              args.push(sref());
              break;
            }
            if (tag !== 1 && tag !== 2) return null;
            const coords: number[] = [];
            for (let k = 0; k < (tag === 1 ? 4 : 6); k++) coords.push(f32());
            const n = byte();
            if (n > AE.CANVAS_MAX_GRADIENT_STOPS) return null;
            const stops: Array<[number, string]> = [];
            for (let k = 0; k < n; k++) stops.push([f32(), sref()]);
            const g: RecordedGradient = {
              __ae_grad: tag === 1 ? 'linear' : 'radial',
              coords,
              stops,
            };
            args.push(g);
            break;
          }
        }
      }
      commands.push(
        info.set ? ['set', info.name, args[0]] : ['call', info.name, args],
      );
    }
  } catch (_) {
    return null;
  }
  if (commands.length !== count) return null;
  return {commands, truncated};
}

/**
 * `frame.format`: the app's shared locale formatters (i18n_format.ts on the
 * web, the same natives core exposes as `formatNumber` / `formatDateTime` /
 * `toFixed` on mobile), so a canvas label reads like the rest of the UI. Pure
 * functions: no plugins, no RPC, safe in a draw function.
 */
export interface FrameFormat {
  number: (
    value: unknown,
    optionsOrLocale?: unknown,
    options?: unknown,
  ) => string;
  dateTime: (
    ts: unknown,
    presetOrOptions?: unknown,
    options?: unknown,
  ) => string;
  toFixed: (value: unknown, digits?: number) => string;
}

/** Freezes the formatter view a frame carries; missing entries fall back to String(). */
export function frameFormat(f: Partial<FrameFormat> | undefined): FrameFormat {
  const fallback = (v: unknown) => String(v);
  return Object.freeze({
    number: typeof f?.number === 'function' ? f.number : fallback,
    dateTime: typeof f?.dateTime === 'function' ? f.dateTime : fallback,
    toFixed: typeof f?.toFixed === 'function' ? f.toFixed : fallback,
  });
}

export interface FramePointer {
  x: number;
  y: number;
  down: boolean;
  vx: number;
  vy: number;
}

/** The frozen `frame` argument, the same shape core builds. */
export function makeFrame(f: {
  t: number;
  dt: number;
  frameCount: number;
  width: number;
  height: number;
  dpr: number;
  pointer: FramePointer;
  scratch: Float64Array;
  format?: FrameFormat;
}): object {
  const p = f.pointer;
  const pointer = Object.freeze({
    x: p.x,
    y: p.y,
    isDown: p.down,
    velocityX: p.vx,
    velocityY: p.vy,
    down: p.down,
    vx: p.vx,
    vy: p.vy,
  });
  return Object.freeze({
    t: f.t,
    dt: f.dt,
    frameCount: f.frameCount,
    width: f.width,
    height: f.height,
    dpr: f.dpr,
    pointer,
    scratch: f.scratch,
    format: f.format ?? frameFormat(undefined),
  });
}

export function newScratch(): Float64Array {
  return new Float64Array(AE.CANVAS_SCRATCH_BYTES / 8);
}

export const EMPTY_PROPS: object = Object.freeze({});

const READONLY_ERROR =
  'State writes are forbidden inside a Canvas draw function';

/**
 * A read-only view of `target`: reads pass through (nested objects are
 * wrapped too) and every write throws, as core's `state` proxy does.
 */
export function readonlyView(target: object): object {
  const cache = new WeakMap<object, object>();
  const wrap = (obj: object): object => {
    const hit = cache.get(obj);
    if (hit) return hit;
    const view = new Proxy(obj, {
      get(t, prop, recv) {
        const v = Reflect.get(t, prop, recv);
        return v !== null && typeof v === 'object' ? wrap(v as object) : v;
      },
      set() {
        throw new TypeError(READONLY_ERROR);
      },
      defineProperty() {
        throw new TypeError(READONLY_ERROR);
      },
      deleteProperty() {
        throw new TypeError(READONLY_ERROR);
      },
      setPrototypeOf() {
        throw new TypeError(READONLY_ERROR);
      },
    });
    cache.set(obj, view);
    return view;
  };
  return wrap(target);
}

const HOST_NAMES = new Set([
  'eval',
  'Function',
  'getState',
  'setState',
  'fetch',
  'setTimeout',
  'clearTimeout',
]);
const hasOwn = (o: object, k: string) =>
  Object.prototype.hasOwnProperty.call(o, k);

/**
 * Finds a draw function by name the way core's `resolveDrawFn` does: the
 * closed registry first, then a same-named function in `Aether.helpers` or on
 * the global object. Only plain identifiers qualify and never host entry
 * points; no source text is evaluated.
 */
export function resolveCanvasDrawFn(
  name: string,
  registry: ReadonlyMap<string, Function>,
  helpers: object | undefined,
  global: object,
): Function | undefined {
  const reg = registry.get(name);
  if (reg) return reg;
  if (!/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name) || HOST_NAMES.has(name))
    return undefined;
  if (name.startsWith('_aether_')) return undefined;
  if (
    name.startsWith('__aether_') &&
    (!name.startsWith('__aether_canvas_') || name.endsWith('__'))
  ) {
    return undefined;
  }
  let fn: unknown =
    helpers && hasOwn(helpers, name)
      ? (helpers as Record<string, unknown>)[name]
      : undefined;
  if (typeof fn !== 'function' && hasOwn(global, name))
    fn = (global as Record<string, unknown>)[name];
  return typeof fn === 'function' ? (fn as Function) : undefined;
}

/**
 * Glyph-class width estimate for contexts without a real canvas to measure
 * with. Only a fallback: the page measures with the browser's `measureText`.
 */
export function estimateTextMetrics(
  font: string,
  text: string,
): CanvasTextMetrics {
  const m = font.match(/(\d+(?:\.\d+)?)px/);
  const size = m ? parseFloat(m[1]) : 10;
  const mono = /mono|courier|consolas|menlo/i.test(font);
  let units = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text.charCodeAt(i);
    if (mono) units += 0.6;
    else if (ch === 32 || 'ilI1.,:;|!'.indexOf(text[i]) >= 0) units += 0.28;
    else if ('mwMW@%'.indexOf(text[i]) >= 0) units += 0.82;
    else if (ch >= 65 && ch <= 90) units += 0.65;
    else if (ch > 0x2e80) units += 1.0;
    else units += 0.54;
  }
  return {
    width: units * size,
    actualBoundingBoxAscent: size * 0.8,
    actualBoundingBoxDescent: size * 0.2,
  };
}

/** At most this many canvases are drawn per tick message. */
export const CANVAS_TICK_MAX_ENTRIES = 256;

/** One sandboxed canvas's answer to a tick (`IPC_CANVAS_FRAME.frames[i]`). */
export interface CanvasTickFrame {
  key: string;
  /** The AE2W frame (`encodeCommands`); transferred, not copied. */
  buf?: ArrayBuffer;
  /** The frame finished but ran past the ceiling. */
  overrun?: boolean;
  /**
   * Why there is no frame: `state` (drawn against a stale state version),
   * `missing` (no such draw function yet), `budget` (hit the ceiling) or
   * `throw` (the draw function threw).
   */
  error?: 'state' | 'missing' | 'budget' | 'throw';
  message?: string;
}

/** What the sandbox runner supplies to draw one tick. */
export interface CanvasTickEnv {
  /** The `IPC_CANVAS_STATE` version the runner holds. */
  stateVersion: number;
  /** Finds a draw function by name (`resolveCanvasDrawFn`). */
  resolve: (name: string) => Function | undefined;
  /** The state draw functions see, read-only. */
  state: object;
  /** Per-canvas scratch, kept for the life of the frame. */
  scratch: Map<string, Float64Array>;
  measure: (font: string, text: string) => CanvasTextMetrics;
  now: () => number;
  /** `frame.format` (frameFormat). */
  format?: FrameFormat;
  /**
   * The top-level keys the page sent (`IPC_CANVAS_STATE.keys`), or null/absent
   * when it sent the whole state.
   */
  stateKeys?: readonly string[] | null;
  /** Reports a read of a key the page did not send (once per key). */
  warn?: (message: string) => void;
}

/**
 * Draws one `IPC_CANVAS_TICK` in the sandbox: each entry's draw function
 * records into the facade and its frame is encoded as AE2W. Returns the
 * `IPC_CANVAS_FRAME` reply and the buffers to transfer with it. A failing
 * canvas yields an error entry and never stops the others.
 */
export function runCanvasTick(
  data: unknown,
  env: CanvasTickEnv,
): {
  message: {type: string; tick: number; frames: CanvasTickFrame[]};
  transfer: ArrayBuffer[];
} {
  const d = (data && typeof data === 'object' ? data : {}) as {
    entries?: unknown;
    tick?: unknown;
  };
  const num = (v: unknown, dflt: number) =>
    Number.isFinite(Number(v)) ? Number(v) : dflt;
  const entries = Array.isArray(d.entries) ? d.entries : [];
  const frames: CanvasTickFrame[] = [];
  const transfer: ArrayBuffer[] = [];
  const warn = env.warn;
  const state = warn
    ? warnOnUnsentKeys(readonlyView(env.state), env.stateKeys, (k) =>
        warn(
          'Canvas draw function read state.' +
            k +
            ', which is not in its watch keys, so the sandbox was not sent it. Add it to the canvas `watch` list.',
        ),
      )
    : readonlyView(env.state);
  for (const raw of entries.slice(0, CANVAS_TICK_MAX_ENTRIES)) {
    if (!raw || typeof raw !== 'object') continue;
    const entry = raw as {
      key?: unknown;
      fn?: unknown;
      stateVersion?: unknown;
      info?: Record<string, unknown>;
    };
    const key = String(entry.key);
    if (Number(entry.stateVersion) !== env.stateVersion) {
      frames.push({key, error: 'state'});
      continue;
    }
    const fn = env.resolve(String(entry.fn));
    if (typeof fn !== 'function') {
      frames.push({key, error: 'missing'});
      continue;
    }
    const info = (
      entry.info && typeof entry.info === 'object' ? entry.info : {}
    ) as Record<string, unknown>;
    const width = Math.max(1, num(info.width, 300));
    const height = Math.max(1, num(info.height, 150));
    let scratch = env.scratch.get(key);
    if (!scratch) {
      scratch = newScratch();
      env.scratch.set(key, scratch);
    }
    const p = (
      info.pointer && typeof info.pointer === 'object' ? info.pointer : {}
    ) as Record<string, unknown>;
    const frame = makeFrame({
      t: num(info.t, 0),
      dt: num(info.dt, 0),
      frameCount: num(info.frameCount, 0),
      width,
      height,
      dpr: num(info.dpr, 1),
      pointer: {
        x: num(p.x, 0),
        y: num(p.y, 0),
        down: Boolean(p.down),
        vx: num(p.vx, 0),
        vy: num(p.vy, 0),
      },
      scratch,
      format: env.format,
    });
    const start = env.now();
    const rec = createRecordingContext({
      width,
      height,
      measure: env.measure,
      now: env.now,
      deadline: start + AE.SECURITY_CANVAS_EXECUTION_CEILING_MS,
    });
    try {
      // Synchronous, as on mobile: a returned promise is not awaited.
      fn.call(undefined, rec.ctx, frame, state, EMPTY_PROPS);
    } catch (err) {
      frames.push({
        key,
        error: err instanceof CanvasBudgetError ? 'budget' : 'throw',
        message: String((err as Error)?.message || err).slice(0, 1024),
      });
      continue;
    }
    const buf = encodeCommands(rec.commands, rec.truncated());
    const overrun = env.now() - start > AE.SECURITY_CANVAS_EXECUTION_CEILING_MS;
    frames.push({key, buf, overrun});
    transfer.push(buf);
  }
  return {
    message: {
      type: String(AE.IPC_CANVAS_FRAME),
      tick: Number(d.tick) || 0,
      frames,
    },
    transfer,
  };
}

/**
 * Holds back `IPC_CANVAS_STATE` snapshots while sandbox handlers run.
 *
 * A snapshot replaces the runner's whole state store. Applied mid-handler it
 * would wipe the handler's writes so far, and the handler's reply would diff
 * against the swapped-in state and report keys it never touched. So while
 * any handler (or route load) is in flight the gate keeps only the latest
 * snapshot, and hands it back when the last one finishes. The version still
 * advances at once, so canvas ticks keep drawing (against the in-progress
 * store) instead of failing as stale.
 */
export class CanvasStateGate<T> {
  private inFlight = 0;
  private pending: T | null = null;

  /** A handler or route load starts. */
  begin(): void {
    this.inFlight++;
  }

  /**
   * A handler or route load finished (call after its reply's delta was
   * computed). Returns the snapshot to apply now, if one was held back.
   */
  end(): T | null {
    this.inFlight = Math.max(0, this.inFlight - 1);
    if (this.inFlight > 0) return null;
    const p = this.pending;
    this.pending = null;
    return p;
  }

  /** Returns true to apply `snapshot` now, false if it was held back. */
  offer(snapshot: T): boolean {
    if (this.inFlight === 0) return true;
    this.pending = snapshot;
    return false;
  }
}

/** First segment of a state path (`chart.points` -> `chart`). */
function topLevelKey(key: string): string {
  const k = String(key || '').replace(/^(state|props)\./, '');
  const dot = k.indexOf('.');
  return dot < 0 ? k : k.slice(0, dot);
}

/**
 * The state keys the sandbox needs for these canvases: the union of their
 * watch keys (declared with `watch`, or inferred from `state.<key>` reads),
 * cut to top-level keys. Returns null -- send everything -- when any canvas
 * declares none, since then nothing says what it reads.
 */
export function canvasStateKeys(
  watchSets: Iterable<ReadonlySet<string>>,
): string[] | null {
  const keys = new Set<string>();
  for (const set of watchSets) {
    if (set.size === 0) return null;
    for (const k of set) {
      const top = topLevelKey(k);
      if (top) keys.add(top);
    }
  }
  return Array.from(keys).sort();
}

/** Whether a change to state path `key` can matter to a sandbox holding `keys`. */
export function stateChangeTouches(
  key: string,
  keys: readonly string[] | null,
): boolean {
  return keys === null || keys.includes(topLevelKey(key));
}

/**
 * A JSON copy of `state`, or of just `keys` from it, for `IPC_CANVAS_STATE`.
 * Values that cannot be serialized are dropped, as before.
 */
export function pickCanvasState(
  state: object,
  keys: readonly string[] | null,
): object {
  let src: object = state;
  if (keys !== null) {
    const subset: Record<string, unknown> = {};
    for (const k of keys) {
      if (hasOwn(state, k)) subset[k] = (state as Record<string, unknown>)[k];
    }
    src = subset;
  }
  try {
    return JSON.parse(JSON.stringify(src)) as object;
  } catch (_) {
    return {};
  }
}

/**
 * Wraps a draw function's `state` so that reading a top-level key the page
 * did not send (it is not among the canvas watch keys) warns once per key
 * instead of quietly yielding `undefined`.
 */
export function warnOnUnsentKeys(
  state: object,
  keys: readonly string[] | null | undefined,
  warn: (key: string) => void,
): object {
  if (!keys) return state;
  const sent = new Set(keys);
  const warned = new Set<string>();
  return new Proxy(state, {
    get(t, prop, recv) {
      if (
        typeof prop === 'string' &&
        !sent.has(prop) &&
        !(prop in Object.prototype) &&
        !warned.has(prop)
      ) {
        warned.add(prop);
        warn(prop);
      }
      return Reflect.get(t, prop, recv);
    },
  });
}
