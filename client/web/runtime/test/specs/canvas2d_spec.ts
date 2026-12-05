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

// Node tier: the web half of the `<canvas>` draw contract
// (src/canvas2d_codec.ts), which the canvas2d plugin and the sandbox runner
// share. The limits must match core (core/src/constants.rs), and the facade
// must behave like core's host `ctx` (CANVAS_JS in core/src/boa_runtime.rs).

import * as fs from 'fs';
import * as path from 'path';

import {
  appendSvgPath,
  CANVAS_TICK_MAX_ENTRIES,
  CanvasBudgetError,
  CanvasCommand,
  CanvasStateGate,
  canvasStateKeys,
  CanvasTickEnv,
  createRecordingContext,
  decodeCommands,
  EMPTY_PROPS,
  encodeCommands,
  estimateTextMetrics,
  frameFormat,
  makeFrame,
  newScratch,
  pickCanvasState,
  readonlyView,
  replayCommands,
  resolveCanvasDrawFn,
  runCanvasTick,
  stateChangeTouches,
  UNSUPPORTED_CANVAS_APIS,
} from '../../src/canvas2d_codec';
import {AE} from '../../src/constants';
import {
  BootedPage,
  bootGoldenPage,
  describeDom,
  readConformanceJson,
  specEnv,
} from '../harness';

function record(opts: {now?: () => number; deadline?: number} = {}) {
  return createRecordingContext({
    width: 200,
    height: 100,
    measure: estimateTextMetrics,
    now: opts.now || (() => 0),
    deadline: opts.deadline ?? 1e9,
  });
}

function calls(commands: CanvasCommand[], name: string): unknown[][] {
  return commands
    .filter((c) => c[0] === 'call' && c[1] === name)
    .map((c) => c[2] as unknown[]);
}

describe('canvas2d codec: limits match core', () => {
  const coreConstants = () =>
    fs.readFileSync(
      path.join(
        specEnv().testdata,
        '..',
        '..',
        '..',
        'core',
        'src',
        'constants.rs',
      ),
      'utf8',
    );

  const rustValue = (src: string, name: string): number => {
    const m = src.match(
      new RegExp('pub const ' + name + ':\\s*\\w+\\s*=\\s*([^;]+);'),
    );
    if (!m) throw new Error(name + ' not found in core/src/constants.rs');
    return m[1]
      .split('*')
      .map((p) => Number(p.trim().replace(/_/g, '')))
      .reduce((a, b) => a * b, 1);
  };

  // `AE` is a const enum, so each member is named, not indexed.
  const mirrored: Array<[string, number]> = [
    [
      'SECURITY_CANVAS_EXECUTION_CEILING_MS',
      Number(AE.SECURITY_CANVAS_EXECUTION_CEILING_MS),
    ],
    ['SECURITY_CANVAS_MAX_COMMANDS', Number(AE.SECURITY_CANVAS_MAX_COMMANDS)],
    ['SECURITY_CANVAS_MAX_GRADIENTS', Number(AE.SECURITY_CANVAS_MAX_GRADIENTS)],
    [
      'SECURITY_CANVAS_MAX_SAVE_DEPTH',
      Number(AE.SECURITY_CANVAS_MAX_SAVE_DEPTH),
    ],
    ['CANVAS_SCRATCH_BYTES', Number(AE.CANVAS_SCRATCH_BYTES)],
    ['SECURITY_CANVAS_MAX_BYTES', Number(AE.SECURITY_CANVAS_MAX_BYTES)],
    ['SECURITY_CANVAS_MAX_COST', Number(AE.SECURITY_CANVAS_MAX_COST)],
    ['CANVAS_MAX_DASH_ENTRIES', Number(AE.CANVAS_MAX_DASH_ENTRIES)],
    ['CANVAS_MAX_GRADIENT_STOPS', Number(AE.CANVAS_MAX_GRADIENT_STOPS)],
  ];
  for (const [name, value] of mirrored) {
    it(name, () => {
      expect(value).toBe(rustValue(coreConstants(), name));
    });
  }
});

describe('canvas2d codec: shared frame budget corpus', () => {
  interface CorpusOp {
    op: string;
    args?: unknown[];
    coords?: number[];
    stops?: Array<[number, string]>;
    repeatStops?: number;
  }
  interface CorpusCase {
    name: string;
    limits: {commands: number; bytes: number; cost: number};
    ops: CorpusOp[];
    expect: {keptCommands: number; cost: number; truncated: boolean};
  }

  function applyOps(ctx: any, ops: CorpusOp[]): void {
    for (const step of ops) {
      const a = step.args || [];
      switch (step.op) {
        case 'save':
          ctx.save();
          break;
        case 'restore':
          ctx.restore();
          break;
        case 'translate':
          ctx.translate(a[0], a[1]);
          break;
        case 'beginPath':
          ctx.beginPath();
          break;
        case 'moveTo':
          ctx.moveTo(a[0], a[1]);
          break;
        case 'lineTo':
          ctx.lineTo(a[0], a[1]);
          break;
        case 'quadraticCurveTo':
          ctx.quadraticCurveTo(a[0], a[1], a[2], a[3]);
          break;
        case 'bezierCurveTo':
          ctx.bezierCurveTo(a[0], a[1], a[2], a[3], a[4], a[5]);
          break;
        case 'arc':
          ctx.arc(a[0], a[1], a[2], a[3], a[4], a[5]);
          break;
        case 'closePath':
          ctx.closePath();
          break;
        case 'fill':
          ctx.fill(a[0]);
          break;
        case 'stroke':
          ctx.stroke();
          break;
        case 'fillRect':
          ctx.fillRect(a[0], a[1], a[2], a[3]);
          break;
        case 'fillText':
          ctx.fillText(a[0], a[1], a[2]);
          break;
        case 'linearGradient': {
          const c = step.coords || [0, 0, 0, 0];
          const g = ctx.createLinearGradient(c[0], c[1], c[2], c[3]);
          for (const st of step.stops || []) g.addColorStop(st[0], st[1]);
          ctx.fillStyle = g;
          break;
        }
        case 'radialGradient': {
          const c = step.coords || [0, 0, 0, 0, 0, 0];
          const g = ctx.createRadialGradient(
            c[0],
            c[1],
            c[2],
            c[3],
            c[4],
            c[5],
          );
          const rep = step.repeatStops || 0;
          for (let i = 0; i < rep; i++) {
            g.addColorStop(i / Math.max(1, rep), '#336699');
          }
          ctx.fillStyle = g;
          break;
        }
        default:
          throw new Error('unsupported corpus op: ' + step.op);
      }
    }
  }

  it('matches core cost-weighted accounting and truncation across all corpus cases', () => {
    const corpus = readConformanceJson<{cases: CorpusCase[]}>(
      'canvas_budget_corpus.json',
    );
    expect(corpus.cases.length).toBeGreaterThan(0);
    for (const c of corpus.cases) {
      const rec = createRecordingContext({
        width: 200,
        height: 100,
        measure: estimateTextMetrics,
        now: () => 0,
        deadline: 1e9,
        limits: c.limits,
      });
      applyOps(rec.ctx, c.ops);
      expect(rec.commands.length)
        .withContext(c.name + ': keptCommands')
        .toBe(c.expect.keptCommands);
      expect(rec.cost())
        .withContext(c.name + ': cost')
        .toBe(c.expect.cost);
      expect(rec.truncated())
        .withContext(c.name + ': truncated')
        .toBe(c.expect.truncated);

      // Also verify encodeCommands enforces the identical limits on an uncapped list.
      const full = record();
      applyOps(full.ctx, c.ops);
      const decoded = decodeCommands(
        encodeCommands(full.commands, false, c.limits),
      )!;
      expect(decoded.commands.length)
        .withContext(c.name + ': encoded keptCommands')
        .toBe(c.expect.keptCommands);
      expect(decoded.truncated)
        .withContext(c.name + ': encoded truncated')
        .toBe(c.expect.truncated);
    }
  });
});

describe('canvas2d codec: ctx.isPointInPath', () => {
  it('evaluates points in untransformed canvas coordinates across transforms, fill rules, and curves', () => {
    const rec = record();
    const ctx = rec.ctx as any;

    // 1. Transformed rect [10, 10, 20, 20] under translate(40, 5) * scale(2, 2) -> [60..100, 25..65].
    ctx.save();
    ctx.translate(40, 5);
    ctx.scale(2, 2);
    ctx.beginPath();
    ctx.rect(10, 10, 20, 20);
    ctx.restore();
    expect(ctx.isPointInPath(80, 45)).toBeTrue();
    expect(ctx.isPointInPath(60, 25)).toBeTrue(); // boundary included
    expect(ctx.isPointInPath(20, 20)).toBeFalse();
    expect(ctx.isPointInPath(NaN, 45)).toBeFalse();
    expect(ctx.isPointInPath(80, NaN)).toBeFalse();

    // 2. Concentric CW rectangles: hole under evenodd, filled under nonzero.
    ctx.beginPath();
    ctx.rect(0, 0, 100, 100);
    ctx.rect(25, 25, 50, 50);
    expect(ctx.isPointInPath(50, 50, 'nonzero')).toBeTrue();
    expect(ctx.isPointInPath(50, 50, 'evenodd')).toBeFalse();
    expect(ctx.isPointInPath(10, 10, 'evenodd')).toBeTrue();

    // 3. Arc, roundRect, and drawPath.
    ctx.beginPath();
    ctx.arc(50, 50, 20, 0, Math.PI * 2);
    expect(ctx.isPointInPath(50, 50)).toBeTrue();
    expect(ctx.isPointInPath(80, 80)).toBeFalse();

    ctx.beginPath();
    ctx.roundRect(10, 10, 60, 40, 12);
    expect(ctx.isPointInPath(40, 30)).toBeTrue();
    expect(ctx.isPointInPath(10.5, 10.5)).toBeFalse(); // outside rounded corner

    ctx.beginPath();
    ctx.drawPath('M 0 0 L 40 0 Q 60 20 40 40 L 0 40 Z');
    expect(ctx.isPointInPath(45, 20)).toBeTrue();
  });
});

describe('canvas2d codec: draw arguments', () => {
  it('builds a frozen frame in the core shape', () => {
    const scratch = newScratch();
    const frame = makeFrame({
      t: 1.5,
      dt: 0.008,
      frameCount: 3,
      width: 200,
      height: 100,
      dpr: 2,
      pointer: {x: 4, y: 5, down: true, vx: 6, vy: 7},
      scratch,
    }) as any;
    expect(Object.isFrozen(frame)).toBeTrue();
    expect(Object.isFrozen(frame.pointer)).toBeTrue();
    expect(frame.frameCount).toBe(3);
    expect(frame.pointer.isDown).toBeTrue();
    expect(frame.pointer.velocityX).toBe(6);
    expect(frame.pointer.velocityY).toBe(7);
    expect(frame.scratch).toBe(scratch);
    expect(scratch.byteLength).toBe(AE.CANVAS_SCRATCH_BYTES);
    expect(Object.isFrozen(EMPTY_PROPS)).toBeTrue();
  });

  it('carries the shared formatters as frame.format', () => {
    const bare = makeFrame({
      t: 0,
      dt: 0,
      frameCount: 0,
      width: 1,
      height: 1,
      dpr: 1,
      pointer: {x: 0, y: 0, down: false, vx: 0, vy: 0},
      scratch: newScratch(),
    }) as any;
    expect(Object.isFrozen(bare.format)).toBeTrue();
    expect(bare.format.number(12)).toBe('12'); // no formatter: String()
    const format = frameFormat({
      number: (v: unknown, o?: unknown) => 'n:' + v + ':' + JSON.stringify(o),
      dateTime: (v: unknown) => 'd:' + v,
      toFixed: (v: unknown, d?: number) => Number(v).toFixed(d),
    });
    const frame = makeFrame({
      t: 0,
      dt: 0,
      frameCount: 0,
      width: 1,
      height: 1,
      dpr: 1,
      pointer: {x: 0, y: 0, down: false, vx: 0, vy: 0},
      scratch: newScratch(),
      format,
    }) as any;
    expect(frame.format).toBe(format);
    expect(frame.format.number(5, {style: 'percent'})).toBe(
      'n:5:{"style":"percent"}',
    );
    expect(frame.format.dateTime(0)).toBe('d:0');
    expect(frame.format.toFixed(2.345, 1)).toBe('2.3');
    expect(() => ((frame.format as any).number = null)).toThrowError(TypeError);
  });

  it('gives a read-only state view', () => {
    const state = {a: 1, nested: {b: 2}};
    const view = readonlyView(state) as any;
    expect(view.a).toBe(1);
    expect(view.nested.b).toBe(2);
    expect(() => (view.a = 2)).toThrowError(
      TypeError,
      /State writes are forbidden/,
    );
    expect(() => (view.nested.b = 3)).toThrowError(TypeError);
    expect(() => delete view.a).toThrowError(TypeError);
    expect(state.a).toBe(1);
  });

  it('resolves draw functions like core', () => {
    const reg = new Map<string, Function>([['fromRegistry', () => 1]]);
    const helpers = {helperDraw: () => 2};
    const g: Record<string, unknown> = {
      globalDraw: () => 3,
      eval: () => 4,
      _aether_x: () => 5,
    };
    expect(resolveCanvasDrawFn('fromRegistry', reg, helpers, g)).toBe(
      reg.get('fromRegistry'),
    );
    expect(resolveCanvasDrawFn('helperDraw', reg, helpers, g)).toBe(
      helpers.helperDraw,
    );
    expect(resolveCanvasDrawFn('globalDraw', reg, helpers, g)).toBe(
      g['globalDraw'] as Function,
    );
    expect(resolveCanvasDrawFn('eval', reg, helpers, g)).toBeUndefined();
    expect(resolveCanvasDrawFn('_aether_x', reg, helpers, g)).toBeUndefined();
    expect(resolveCanvasDrawFn('a.b', reg, helpers, g)).toBeUndefined();
    expect(resolveCanvasDrawFn('toString', reg, {}, {})).toBeUndefined();
  });
});

describe('canvas2d codec: recording facade', () => {
  it('mirrors properties through save/restore', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    ctx.fillStyle = '#ff0000';
    ctx.lineWidth = 4;
    ctx.save();
    ctx.fillStyle = '#00ff00';
    ctx.lineWidth = 0; // invalid: ignored
    expect(ctx.lineWidth).toBe(4);
    ctx.restore();
    expect(ctx.fillStyle).toBe('#ff0000');
    ctx.restore(); // unbalanced: ignored
    expect(calls(rec.commands, 'restore').length).toBe(1);
  });

  it('normalizes line dashes like the canvas spec', () => {
    const ctx = record().ctx as any;
    ctx.setLineDash([5, 10, 15]);
    expect(ctx.getLineDash()).toEqual([5, 10, 15, 5, 10, 15]);
    ctx.setLineDash([1, -1]);
    expect(ctx.getLineDash()).toEqual([5, 10, 15, 5, 10, 15]);
  });

  it('caps line dashes at 16 entries and treats all-zero as solid', () => {
    const ctx = record().ctx as any;
    ctx.setLineDash(new Array(40).fill(2));
    expect(ctx.getLineDash().length).toBe(AE.CANVAS_MAX_DASH_ENTRIES);
    ctx.setLineDash([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    expect(ctx.getLineDash().length).toBe(AE.CANVAS_MAX_DASH_ENTRIES);
    ctx.setLineDash([0, 0]);
    expect(ctx.getLineDash()).toEqual([]);
  });

  it('keeps 32 stops per gradient and snapshots it when set', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    const g = ctx.createLinearGradient(0, 0, 10, 0);
    for (let i = 0; i < 50; i++) g.addColorStop(i / 50, 'red');
    ctx.fillStyle = g;
    g.addColorStop(1, 'blue'); // past the cap, and after the set
    const set = rec.commands.find((c) => c[0] === 'set') as CanvasCommand;
    expect((set[2] as any).stops.length).toBe(AE.CANVAS_MAX_GRADIENT_STOPS);
  });

  it('caps the frame at SECURITY_CANVAS_MAX_BYTES, stickily', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    // Distinct 1000-byte strings: each fillText costs ~1 KB.
    for (let i = 0; i < 100; i++)
      ctx.fillText(String(i).padStart(1000, 'x'), 0, 0);
    expect(rec.truncated()).toBeTrue();
    expect(rec.bytes()).toBeLessThanOrEqual(AE.SECURITY_CANVAS_MAX_BYTES);
    const kept = rec.commands.length;
    expect(kept).toBeGreaterThan(50);
    expect(kept).toBeLessThan(70);
    ctx.fillRect(0, 0, 1, 1); // small, but the frame is already capped
    expect(rec.commands.length).toBe(kept);
  });

  it('binds the byte cap where core does for 17-byte ops', () => {
    // fillRect is 1 + 4 * f32 = 17 bytes in AE2W and in core's AE2D, so
    // 64 KiB holds fewer of them than the command cap.
    const rec = record();
    const ctx = rec.ctx as any;
    for (let i = 0; i < AE.SECURITY_CANVAS_MAX_COMMANDS; i++)
      ctx.fillRect(0, 0, 1, 1);
    expect(rec.truncated()).toBeTrue();
    expect(rec.commands.length).toBe(
      Math.floor((AE.SECURITY_CANVAS_MAX_BYTES - 18) / 17),
    );
  });

  it('counts a repeated string once', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    // 3 * 21840 > SECURITY_CANVAS_MAX_BYTES without string-table deduplication,
    // while 3 * 21841 = 65523 <= SECURITY_CANVAS_MAX_COST.
    const long = 'y'.repeat(21840);
    ctx.fillText(long, 0, 0);
    ctx.fillText(long, 0, 0);
    ctx.fillText(long, 0, 0);
    expect(rec.truncated()).toBeFalse();
    expect(calls(rec.commands, 'fillText').length).toBe(3);
    expect(rec.bytes()).toBeLessThan(22000);
    // A 4th call exceeds SECURITY_CANVAS_MAX_COST despite staying ~22 KiB.
    ctx.fillText(long, 0, 0);
    expect(rec.truncated()).toBeTrue();
    expect(calls(rec.commands, 'fillText').length).toBe(3);
  });

  it('refuses read-back and cross-origin APIs', () => {
    const ctx = record().ctx as any;
    for (const name of UNSUPPORTED_CANVAS_APIS) {
      expect(() => ctx[name]()).toThrowError(TypeError);
    }
    expect(Object.isFrozen(ctx)).toBeTrue();
    expect(ctx.width).toBe(200);
    expect(ctx.height).toBe(100);
  });

  it('drops non-finite arguments', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    ctx.fillRect(NaN, 0, 1, 1);
    ctx.translate(Infinity, 0);
    ctx.fillRect(1, 2, 3, 4);
    expect(calls(rec.commands, 'fillRect')).toEqual([[1, 2, 3, 4]]);
    expect(calls(rec.commands, 'translate')).toEqual([]);
  });

  it('caps the command count and reports truncation', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    // beginPath is one byte, so the count binds before the byte cap.
    for (let i = 0; i < AE.SECURITY_CANVAS_MAX_COMMANDS + 10; i++)
      ctx.beginPath();
    expect(rec.commands.length).toBe(AE.SECURITY_CANVAS_MAX_COMMANDS);
    expect(rec.truncated()).toBeTrue();
  });

  it('throws a budget error past the deadline', () => {
    let t = 0;
    const rec = record({now: () => t, deadline: 4});
    const ctx = rec.ctx as any;
    ctx.fillRect(0, 0, 1, 1);
    t = 5;
    expect(() => ctx.fillRect(0, 0, 1, 1)).toThrowError(
      CanvasBudgetError,
      /RuntimeLimit/,
    );
  });

  it('only accepts gradients the frame created', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    const g = ctx.createLinearGradient(0, 0, 10, 0);
    g.addColorStop(0, 'red');
    g.addColorStop(2, 'blue'); // out of range: ignored
    ctx.fillStyle = g;
    ctx.strokeStyle = {__ae_grad: 'linear', coords: [], stops: []};
    const sets = rec.commands.filter((c) => c[0] === 'set');
    expect(sets.length).toBe(1);
    expect((sets[0][2] as any).stops).toEqual([[0, 'red']]);
  });

  it('accepts setTransform in matrix-object form', () => {
    const rec = record();
    (rec.ctx as any).setTransform({a: 2, d: 3, e: 4});
    expect(calls(rec.commands, 'setTransform')).toEqual([[2, 0, 0, 3, 4, 0]]);
  });

  it('draws strokeText filled, as core does', () => {
    const rec = record();
    (rec.ctx as any).strokeText('hi', 1, 2);
    expect(calls(rec.commands, 'fillText')).toEqual([['hi', 1, 2]]);
  });
});

describe('canvas2d codec: drawPath', () => {
  function trace(d: string): string[] {
    const out: string[] = [];
    const r = (n: number) => Math.round(n * 100) / 100;
    appendSvgPath(d, {
      moveTo: (x, y) => out.push(`M${r(x)},${r(y)}`),
      lineTo: (x, y) => out.push(`L${r(x)},${r(y)}`),
      cubicTo: (_a, _b, _c, _d, x, y) => out.push(`C${r(x)},${r(y)}`),
      quadTo: (_a, _b, x, y) => out.push(`Q${r(x)},${r(y)}`),
      close: () => out.push('Z'),
    });
    return out;
  }

  it('handles absolute, relative and implicit segments', () => {
    expect(trace('M10 10 l5 0 5 5 H0 v-5 z')).toEqual([
      'M10,10',
      'L15,10',
      'L20,15',
      'L0,15',
      'L0,10',
      'Z',
    ]);
    expect(trace('m1 1 2 2')).toEqual(['M1,1', 'L3,3']);
  });

  it('turns arcs into cubics that end at the endpoint', () => {
    const out = trace('M0 0 A10 10 0 0 1 20 0');
    expect(out[0]).toBe('M0,0');
    expect(out.length).toBeGreaterThan(1);
    expect(out[out.length - 1]).toBe('C20,0');
    expect(trace('M0 0 a5 5 0 1 0 10 0').pop()).toBe('C10,0');
  });

  it('parses compact arc flags', () => {
    expect(trace('M0 0 a5 5 0 0110 0').pop()).toBe('C10,0');
  });

  it('keeps what came before a malformed segment', () => {
    expect(trace('M0 0 L10 10 L5')).toEqual(['M0,0', 'L10,10']);
  });
});

describe('canvas2d codec: AE2W binary frames', () => {
  function sample() {
    const rec = record();
    const ctx = rec.ctx as any;
    ctx.fillStyle = 'var(--accent)';
    ctx.font = '12px sans-serif';
    ctx.lineWidth = 2.5;
    ctx.save();
    ctx.translate(10, 20);
    ctx.beginPath();
    ctx.arc(5, 5, 4, 0, 1.5, true);
    ctx.ellipse(1, 2, 3, 4, 0.5, 0, 1, false);
    ctx.fill('evenodd');
    ctx.setLineDash([4, 2]);
    const g = ctx.createRadialGradient(0, 0, 1, 2, 2, 8);
    g.addColorStop(0, 'red');
    g.addColorStop(1, 'var(--accent)');
    ctx.strokeStyle = g;
    ctx.fillText('héllo 🌍', 3, 4);
    ctx.fillText('héllo 🌍', 5, 6);
    ctx.restore();
    return rec;
  }

  it('round-trips a recording exactly at f32 precision', () => {
    const rec = sample();
    const buf = encodeCommands(rec.commands, rec.truncated());
    expect(buf.byteLength).toBe(rec.bytes());
    const out = decodeCommands(buf);
    expect(out).not.toBeNull();
    expect(out!.truncated).toBeFalse();
    const f32 = (v: unknown): unknown =>
      typeof v === 'number'
        ? Math.fround(v)
        : Array.isArray(v)
          ? v.map(f32)
          : v && typeof v === 'object'
            ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, f32(x)]))
            : v;
    expect(out!.commands).toEqual(f32(rec.commands) as CanvasCommand[]);
  });

  it('carries the truncation flag', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    for (let i = 0; i < AE.SECURITY_CANVAS_MAX_COMMANDS + 1; i++)
      ctx.beginPath();
    const out = decodeCommands(encodeCommands(rec.commands, rec.truncated()));
    expect(out!.truncated).toBeTrue();
    expect(out!.commands.length).toBe(AE.SECURITY_CANVAS_MAX_COMMANDS);
  });

  it('rejects malformed buffers instead of guessing', () => {
    const good = encodeCommands(sample().commands);
    expect(decodeCommands({} as any)).toBeNull();
    expect(decodeCommands(good.slice(0, 10))).toBeNull();
    expect(decodeCommands(good.slice(0, good.byteLength - 3))).toBeNull();
    const badMagic = good.slice(0);
    new DataView(badMagic).setUint32(0, 0, true);
    expect(decodeCommands(badMagic)).toBeNull();
    const badOp = good.slice(0);
    new Uint8Array(badOp)[16] = 0xff;
    expect(decodeCommands(badOp)).toBeNull();
    const badCount = good.slice(0);
    new DataView(badCount).setUint32(8, 1, true);
    expect(decodeCommands(badCount)).toBeNull();
    const badTable = good.slice(0);
    new DataView(badTable).setUint32(12, good.byteLength + 4, true);
    expect(decodeCommands(badTable)).toBeNull();
    expect(
      decodeCommands(new ArrayBuffer(AE.SECURITY_CANVAS_MAX_BYTES + 1)),
    ).toBeNull();
  });

  it('decodes into commands the replayer draws', () => {
    const rec = record();
    const ctx = rec.ctx as any;
    ctx.fillStyle = 'var(--accent)';
    ctx.fillRect(1, 2, 3, 4);
    ctx.setLineDash([4, 2]);
    const out = decodeCommands(encodeCommands(rec.commands));
    const log: string[] = [];
    const target: any = {
      canvas: {width: 10, height: 10},
      save() {},
      restore() {},
      setTransform() {},
      clearRect() {},
      fillRect: (...a: number[]) => log.push('fillRect ' + a.join(',')),
      setLineDash: (d: number[]) => log.push('dash ' + d.join(',')),
      set fillStyle(v: string) {
        log.push('fillStyle ' + v);
      },
    };
    replayCommands(target, out!.commands, 1, (v) =>
      v.replace('var(--accent)', '#123456'),
    );
    expect(log).toEqual(['fillStyle #123456', 'fillRect 1,2,3,4', 'dash 4,2']);
  });
});

describe('canvas2d codec: replay', () => {
  function fakeContext() {
    const log: string[] = [];
    const ctx: any = {
      canvas: {width: 400, height: 200},
      save: () => log.push('save'),
      restore: () => log.push('restore'),
      setTransform: (...a: number[]) => log.push('setTransform ' + a.join(',')),
      clearRect: (...a: number[]) => log.push('clearRect ' + a.join(',')),
      fillRect: (...a: number[]) => log.push('fillRect ' + a.join(',')),
      beginPath: () => log.push('beginPath'),
      fill: (r: string) => log.push('fill ' + r),
      setLineDash: (d: number[]) => log.push('dash ' + d.join(',')),
      createLinearGradient: () => ({
        addColorStop: (o: number, c: string) => log.push(`stop ${o} ${c}`),
      }),
    };
    let fs = '';
    Object.defineProperty(ctx, 'fillStyle', {
      get: () => fs,
      set: (v: unknown) => {
        fs = typeof v === 'string' ? v : 'gradient';
        log.push('fillStyle ' + fs);
      },
    });
    return {ctx, log};
  }

  it('clears the whole store, scales by dpr and balances saves', () => {
    const {ctx, log} = fakeContext();
    replayCommands(
      ctx,
      [
        ['call', 'save', []],
        ['call', 'fillRect', [1, 2, 3, 4]],
        ['call', 'resetTransform', []],
        ['call', 'setTransform', [1, 0, 0, 1, 5, 6]],
        ['call', 'getImageData', [0, 0, 1, 1]],
        ['set', 'fillStyle', 'var(--accent)'],
      ],
      2,
      (v) => v.replace('var(--accent)', '#123456'),
    );
    expect(log).toEqual([
      'save',
      'setTransform 1,0,0,1,0,0',
      'clearRect 0,0,400,200',
      'setTransform 2,0,0,2,0,0',
      'save',
      'fillRect 1,2,3,4',
      'setTransform 2,0,0,2,0,0',
      'setTransform 2,0,0,2,10,12',
      'fillStyle #123456',
      'restore',
      'restore',
    ]);
  });

  it('revives recorded gradients with resolved stop colors', () => {
    const {ctx, log} = fakeContext();
    replayCommands(
      ctx,
      [
        [
          'set',
          'fillStyle',
          {
            __ae_grad: 'linear',
            coords: [0, 0, 1, 0],
            stops: [[0.5, 'var(--x)']],
          },
        ],
      ],
      1,
      () => 'red',
    );
    expect(log).toContain('stop 0.5 red');
    expect(log).toContain('fillStyle gradient');
  });
});

// The sandbox runner's half of a canvas tick (sandbox_runner.ts calls
// runCanvasTick with the frame's registry, state and clock).
describe('canvas2d codec: CanvasStateGate', () => {
  it('applies a snapshot at once when no handler is running', () => {
    const gate = new CanvasStateGate<number>();
    expect(gate.offer(1)).toBe(true);
    expect(gate.end()).toBeNull();
  });

  it('holds the latest snapshot until the last handler finishes', () => {
    const gate = new CanvasStateGate<number>();
    gate.begin();
    gate.begin();
    expect(gate.offer(1)).toBe(false);
    expect(gate.offer(2)).toBe(false);
    // One handler is still running: nothing to apply yet.
    expect(gate.end()).toBeNull();
    expect(gate.end()).toBe(2);
    // Handed back once only.
    expect(gate.end()).toBeNull();
    expect(gate.offer(3)).toBe(true);
  });

  it('has nothing to apply if no snapshot arrived mid-handler', () => {
    const gate = new CanvasStateGate<number>();
    gate.begin();
    expect(gate.end()).toBeNull();
  });
});

describe('canvas2d codec: sandbox state keys', () => {
  it('unions watch keys at the top level', () => {
    expect(
      canvasStateKeys([
        new Set(['chart.points', 'zoom']),
        new Set(['state.level']),
      ]),
    ).toEqual(['chart', 'level', 'zoom']);
    expect(canvasStateKeys([])).toEqual([]);
  });

  it('sends everything when any canvas has no watch keys', () => {
    expect(canvasStateKeys([new Set(['zoom']), new Set()])).toBeNull();
  });

  it('tells which changes reach the sandbox', () => {
    expect(stateChangeTouches('chart.points.3', ['chart'])).toBeTrue();
    expect(stateChangeTouches('state.chart', ['chart'])).toBeTrue();
    expect(stateChangeTouches('other', ['chart'])).toBeFalse();
    expect(stateChangeTouches('other', null)).toBeTrue();
  });

  it('copies only the picked keys', () => {
    const state = {a: {n: 1}, b: 2, c: 3};
    const picked = pickCanvasState(state, ['a', 'missing']) as any;
    expect(picked).toEqual({a: {n: 1}});
    expect(picked.a).not.toBe(state.a);
    expect(pickCanvasState(state, null)).toEqual(state);
  });
});

describe('canvas2d codec: sandbox tick', () => {
  function env(
    fns: Record<string, Function>,
    over: Partial<CanvasTickEnv> = {},
  ): CanvasTickEnv {
    return {
      stateVersion: 7,
      resolve: (name) => fns[name],
      state: {level: 3},
      scratch: new Map(),
      measure: estimateTextMetrics,
      now: () => 0,
      ...over,
    };
  }
  const entry = (key: string, fn: string, extra: object = {}) => ({
    key,
    fn,
    stateVersion: 7,
    info: {width: 40, height: 20, t: 1.5, dpr: 2},
    ...extra,
  });

  it('encodes each frame as a transferable AE2W buffer', () => {
    let seen: any;
    const draw = (ctx: any, frame: any, state: any, props: any) => {
      seen = {frame, state, props};
      ctx.fillRect(0, 0, state.level, frame.width);
    };
    const {message, transfer} = runCanvasTick(
      {tick: 9, entries: [entry('a', 'draw')]},
      env({draw}),
    );
    expect(message.type).toBe(AE.IPC_CANVAS_FRAME);
    expect(message.tick).toBe(9);
    expect(message.frames.length).toBe(1);
    const f = message.frames[0];
    expect(f.key).toBe('a');
    expect(f.error).toBeUndefined();
    expect(f.overrun).toBeFalse();
    expect(transfer).toEqual([f.buf!]);
    expect(decodeCommands(f.buf)!.commands).toEqual([
      ['call', 'fillRect', [0, 0, 3, 40]],
    ]);
    expect(seen.frame.t).toBe(1.5);
    expect(seen.frame.dpr).toBe(2);
    expect(Object.isFrozen(seen.frame)).toBeTrue();
    expect(seen.props).toBe(EMPTY_PROPS);
    expect(() => (seen.state.level = 4)).toThrowError(TypeError);
  });

  it("hands draw functions the runner's formatters", () => {
    let label = '';
    const draw = (_c: any, frame: any) => (label = frame.format.number(3));
    const format = frameFormat({number: (v: unknown) => '#' + v});
    runCanvasTick({entries: [entry('a', 'draw')]}, env({draw}, {format}));
    expect(label).toBe('#3');
  });

  it('keeps one scratch buffer per canvas across ticks', () => {
    const scratches: Float64Array[] = [];
    const draw = (_c: any, frame: any) => scratches.push(frame.scratch);
    const e = env({draw});
    runCanvasTick({entries: [entry('a', 'draw'), entry('b', 'draw')]}, e);
    runCanvasTick({entries: [entry('a', 'draw')]}, e);
    expect(scratches[0]).toBe(scratches[2]);
    expect(scratches[0]).not.toBe(scratches[1]);
    expect(e.scratch.size).toBe(2);
  });

  it('reports stale state, missing and throwing draw fns per canvas', () => {
    const ok = (ctx: any) => ctx.beginPath();
    const bad = () => {
      throw new Error('boom');
    };
    const {message, transfer} = runCanvasTick(
      {
        entries: [
          entry('stale', 'ok', {stateVersion: 6}),
          entry('gone', 'nope'),
          entry('bad', 'bad'),
          null,
          'junk',
          entry('ok', 'ok'),
        ],
      },
      env({ok, bad}),
    );
    expect(message.frames.map((f) => [f.key, f.error])).toEqual([
      ['stale', 'state'],
      ['gone', 'missing'],
      ['bad', 'throw'],
      ['ok', undefined],
    ]);
    expect(message.frames[2].message).toBe('boom');
    expect(transfer.length).toBe(1);
  });

  it('turns a draw fn past the ceiling into a budget error', () => {
    let t = 0;
    const slow = (ctx: any) => {
      ctx.fillRect(0, 0, 1, 1);
      t += AE.SECURITY_CANVAS_EXECUTION_CEILING_MS + 1;
      ctx.fillRect(0, 0, 1, 1);
    };
    const {message, transfer} = runCanvasTick(
      {entries: [entry('s', 'slow')]},
      env({slow}, {now: () => t}),
    );
    expect(message.frames[0].error).toBe('budget');
    expect(message.frames[0].message).toMatch(/RuntimeLimit/);
    expect(transfer).toEqual([]);
  });

  it('flags a frame that finished past the ceiling as an overrun', () => {
    let t = 0;
    const lateFinish = (ctx: any) => {
      ctx.fillRect(0, 0, 1, 1);
      t += AE.SECURITY_CANVAS_EXECUTION_CEILING_MS + 1; // no op after
    };
    const {message} = runCanvasTick(
      {entries: [entry('l', 'lateFinish')]},
      env({lateFinish}, {now: () => t}),
    );
    expect(message.frames[0].error).toBeUndefined();
    expect(message.frames[0].overrun).toBeTrue();
  });

  it('carries truncation and caps the entries per tick', () => {
    const flood = (ctx: any) => {
      for (let i = 0; i <= AE.SECURITY_CANVAS_MAX_COMMANDS; i++)
        ctx.beginPath();
    };
    const one = runCanvasTick({entries: [entry('f', 'flood')]}, env({flood}));
    expect(decodeCommands(one.message.frames[0].buf)!.truncated).toBeTrue();

    const noop = () => {};
    const many = Array.from({length: CANVAS_TICK_MAX_ENTRIES + 5}, (_, i) =>
      entry('k' + i, 'noop'),
    );
    const {message} = runCanvasTick({entries: many}, env({noop}));
    expect(message.frames.length).toBe(CANVAS_TICK_MAX_ENTRIES);
  });

  it('warns when a draw fn reads a key the page did not send', () => {
    const warnings: string[] = [];
    const draw = (ctx: any, frame: any, state: any) => {
      ctx.fillRect(0, 0, state.level, state.hidden ?? 1);
      void state.hidden;
      void state.hasOwnProperty;
    };
    const {message} = runCanvasTick(
      {tick: 1, entries: [entry('a', 'draw')]},
      env({draw}, {stateKeys: ['level'], warn: (m) => warnings.push(m)}),
    );
    expect(message.frames[0].error).toBeUndefined();
    expect(warnings.length).toBe(1);
    expect(warnings[0]).toMatch(/state\.hidden/);
    // The whole state was sent: nothing to warn about.
    warnings.length = 0;
    runCanvasTick(
      {tick: 2, entries: [entry('a', 'draw')]},
      env({draw}, {stateKeys: null, warn: (m) => warnings.push(m)}),
    );
    expect(warnings).toEqual([]);
  });

  it('ignores a malformed tick', () => {
    for (const data of [null, 'x', {entries: 'x'}, {}]) {
      const {message, transfer} = runCanvasTick(data, env({}));
      expect(message.frames).toEqual([]);
      expect(message.tick).toBe(0);
      expect(transfer).toEqual([]);
    }
  });
});

// DOM tier: the lazy canvas2d chunk on a real server-rendered page. jsdom
// has no 2D context, so `getContext` hands out a recorder of the calls the
// replayer makes.
describeDom('canvas2d plugin on a booted page', () => {
  const ROUTE = 'aetherux/jsx/07_vector_canvas';
  const pluginJs = () =>
    fs.readFileSync(
      path.join(path.dirname(specEnv().runtime), 'plugins', 'canvas2d.js'),
      'utf8',
    );
  let page: BootedPage | null = null;
  afterEach(() => {
    page?.close();
    page = null;
  });

  function stubCanvas(win: any, log: string[]): void {
    win.HTMLCanvasElement.prototype.getContext = function () {
      const el = this;
      return new win.Proxy(
        {},
        {
          get(_t: unknown, p: unknown) {
            if (p === 'canvas') return el;
            if (typeof p !== 'string') return undefined;
            return () => log.push(p);
          },
          set(_t: unknown, p: unknown) {
            log.push('set ' + String(p));
            return true;
          },
        },
      );
    };
  }
  const wait = (ms: number) =>
    new Promise<void>((r) => page!.window.setTimeout(r, ms));

  it('is a lazy chunk the page preloads, and draws on boot', async () => {
    expect(fs.readFileSync(specEnv().runtime, 'utf8')).not.toContain(
      'registerCanvasDraw',
    );
    const log: string[] = [];
    page = bootGoldenPage(ROUTE, {beforeBoot: (win) => stubCanvas(win, log)});
    const preload = page.document.querySelector(
      'link[rel="modulepreload"][href*="/plugins/canvas2d."]',
    );
    expect(preload).not.toBeNull();
    expect(page.window.AetherPlugins.canvas2d).toBeDefined();
    // The first draw waits for the sandbox chunk, which loads alongside this
    // one and may land a few retries (50 ms apart) after boot on a slow host.
    for (let i = 0; i < 40 && !log.includes('stroke'); i++) await wait(50);
    expect(log).toContain('lineTo');
    expect(log).toContain('stroke');
  });

  it('hydrates the page when the chunk lands after boot', async () => {
    const log: string[] = [];
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, log);
        win.document
          .querySelectorAll('link[href*="/plugins/canvas2d."]')
          .forEach((l: Element) => l.remove());
      },
    });
    await page.settle();
    expect(log).not.toContain('stroke');
    page.window.eval(pluginJs());
    await page.settle();
    expect(log).toContain('stroke');
  });

  it('draws a static canvas whose route script lands after the chunk', async () => {
    // SPA navigation from a page without a canvas: runRouteScripts imports
    // the canvas2d chunk (payload.plugin_urls), which hydrates the page at
    // once, before the route script defining the draw fn has run. The
    // canvas is then managed, so the hydration after the route script must
    // still draw it: a static canvas is never ticked again.
    const log: string[] = [];
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, log);
        win.document
          .querySelectorAll('link[href*="/plugins/canvas2d."]')
          .forEach((l: Element) => l.remove());
        win.document
          .getElementById('wave_canvas')
          .removeAttribute(AE.ATTR_ANIMATE);
      },
    });
    await page.settle();
    const win = page.window;
    const canvas = page.document.getElementById('wave_canvas')!;
    const name = canvas.getAttribute(AE.ATTR_DRAW_FN)!;
    const helpers = win.Aether.helpers ?? {};
    const fromHelpers = Object.prototype.hasOwnProperty.call(helpers, name);
    const drawFn = fromHelpers ? helpers[name] : win[name];
    expect(typeof drawFn).toBe('function');
    if (fromHelpers) delete helpers[name];
    delete win[name];
    const warn = spyOn(win.console, 'warn');

    // The chunk lands while the route script is still loading.
    win.Aether.routeScriptsInFlight = 1;
    win.eval(pluginJs());
    await page.settle();
    expect(log).not.toContain('stroke');
    expect(warn).not.toHaveBeenCalled();

    // The route script runs, then the page is hydrated again (spa.ts).
    if (fromHelpers) helpers[name] = drawFn;
    else win[name] = drawFn;
    win.Aether.routeScriptsInFlight = 0;
    win.AetherPlugins.canvas2d.afterHydrate(
      page.document.getElementById('ae-root'),
    );
    await page.settle();
    expect(log).toContain('stroke');
    expect(warn).not.toHaveBeenCalled();
  });

  it('warns about a missing draw fn when no route script is loading', async () => {
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, []);
        win.document
          .querySelectorAll('link[href*="/plugins/canvas2d."]')
          .forEach((l: Element) => l.remove());
        win.document
          .getElementById('wave_canvas')
          .setAttribute(AE.ATTR_DRAW_FN, '__ae_canvas_draw_missing');
      },
    });
    await page.settle();
    const warn = spyOn(page.window.console, 'warn');
    page.window.eval(pluginJs());
    await page.settle();
    expect(warn).toHaveBeenCalledWith(
      jasmine.stringMatching(/__ae_canvas_draw_missing is not defined/),
    );
  });

  it('draws a static sandboxed canvas once its route script lands', async () => {
    const log: string[] = [];
    const sent: any[] = [];
    const sandbox: any = {
      epoch: 0,
      onCanvasFrame: null,
      onRouteLoaded: null,
      routeLoadsInFlight: 1,
      postCanvas: (msg: any) => sent.push(msg),
    };
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, log);
        win.document
          .getElementById('ae-root')
          .setAttribute(AE.ATTR_DATA_SANDBOXED, 'true');
        // Static: drawn once, never ticked again on its own.
        win.document
          .getElementById('wave_canvas')
          .removeAttribute(AE.ATTR_ANIMATE);
      },
      afterRuntime: (win) => {
        win.Aether.sandbox = sandbox;
      },
    });
    const warn = spyOn(page.window.console, 'warn');
    await page.settle();
    const ticks = () => sent.filter((m) => m.type === AE.IPC_CANVAS_TICK);
    expect(ticks().length).toBe(1);
    expect(typeof sandbox.onRouteLoaded).toBe('function');
    const key = ticks()[0].entries[0].key;

    // The route script is still loading: no draw fn yet, and no warning.
    // (Answer any redraw boot queued meanwhile the same way.)
    let answered = 0;
    while (answered < ticks().length) {
      answered = ticks().length;
      sandbox.onCanvasFrame({frames: [{key, error: 'missing'}]});
      await page.settle();
    }
    expect(warn).not.toHaveBeenCalled();
    const before = ticks().length;

    // It lands: the canvas is asked for again and its frame is drawn.
    sandbox.routeLoadsInFlight = 0;
    sandbox.onRouteLoaded();
    await page.settle();
    expect(ticks().length).toBe(before + 1);
    sandbox.onCanvasFrame({
      frames: [
        {key, buf: encodeCommands([['call', 'fillRect', [1, 2, 3, 4]]])},
      ],
    });
    expect(log).toContain('fillRect');

    // A later route load does not redraw a canvas that has its frame.
    sandbox.onRouteLoaded();
    await page.settle();
    expect(ticks().length).toBe(before + 1);

    expect(warn).not.toHaveBeenCalled();
  });

  it('warns about a missing sandboxed draw fn when nothing is loading', async () => {
    const sent: any[] = [];
    const sandbox: any = {
      epoch: 0,
      onCanvasFrame: null,
      routeLoadsInFlight: 0,
      postCanvas: (msg: any) => sent.push(msg),
    };
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, []);
        win.document
          .getElementById('ae-root')
          .setAttribute(AE.ATTR_DATA_SANDBOXED, 'true');
      },
      afterRuntime: (win) => {
        win.Aether.sandbox = sandbox;
      },
    });
    const warn = spyOn(page.window.console, 'warn');
    await page.settle();
    const tick = sent.find((m) => m.type === AE.IPC_CANVAS_TICK);
    sandbox.onCanvasFrame({
      frames: [{key: tick.entries[0].key, error: 'missing'}],
    });
    expect(warn).toHaveBeenCalledWith(
      jasmine.stringMatching(/is not defined in the sandbox/),
    );
  });

  it('sends the sandbox only the watched state keys', async () => {
    const sent: any[] = [];
    const sandbox: any = {
      epoch: 0,
      onCanvasFrame: null,
      postCanvas: (msg: any) => sent.push(msg),
    };
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, []);
        win.document
          .getElementById('ae-root')
          .setAttribute(AE.ATTR_DATA_SANDBOXED, 'true');
        win.document
          .getElementById('wave_canvas')
          .setAttribute(AE.ATTR_WATCH, 'bar1');
      },
      afterRuntime: (win) => {
        win.Aether.sandbox = sandbox;
      },
    });
    await page.settle();
    const states = () => sent.filter((m) => m.type === AE.IPC_CANVAS_STATE);
    expect(states().length).toBe(1);
    expect(states()[0].keys).toEqual(['bar1']);
    expect(
      Object.keys(states()[0].state).every((k) => k === 'bar1'),
    ).toBeTrue();

    // Answer the tick so the next one can go out.
    const answer = () => {
      const ticks = sent.filter((m) => m.type === AE.IPC_CANVAS_TICK);
      const key = ticks[ticks.length - 1].entries[0].key;
      sandbox.onCanvasFrame({
        frames: [
          {key, buf: encodeCommands([['call', 'fillRect', [0, 0, 1, 1]]])},
        ],
      });
    };
    answer();

    // A key no sandboxed canvas watches is not sent.
    page.Aether.applyStateUpdate({unwatched_key: 5});
    await wait(60);
    expect(states().length).toBe(1);
    answer();

    // A watched one is, alone.
    page.Aether.applyStateUpdate({bar1: 42});
    await wait(60);
    expect(states().length).toBe(2);
    expect(states()[1].state).toEqual({bar1: 42});
    expect(states()[1].version).toBeGreaterThan(states()[0].version);
  });

  it('batches sandboxed canvases over the binary canvas channel', async () => {
    const log: string[] = [];
    const sent: any[] = [];
    const sandbox: any = {
      epoch: 0,
      onCanvasFrame: null,
      postCanvas: (msg: any) => sent.push(msg),
    };
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        stubCanvas(win, log);
        win.document
          .getElementById('ae-root')
          .setAttribute(AE.ATTR_DATA_SANDBOXED, 'true');
      },
      afterRuntime: (win) => {
        win.Aether.sandbox = sandbox;
      },
    });
    await page.settle();
    // State once, then one tick for the canvas; nothing ran in the page.
    expect(sent.map((m) => m.type)).toEqual([
      AE.IPC_CANVAS_STATE,
      AE.IPC_CANVAS_TICK,
    ]);
    expect(log).not.toContain('lineTo');
    const tick = sent[1];
    expect(tick.entries.length).toBe(1);
    expect(tick.entries[0].fn).toMatch(/^__ae_canvas_draw_[0-9A-Za-z]+_1$/);
    expect(tick.entries[0].stateVersion).toBe(sent[0].version);
    expect(typeof sandbox.onCanvasFrame).toBe('function');

    // The frame's answer is replayed.
    const key = tick.entries[0].key;
    sandbox.onCanvasFrame({
      frames: [
        {key, buf: encodeCommands([['call', 'fillRect', [1, 2, 3, 4]]])},
      ],
    });
    expect(log).toContain('fillRect');

    // A state change is sent once, ahead of the next tick.
    page.Aether.applyStateUpdate({bar1: 42});
    await wait(60);
    const states = sent.filter((m) => m.type === AE.IPC_CANVAS_STATE);
    expect(states.length).toBe(2);
    expect(states[1].version).toBeGreaterThan(states[0].version);
    expect(states[1].state.bar1).toBe(42);
    const ticks = sent.filter((m) => m.type === AE.IPC_CANVAS_TICK);
    expect(ticks.length).toBe(2); // one outstanding tick at a time
    expect(sent.indexOf(states[1])).toBeLessThan(sent.indexOf(ticks[1]));

    // A malformed frame is dropped, not drawn.
    log.length = 0;
    sandbox.onCanvasFrame({
      frames: [{key, buf: new ArrayBuffer(40)}],
    });
    expect(log).not.toContain('fillRect');

    // A frame that stops answering pauses only its canvas.
    await wait(AE.CANVAS_SANDBOX_STALL_MS + 100);
    const canvas = page.document.getElementById('wave_canvas');
    expect(canvas.getAttribute(AE.ATTR_CANVAS_ERROR)).toBe('stalled');
  });
});

// DOM tier: the svg_motion chunk (an <svg ae-smil> whose only motion is
// native SMIL). jsdom has no SMIL timeline, so the SVG timing methods are
// spies.
describeDom('svg_motion plugin on a booted page', () => {
  const ROUTE = 'aetherux/jsx/07_vector_canvas';
  let page: BootedPage | null = null;
  afterEach(() => {
    page?.close();
    page = null;
  });

  function boot(opts: {reduce?: boolean} = {}) {
    const calls: string[] = [];
    const observers: any[] = [];
    page = bootGoldenPage(ROUTE, {
      beforeBoot: (win) => {
        const proto = win.SVGSVGElement.prototype;
        proto.setCurrentTime = function (t: number) {
          calls.push(this.id + ':time ' + t);
        };
        proto.pauseAnimations = function () {
          calls.push(this.id + ':pause');
        };
        proto.unpauseAnimations = function () {
          calls.push(this.id + ':play');
        };
        win.IntersectionObserver = class {
          cb: any;
          targets: any[] = [];
          constructor(cb: any) {
            this.cb = cb;
            observers.push(this);
          }
          observe(el: any) {
            this.targets.push(el);
          }
          unobserve() {}
          disconnect() {}
        };
        const realMm = win.matchMedia;
        win.matchMedia = (q: string) =>
          q.includes('reduced-motion')
            ? {...realMm(q), matches: Boolean(opts.reduce)}
            : realMm(q);
        // A SMIL-only SVG, as the SSR marks it, and the chunk's preload.
        const doc = win.document;
        const svg = doc.getElementById('vector_svg');
        svg.setAttribute(AE.ATTR_SMIL, 'true');
        const anim = doc.createElementNS(
          'http://www.w3.org/2000/svg',
          'animate',
        );
        svg.firstElementChild.appendChild(anim);
        const link = doc.createElement('link');
        link.rel = 'modulepreload';
        link.href = '/_aether/scripts/plugins/svg_motion.js';
        doc.head.appendChild(link);
      },
    });
    // The chunk's observer is the one watching the SMIL-only SVG.
    const io = () =>
      observers.find((o) => o.targets.some((t: any) => t.id === 'vector_svg'));
    return {calls, io};
  }

  it('is a lazy chunk, apart from the runtime and canvas2d', () => {
    const dir = path.join(path.dirname(specEnv().runtime), 'plugins');
    const chunk = fs.readFileSync(path.join(dir, 'svg_motion.js'), 'utf8');
    expect(chunk).not.toContain('registerCanvasDraw');
    expect(fs.readFileSync(specEnv().runtime, 'utf8')).not.toContain(
      AE.ATTR_SMIL,
    );
  });

  it('restarts SMIL at hydration and pauses it offscreen', () => {
    const {calls, io} = boot();
    expect(page!.window.AetherPlugins.svg_motion).toBeDefined();
    const mine = calls.filter((c) => c.startsWith('vector_svg:'));
    expect(mine).toEqual(['vector_svg:time 0', 'vector_svg:play']);
    // The frame-animated SVG is canvas2d's, not this chunk's.
    const svg = page!.document.getElementById('vector_svg');
    expect(io().targets).toEqual([svg]);
    expect(
      calls.some((c) => c.startsWith('pulse_svg:') && c.endsWith('time 0')),
    ).toBeTrue(); // canvas2d's own

    calls.length = 0;
    io().cb([{target: svg, isIntersecting: false}]);
    expect(calls).toEqual(['vector_svg:pause']);
    calls.length = 0;
    io().cb([{target: svg, isIntersecting: true}]);
    expect(calls).toEqual(['vector_svg:play']);
  });

  it('holds SMIL at time 0 under reduced motion', () => {
    const {calls} = boot({reduce: true});
    const mine = calls.filter((c) => c.startsWith('vector_svg:'));
    expect(mine).toEqual([
      'vector_svg:time 0',
      'vector_svg:pause',
      'vector_svg:time 0',
    ]);
  });

  it('scrubs SMIL path d morphing via ae-svg-progress and dispatches ae-anim-complete', () => {
    boot();
    const doc = page!.document;
    const win = page!.window;
    const svg = doc.getElementById('vector_svg')!;
    const pathEl = doc.createElementNS('http://www.w3.org/2000/svg', 'path');
    pathEl.setAttribute('d', 'M 0 0 L 10 0');
    const anim = doc.createElementNS('http://www.w3.org/2000/svg', 'animate');
    anim.setAttribute('attributeName', 'd');
    anim.setAttribute('values', 'M 0 0 L 10 0;M 0 0 L 10 20');
    anim.setAttribute('dur', '1000ms');
    pathEl.appendChild(anim);
    svg.appendChild(pathEl);

    svg.setAttribute(AE.ATTR_SVG_START, '0.2');
    svg.setAttribute(AE.ATTR_SVG_END, '0.8');
    // As the SSR emits it: the attribute names a manifest expression.
    win.Aether.registerExpressions('m_anim', {
      e_anim_done: (
        state: Record<string, unknown>,
        props: {$event: {progress: number; playing: boolean}},
      ) => {
        state['doneProgress'] = props.$event.progress;
        state['donePlaying'] = props.$event.playing ? 'yes' : 'no';
      },
    });
    svg.setAttribute(AE.ATTR_ANIMATION_COMPLETE, 'e_anim_done');

    // Scrub to 50% of [0.2, 0.8] -> effective progress 0.5 -> L 10 10
    win.Aether.attributeHandlers[AE.ATTR_SVG_PROGRESS](svg, '0.5');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 10');
    expect(win.Aether.state.doneProgress).toBeUndefined();

    // Scrub to 100% -> effective progress 0.8 -> L 10 16 and fires ae-anim-complete
    win.Aether.attributeHandlers[AE.ATTR_SVG_PROGRESS](svg, '1');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 16');
    expect(win.Aether.state.doneProgress).toBeCloseTo(0.8, 5);
    expect(win.Aether.state.donePlaying).toBe('no');
  });

  it('pauses on the current frame, resumes from it, and restarts after stop', () => {
    boot();
    const doc = page!.document;
    const win = page!.window;
    let clock = 0;
    spyOn(win.performance, 'now').and.callFake(() => clock);
    win.requestAnimationFrame = () => 0;
    const svg = doc.getElementById('vector_svg')!;
    const pathEl = doc.createElementNS('http://www.w3.org/2000/svg', 'path');
    pathEl.setAttribute('d', 'M 0 0 L 10 0');
    const anim = doc.createElementNS('http://www.w3.org/2000/svg', 'animate');
    anim.setAttribute('attributeName', 'd');
    anim.setAttribute('values', 'M 0 0 L 10 0;M 0 0 L 10 20');
    anim.setAttribute('dur', '1000ms');
    pathEl.appendChild(anim);
    svg.appendChild(pathEl);
    const setState = (v: string) =>
      win.Aether.attributeHandlers[AE.ATTR_SVG_STATE](svg, v);

    setState('playing');
    clock = 250;
    setState('paused');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 5');
    clock = 900; // Paused: the clock does not advance.
    setState('PLAYBACK_STATE_PAUSED');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 5');
    setState('playing');
    clock = 1150;
    setState('playing');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 10');
    setState('stopped');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 0');
    clock = 2000;
    setState('playing');
    clock = 2100;
    setState('playing');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 2');
  });

  it('continues from the current frame across speed changes and fires per loop', () => {
    boot();
    const doc = page!.document;
    const win = page!.window;
    let clock = 0;
    spyOn(win.performance, 'now').and.callFake(() => clock);
    win.requestAnimationFrame = () => 0;
    const svg = doc.getElementById('vector_svg')!;
    const pathEl = doc.createElementNS('http://www.w3.org/2000/svg', 'path');
    pathEl.setAttribute('d', 'M 0 0 L 10 0');
    const anim = doc.createElementNS('http://www.w3.org/2000/svg', 'animate');
    anim.setAttribute('attributeName', 'd');
    anim.setAttribute('values', 'M 0 0 L 10 0;M 0 0 L 10 20');
    anim.setAttribute('dur', '1000ms');
    anim.setAttribute('repeatCount', 'indefinite');
    pathEl.appendChild(anim);
    svg.appendChild(pathEl);
    let fired = 0;
    win.Aether.registerExpressions('m_loop', {e_loop_done: () => void fired++});
    svg.setAttribute(AE.ATTR_ANIMATION_COMPLETE, 'e_loop_done');
    const setSpeed = (v: string) =>
      win.Aether.attributeHandlers[AE.ATTR_SVG_SPEED](svg, v);

    setSpeed('1');
    clock = 250;
    setSpeed('2'); // 0..250 ms ran at 1x.
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 5');
    clock = 375;
    setSpeed('-1'); // 250..375 ms ran at 2x.
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 10');
    clock = 625;
    setSpeed('1');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 5');
    expect(fired).toBe(0);
    clock = 1500; // 0.25 + 0.875 wraps past the end once, to 0.125.
    setSpeed('1');
    expect(pathEl.getAttribute('d')).toBe('M 0 0 L 10 2.5');
    expect(fired).toBe(1);
  });
});
