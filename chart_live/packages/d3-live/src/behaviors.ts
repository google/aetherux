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
 * d3-dispatch, d3-selection's pointer helpers, d3-zoom, d3-drag and d3-brush.
 *
 * The behaviors follow D3: the same listeners (`wheel.zoom`, `mousedown.drag`, ...), DOM
 * (brush overlay, selection and handles), event objects, gesture bookkeeping and math. Pointer
 * gestures are tracked through listeners on the root `<svg>` (the engine's stand-in for
 * `event.view`). Hosts that recognize gestures natively deliver them as `zoom` / `drag*` /
 * `brush` inputs; those run through the same gesture code (filters, constraints, events).
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './chunks/shared-runtime';
import type {Dispatch} from './dispatch';
import type {Selection} from './selection';
import type {Timer, Transition} from './transition';
import type {VNode} from './vdom';

type Fn = (this: unknown, ...args: unknown[]) => unknown;
type Ext = [[number, number], [number, number]];
type AnyNode = VNode & Record<string, unknown>;

const dispatch = (...types: string[]): Dispatch =>
  (getShared().dispatch['dispatch'] as (...t: string[]) => Dispatch)(...types);
const pointer = (event: unknown, node?: unknown): [number, number] =>
  (getShared().dispatch['pointer'] as (e: unknown, n?: unknown) => [number, number])(event, node);
const pointers = (events: unknown, target?: unknown): Array<[number, number]> =>
  (getShared().dispatch['pointers'] as (e: unknown, t?: unknown) => Array<[number, number]>)(events, target);
const select = (selector: unknown): Selection => getShared().select(selector);
const interrupt = (node: VNode, name?: string): void => getShared().interrupt(node, name);
const timeout = (cb: (elapsed: number) => void, delay?: number, time?: number): Timer =>
  getShared().timeout(cb, delay, time);
const interpolateValue = (a: unknown, b: unknown) =>
  (getShared().interpolate['interpolate'] as (a: unknown, b: unknown) => unknown)(a, b);
const getInterpolateZoom = () => getShared().interpolate['interpolateZoom'];

// ----------------------------------------------------------------------------- shared helpers

function noevent(event: unknown) {
  const e = event as {preventDefault?: () => void; stopImmediatePropagation?: () => void};
  e?.preventDefault?.();
  e?.stopImmediatePropagation?.();
}

function nopropagation(event: unknown) {
  (event as {stopImmediatePropagation?: () => void})?.stopImmediatePropagation?.();
}

/** The engine's stand-in for `event.view`: pointer moves and releases bubble to the root svg. */
function viewOf(node: VNode): Selection {
  return select(node.ownerDocument.svgRoot);
}

function constant<T>(x: T): () => T {
  return () => x;
}

function svgRootExtent(node: VNode): Ext {
  const svg = node.ownerSVGElement ?? node;
  const vb = svg.getAttribute('viewBox');
  if (vb) {
    const [x, y, w, h] = vb.split(/[\s,]+/).map(Number);
    return [
      [x, y],
      [x + w, y + h],
    ];
  }
  const root = node.ownerDocument.svgRoot;
  const w = parseFloat(svg.getAttribute('width') ?? '') || parseFloat(root.getAttribute('width') ?? '') || 0;
  const h = parseFloat(svg.getAttribute('height') ?? '') || parseFloat(root.getAttribute('height') ?? '') || 0;
  return [
    [0, 0],
    [w, h],
  ];
}

function defineEvent(target: object, props: Record<string, unknown>) {
  for (const [k, value] of Object.entries(props)) {
    Object.defineProperty(target, k, {value, enumerable: k !== '_', configurable: true});
  }
}

/** Reports a behavior to hosts that recognize gestures natively. */
function reportBehavior(node: VNode, entry: Record<string, unknown>) {
  node.ownerDocument.behaviors.set(`${entry['kind']}:${node.id}`, {targetNodeId: node.id, ...entry} as never);
}

function isSelection(x: unknown): x is Selection {
  return x instanceof getShared().Selection;
}

function selectionOf(collection: Selection | Transition): Selection {
  return (collection as Transition).selection ? (collection as Transition).selection() : (collection as Selection);
}

// ----------------------------------------------------------------------------- zoom transform

export class ZoomTransform {
  k: number;
  x: number;
  y: number;

  constructor(k: number, x: number, y: number) {
    this.k = k;
    this.x = x;
    this.y = y;
  }

  scale(k: number): ZoomTransform {
    return k === 1 ? this : new ZoomTransform(this.k * k, this.x, this.y);
  }

  translate(x: number, y: number): ZoomTransform {
    return (x === 0) && (y === 0) ? this : new ZoomTransform(this.k, this.x + this.k * x, this.y + this.k * y);
  }

  apply(point: ArrayLike<number>): [number, number] {
    return [point[0] * this.k + this.x, point[1] * this.k + this.y];
  }

  applyX(x: number): number {
    return x * this.k + this.x;
  }

  applyY(y: number): number {
    return y * this.k + this.y;
  }

  invert(location: ArrayLike<number>): [number, number] {
    return [(location[0] - this.x) / this.k, (location[1] - this.y) / this.k];
  }

  invertX(x: number): number {
    return (x - this.x) / this.k;
  }

  invertY(y: number): number {
    return (y - this.y) / this.k;
  }

  rescaleX<S extends {copy(): S; range(): number[]; invert(v: number): unknown; domain(d: unknown[]): S}>(x: S): S {
    return x.copy().domain(x.range().map(this.invertX, this).map(x.invert, x));
  }

  rescaleY<S extends {copy(): S; range(): number[]; invert(v: number): unknown; domain(d: unknown[]): S}>(y: S): S {
    return y.copy().domain(y.range().map(this.invertY, this).map(y.invert, y));
  }

  toString(): string {
    return `translate(${this.x},${this.y}) scale(${this.k})`;
  }
}

export const zoomIdentity = new ZoomTransform(1, 0, 0);

export function zoomTransform(node: unknown): ZoomTransform {
  let n = node as AnyNode | null;
  while (!n?.['__zoom']) {
    n = (n?.parentNode as AnyNode | null) ?? null;
    if (!n) return zoomIdentity;
  }
  return n['__zoom'] as ZoomTransform;
}
zoomTransform.prototype = ZoomTransform.prototype;

function setZoom(node: VNode, t: ZoomTransform) {
  (node as AnyNode)['__zoom'] = t;
  node.properties.set('__zoom', t);
}

// ----------------------------------------------------------------------------- zoom

type ZoomExtentFn = (this: VNode, ...args: unknown[]) => Ext;
type Constrain = (t: ZoomTransform, extent: Ext, translateExtent: Ext) => ZoomTransform;

function defaultConstrain(transform: ZoomTransform, extent: Ext, translateExtent: Ext): ZoomTransform {
  const dx0 = transform.invertX(extent[0][0]) - translateExtent[0][0];
  const dx1 = transform.invertX(extent[1][0]) - translateExtent[1][0];
  const dy0 = transform.invertY(extent[0][1]) - translateExtent[0][1];
  const dy1 = transform.invertY(extent[1][1]) - translateExtent[1][1];
  return transform.translate(
    dx1 > dx0 ? (dx0 + dx1) / 2 : Math.min(0, dx0) || Math.max(0, dx1),
    dy1 > dy0 ? (dy0 + dy1) / 2 : Math.min(0, dy0) || Math.max(0, dy1),
  );
}

interface ZoomGesture {
  that: AnyNode;
  args: unknown[];
  active: number;
  sourceEvent: unknown;
  extent: Ext;
  taps: number;
  mouse?: [[number, number], [number, number]];
  touch0?: [[number, number], [number, number], unknown];
  touch1?: [[number, number], [number, number], unknown];
  wheel?: Timer | null;
  moved?: boolean;
  taps0?: unknown;
  event(e: unknown): ZoomGesture;
  start(): ZoomGesture;
  zoom(key: string | null, t: ZoomTransform): ZoomGesture;
  end(): ZoomGesture;
}

export function zoom() {
  let filter: Fn = function (this: unknown, event: unknown) {
    const e = event as {ctrlKey?: boolean; type?: string; button?: number};
    return (!e.ctrlKey || e.type === 'wheel') && !e.button;
  };
  let extent: ZoomExtentFn = function (this: VNode) {
    return svgRootExtent(this);
  };
  let constrain: Constrain = defaultConstrain;
  let wheelDelta: Fn = function (this: unknown, event: unknown) {
    const e = event as {deltaY?: number; deltaMode?: number; ctrlKey?: boolean};
    return -(e.deltaY ?? 0) * (e.deltaMode === 1 ? 0.05 : e.deltaMode ? 1 : 0.002) * (e.ctrlKey ? 10 : 1);
  };
  let touchable: Fn = () => false;
  let scaleExtent: [number, number] = [0, Infinity];
  let translateExtent: Ext = [
    [-Infinity, -Infinity],
    [Infinity, Infinity],
  ];
  let duration = 250;
  let interpolate: (a: number[], b: number[]) => (t: number) => number[] = getInterpolateZoom() as never;
  const listeners = dispatch('start', 'zoom', 'end');
  let touchstarting: Timer | null = null;
  let touchfirst: unknown;
  let touchending: Timer | null = null;
  const touchDelay = 500;
  const wheelDelay = 150;
  let clickDistance2 = 0;
  let tapDistance = 10;

  const scale = (transform: ZoomTransform, k: number) => {
    k = Math.max(scaleExtent[0], Math.min(scaleExtent[1], k));
    return k === transform.k ? transform : new ZoomTransform(k, transform.x, transform.y);
  };
  const translate = (transform: ZoomTransform, p0: ArrayLike<number>, p1: ArrayLike<number>) => {
    const x = p0[0] - p1[0] * transform.k;
    const y = p0[1] - p1[1] * transform.k;
    return x === transform.x && y === transform.y ? transform : new ZoomTransform(transform.k, x, y);
  };
  const centroid = (e: Ext): [number, number] => [(+e[0][0] + +e[1][0]) / 2, (+e[0][1] + +e[1][1]) / 2];

  const report = (node: VNode) =>
    reportBehavior(node, {
      kind: 'zoom',
      scaleExtent: scaleExtent.slice(),
      ...(Number.isFinite(translateExtent[0][0]) ? {translateExtent} : {}),
      zoomTransform: {k: zoomTransform(node).k, x: zoomTransform(node).x, y: zoomTransform(node).y},
    });

  function gesture(that: AnyNode, args: unknown[], clean?: boolean): ZoomGesture {
    return (!clean && (that['__zooming'] as ZoomGesture)) || makeGesture(that, args);
  }

  function makeGesture(that: AnyNode, args: unknown[]): ZoomGesture {
    const g: ZoomGesture = {
      that,
      args,
      active: 0,
      sourceEvent: null,
      extent: extent.apply(that, args),
      taps: 0,
      event(e) {
        if (e) g.sourceEvent = e;
        return g;
      },
      start() {
        if (++g.active === 1) {
          that['__zooming'] = g;
          emit('start');
        }
        return g;
      },
      zoom(key, transform) {
        if (g.mouse && key !== 'mouse') g.mouse[1] = transform.invert(g.mouse[0]);
        if (g.touch0 && key !== 'touch') g.touch0[1] = transform.invert(g.touch0[0]);
        if (g.touch1 && key !== 'touch') g.touch1[1] = transform.invert(g.touch1[0]);
        setZoom(that, transform);
        report(that);
        emit('zoom');
        return g;
      },
      end() {
        if (--g.active === 0) {
          delete that['__zooming'];
          emit('end');
        }
        return g;
      },
    };
    const emit = (type: string) => {
      const d = select(that).datum();
      const ev = {};
      defineEvent(ev, {
        type,
        sourceEvent: g.sourceEvent,
        target: zoomBehavior,
        transform: that['__zoom'],
        _: listeners,
      });
      listeners.call(type, that, ev, d);
    };
    return g;
  }

  function schedule(
    transition: Transition,
    transform: ZoomTransform | Fn,
    point: ArrayLike<number> | Fn | null | undefined,
    event: unknown,
  ) {
    transition
      .on('start.zoom', function (this: VNode, ...args: unknown[]) {
        gesture(this as AnyNode, args).event(event).start();
      })
      .on('interrupt.zoom end.zoom', function (this: VNode, ...args: unknown[]) {
        gesture(this as AnyNode, args).event(event).end();
      })
      .tween('zoom', function (this: VNode, ...args: unknown[]) {
        const that = this as AnyNode;
        const g = gesture(that, args).event(event);
        const e = extent.apply(that, args);
        const p =
          point == null ? centroid(e) : typeof point === 'function' ? (point.apply(that, args) as [number, number]) : point;
        const w = Math.max(e[1][0] - e[0][0], e[1][1] - e[0][1]);
        const a = that['__zoom'] as ZoomTransform;
        const b = typeof transform === 'function' ? (transform.apply(that, args) as ZoomTransform) : transform;
        const i = interpolate(a.invert(p).concat(w / a.k), b.invert(p).concat(w / b.k));
        return (t: number) => {
          let next: ZoomTransform;
          if (t === 1) next = b;
          else {
            const l = i(t);
            const k = w / l[2];
            next = new ZoomTransform(k, p[0] - l[0] * k, p[1] - l[1] * k);
          }
          g.zoom(null, next);
        };
      } as never);
  }

  function defaultTransform(this: AnyNode) {
    return (this['__zoom'] as ZoomTransform) || zoomIdentity;
  }

  function wheeled(this: AnyNode, event: unknown, ...args: unknown[]) {
    if (!filter.apply(this, [event, ...args])) return;
    const g = gesture(this, args).event(event);
    const t = this['__zoom'] as ZoomTransform;
    const k = Math.max(
      scaleExtent[0],
      Math.min(scaleExtent[1], t.k * Math.pow(2, wheelDelta.apply(this, [event, ...args]) as number)),
    );
    const p = pointer(event);
    if (g.wheel) {
      if (g.mouse![0][0] !== p[0] || g.mouse![0][1] !== p[1]) g.mouse![1] = t.invert((g.mouse![0] = p));
      g.wheel.stop();
    } else if (t.k === k) {
      return;
    } else {
      g.mouse = [p, t.invert(p)];
      interrupt(this);
      g.start();
    }
    noevent(event);
    g.wheel = timeout(() => {
      g.wheel = null;
      g.end();
    }, wheelDelay);
    g.zoom('mouse', constrain(translate(scale(t, k), g.mouse![0], g.mouse![1]), g.extent, translateExtent));
  }

  function mousedowned(this: AnyNode, event: unknown, ...args: unknown[]) {
    if (touchending || !filter.apply(this, [event, ...args])) return;
    const ev = event as {currentTarget?: VNode; clientX?: number; clientY?: number};
    const currentTarget = ev.currentTarget ?? this;
    const g = gesture(this, args, true).event(event);
    const view = viewOf(this);
    const p = pointer(event, currentTarget);
    const x0 = ev.clientX ?? 0;
    const y0 = ev.clientY ?? 0;
    const mousemoved = (e: unknown) => {
      noevent(e);
      if (!g.moved) {
        const me = e as {clientX?: number; clientY?: number};
        const dx = (me.clientX ?? 0) - x0;
        const dy = (me.clientY ?? 0) - y0;
        g.moved = dx * dx + dy * dy > clickDistance2;
      }
      g.event(e).zoom(
        'mouse',
        constrain(
          translate(g.that['__zoom'] as ZoomTransform, (g.mouse![0] = pointer(e, currentTarget)), g.mouse![1]),
          g.extent,
          translateExtent,
        ),
      );
    };
    const mouseupped = (e: unknown) => {
      view.on('mousemove.zoom mouseup.zoom', null);
      noevent(e);
      g.event(e).end();
    };
    view.on('mousemove.zoom', mousemoved as never).on('mouseup.zoom', mouseupped as never);
    nopropagation(event);
    g.mouse = [p, (this['__zoom'] as ZoomTransform).invert(p)];
    interrupt(this);
    g.start();
  }

  function dblclicked(this: AnyNode, event: unknown, ...args: unknown[]) {
    if (!filter.apply(this, [event, ...args])) return;
    const e = event as {changedTouches?: ArrayLike<unknown>; shiftKey?: boolean};
    const t0 = this['__zoom'] as ZoomTransform;
    const p0 = pointer(e.changedTouches ? e.changedTouches[0] : event, this);
    const p1 = t0.invert(p0);
    const k1 = t0.k * (e.shiftKey ? 0.5 : 2);
    const t1 = constrain(translate(scale(t0, k1), p0, p1), extent.apply(this, args), translateExtent);
    noevent(event);
    if (duration > 0) {
      ((select(this).transition() as unknown as Transition).duration(duration) as Transition).call(schedule as never, t1, p0, event);
    } else {
      select(this).call(zoomBehavior.transform as never, t1, p0, event);
    }
  }

  function touchstarted(this: AnyNode, event: unknown, ...args: unknown[]) {
    if (!filter.apply(this, [event, ...args])) return;
    const touches = Array.from(((event as {touches?: ArrayLike<{identifier: unknown}>}).touches ?? []));
    const n = touches.length;
    const g = gesture(this, args, (event as {changedTouches?: ArrayLike<unknown>}).changedTouches?.length === n).event(event);
    nopropagation(event);
    let started = false;
    let last: [number, number] = [0, 0];
    for (const t of touches) {
      const p = pointer(t, this);
      last = p;
      const entry: [[number, number], [number, number], unknown] = [p, (this['__zoom'] as ZoomTransform).invert(p), t.identifier];
      if (!g.touch0) {
        g.touch0 = entry;
        started = true;
        g.taps = 1 + Number(!!touchstarting);
      } else if (!g.touch1 && g.touch0[2] !== entry[2]) {
        g.touch1 = entry;
        g.taps = 0;
      }
    }
    if (touchstarting) {
      touchstarting.stop();
      touchstarting = null;
    }
    if (started) {
      if (g.taps < 2) {
        touchfirst = last;
        touchstarting = timeout(() => {
          touchstarting = null;
        }, touchDelay);
      }
      interrupt(this);
      g.start();
    }
  }

  function touchmoved(this: AnyNode, event: unknown, ...args: unknown[]) {
    if (!this['__zooming']) return;
    const g = gesture(this, args).event(event);
    const touches = Array.from(((event as {changedTouches?: ArrayLike<{identifier: unknown}>}).changedTouches ?? []));
    noevent(event);
    for (const t of touches) {
      const p = pointer(t, this);
      if (g.touch0 && g.touch0[2] === t.identifier) g.touch0[0] = p;
      else if (g.touch1 && g.touch1[2] === t.identifier) g.touch1[0] = p;
    }
    let t = g.that['__zoom'] as ZoomTransform;
    let p: [number, number];
    let l: [number, number];
    if (g.touch1) {
      const p0 = g.touch0![0];
      const l0 = g.touch0![1];
      const p1 = g.touch1[0];
      const l1 = g.touch1[1];
      let dp = (p1[0] - p0[0]) * (p1[0] - p0[0]) + (p1[1] - p0[1]) * (p1[1] - p0[1]);
      let dl = (l1[0] - l0[0]) * (l1[0] - l0[0]) + (l1[1] - l0[1]) * (l1[1] - l0[1]);
      t = scale(t, Math.sqrt(dp / dl));
      p = [(p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2];
      l = [(l0[0] + l1[0]) / 2, (l0[1] + l1[1]) / 2];
    } else if (g.touch0) {
      p = g.touch0[0];
      l = g.touch0[1];
    } else {
      return;
    }
    g.zoom('touch', constrain(translate(t, p, l), g.extent, translateExtent));
  }

  function touchended(this: AnyNode, event: unknown, ...args: unknown[]) {
    if (!this['__zooming']) return;
    const g = gesture(this, args).event(event);
    const touches = Array.from(((event as {changedTouches?: ArrayLike<{identifier: unknown}>}).changedTouches ?? []));
    nopropagation(event);
    if (touchending) touchending.stop();
    touchending = timeout(() => {
      touchending = null;
    }, touchDelay);
    for (const t of touches) {
      if (g.touch0 && g.touch0[2] === t.identifier) delete g.touch0;
      else if (g.touch1 && g.touch1[2] === t.identifier) delete g.touch1;
    }
    if (g.touch1 && !g.touch0) {
      g.touch0 = g.touch1;
      delete g.touch1;
    }
    if (g.touch0) {
      g.touch0[1] = (this['__zoom'] as ZoomTransform).invert(g.touch0[0]);
    } else {
      g.end();
      if (g.taps === 2) {
        const p = pointer(touches[0], this);
        if (touchfirst && Math.hypot((touchfirst as number[])[0] - p[0], (touchfirst as number[])[1] - p[1]) < tapDistance) {
          const dbl = select(this).on('dblclick.zoom');
          if (dbl) (dbl as Fn).apply(this, [event, ...args]);
        }
      }
    }
  }

  /** Host-recognized gestures (`zoom` inputs): wheel-style scaling, panning, or absolute transforms. */
  function hostZoomed(this: AnyNode, raw: unknown) {
    const ev = raw as {k?: number; x?: number; y?: number; dk?: number; dx?: number; dy?: number; cx?: number; cy?: number};
    const args = [select(this).datum(), 0, [this]];
    const t = this['__zoom'] as ZoomTransform;
    const g = gesture(this, args).event(raw);
    const e = extent.apply(this, args);
    let next: ZoomTransform;
    if (typeof ev.k === 'number' && typeof ev.x === 'number' && typeof ev.y === 'number') {
      next = constrain(new ZoomTransform(ev.k, ev.x, ev.y), e, translateExtent);
    } else {
      const kind = ev.dk != null && ev.dk !== 1 ? 'wheel' : 'mousedown';
      if (!select(this).on(`${kind}.zoom`)) return;
      if (!filter.apply(this, [{...ev, type: kind, button: 0}, ...args])) return;
      const c = centroid(e);
      const p: [number, number] = [ev.cx ?? c[0], ev.cy ?? c[1]];
      const scaled = translate(scale(t, t.k * (ev.dk ?? 1)), p, t.invert(p));
      next = constrain(scaled.translate((ev.dx ?? 0) / scaled.k, (ev.dy ?? 0) / scaled.k), e, translateExtent);
    }
    interrupt(this);
    g.start().zoom(null, next).end();
  }

  const zoomBehavior = function (selection: Selection) {
    selection
      .property('__zoom', defaultTransform as never)
      .each(function (this: VNode) {
        setZoom(this, ((this as AnyNode)['__zoom'] as ZoomTransform) || (this.properties.get('__zoom') as ZoomTransform) || zoomIdentity);
        report(this);
        this.listeners.set('__zoom', {type: '__zoom', name: 'behavior', callback: hostZoomed.bind(this as AnyNode) as never});
      })
      .on('wheel.zoom', wheeled as never, {passive: false} as never)
      .on('mousedown.zoom', mousedowned as never)
      .on('dblclick.zoom', dblclicked as never)
      .filter(touchable as never)
      .on('touchstart.zoom', touchstarted as never)
      .on('touchmove.zoom', touchmoved as never)
      .on('touchend.zoom touchcancel.zoom', touchended as never)
      .style('-webkit-tap-highlight-color', 'rgba(0,0,0,0)');
  } as ((selection: Selection) => void) & Record<string, Fn>;

  zoomBehavior['transform'] = function (
    collection: unknown,
    transform: unknown,
    point?: unknown,
    event?: unknown,
  ) {
    const c = collection as Selection | Transition;
    const selection = selectionOf(c);
    selection.property('__zoom', defaultTransform as never);
    selection.each(function (this: VNode) {
      if (!(this as AnyNode)['__zoom']) setZoom(this, (this.properties.get('__zoom') as ZoomTransform) || zoomIdentity);
    });
    if (!isSelection(c)) {
      schedule(c, transform as ZoomTransform, point as never, event);
    } else {
      selection.interrupt().each(function (this: VNode, ...args: unknown[]) {
        gesture(this as AnyNode, args)
          .event(event)
          .start()
          .zoom(null, typeof transform === 'function' ? (transform as Fn).apply(this, args) as ZoomTransform : (transform as ZoomTransform))
          .end();
      });
    }
  };

  zoomBehavior['scaleBy'] = function (selection: unknown, k: unknown, p?: unknown, event?: unknown) {
    zoomBehavior['scaleTo'](
      selection,
      function (this: AnyNode, ...args: unknown[]) {
        const k0 = (this['__zoom'] as ZoomTransform).k;
        const k1 = typeof k === 'function' ? ((k as Fn).apply(this, args) as number) : (k as number);
        return k0 * k1;
      },
      p,
      event,
    );
  };

  zoomBehavior['scaleTo'] = function (selection: unknown, k: unknown, p?: unknown, event?: unknown) {
    zoomBehavior['transform'](
      selection,
      function (this: AnyNode, ...args: unknown[]) {
        const e = extent.apply(this, args);
        const t0 = this['__zoom'] as ZoomTransform;
        const p0 = p == null ? centroid(e) : typeof p === 'function' ? ((p as Fn).apply(this, args) as [number, number]) : (p as [number, number]);
        const p1 = t0.invert(p0);
        const k1 = typeof k === 'function' ? ((k as Fn).apply(this, args) as number) : (k as number);
        return constrain(translate(scale(t0, k1), p0, p1), e, translateExtent);
      },
      p,
      event,
    );
  };

  zoomBehavior['translateBy'] = function (selection: unknown, x: unknown, y: unknown, event?: unknown) {
    zoomBehavior['transform'](
      selection,
      function (this: AnyNode, ...args: unknown[]) {
        return constrain(
          (this['__zoom'] as ZoomTransform).translate(
            typeof x === 'function' ? ((x as Fn).apply(this, args) as number) : (x as number),
            typeof y === 'function' ? ((y as Fn).apply(this, args) as number) : (y as number),
          ),
          extent.apply(this, args),
          translateExtent,
        );
      },
      null,
      event,
    );
  };

  zoomBehavior['translateTo'] = function (selection: unknown, x: unknown, y: unknown, p?: unknown, event?: unknown) {
    zoomBehavior['transform'](
      selection,
      function (this: AnyNode, ...args: unknown[]) {
        const e = extent.apply(this, args);
        const t = this['__zoom'] as ZoomTransform;
        const p0 = p == null ? centroid(e) : typeof p === 'function' ? ((p as Fn).apply(this, args) as [number, number]) : (p as [number, number]);
        return constrain(
          zoomIdentity
            .translate(p0[0], p0[1])
            .scale(t.k)
            .translate(
              typeof x === 'function' ? -((x as Fn).apply(this, args) as number) : -(x as number),
              typeof y === 'function' ? -((y as Fn).apply(this, args) as number) : -(y as number),
            ),
          e,
          translateExtent,
        );
      },
      p,
      event,
    );
  };

  zoomBehavior['wheelDelta'] = function (v?: unknown) {
    if (v === undefined) return wheelDelta;
    wheelDelta = typeof v === 'function' ? (v as Fn) : constant(+(v as number));
    return zoomBehavior;
  };
  zoomBehavior['filter'] = function (v?: unknown) {
    if (v === undefined) return filter;
    filter = typeof v === 'function' ? (v as Fn) : constant(!!v);
    return zoomBehavior;
  };
  zoomBehavior['touchable'] = function (v?: unknown) {
    if (v === undefined) return touchable;
    touchable = typeof v === 'function' ? (v as Fn) : constant(!!v);
    return zoomBehavior;
  };
  zoomBehavior['extent'] = function (v?: unknown) {
    if (v === undefined) return extent;
    if (typeof v === 'function') extent = v as ZoomExtentFn;
    else {
      const e = v as Ext;
      const fixed: Ext = [
        [+e[0][0], +e[0][1]],
        [+e[1][0], +e[1][1]],
      ];
      extent = () => fixed;
    }
    return zoomBehavior;
  };
  zoomBehavior['scaleExtent'] = function (v?: unknown) {
    if (v === undefined) return [scaleExtent[0], scaleExtent[1]];
    const e = v as ArrayLike<number>;
    scaleExtent[0] = +e[0];
    scaleExtent[1] = +e[1];
    return zoomBehavior;
  };
  zoomBehavior['translateExtent'] = function (v?: unknown) {
    if (v === undefined) {
      return [
        [translateExtent[0][0], translateExtent[0][1]],
        [translateExtent[1][0], translateExtent[1][1]],
      ];
    }
    const e = v as Ext;
    translateExtent[0][0] = +e[0][0];
    translateExtent[1][0] = +e[1][0];
    translateExtent[0][1] = +e[0][1];
    translateExtent[1][1] = +e[1][1];
    return zoomBehavior;
  };
  zoomBehavior['constrain'] = function (v?: unknown) {
    if (v === undefined) return constrain;
    constrain = v as Constrain;
    return zoomBehavior;
  };
  zoomBehavior['duration'] = function (v?: unknown) {
    if (v === undefined) return duration;
    duration = +(v as number);
    return zoomBehavior;
  };
  zoomBehavior['interpolate'] = function (v?: unknown) {
    if (v === undefined) return interpolate;
    interpolate = v as typeof interpolate;
    return zoomBehavior;
  };
  zoomBehavior['on'] = function (...args: unknown[]) {
    const value = (listeners.on as Fn).apply(listeners, args);
    return value === listeners ? zoomBehavior : value;
  };
  zoomBehavior['clickDistance'] = function (v?: unknown) {
    if (v === undefined) return Math.sqrt(clickDistance2);
    clickDistance2 = (v = +(v as number)) as number * (v as number);
    return zoomBehavior;
  };
  zoomBehavior['tapDistance'] = function (v?: unknown) {
    if (v === undefined) return tapDistance;
    tapDistance = +(v as number);
    return zoomBehavior;
  };
  return zoomBehavior;
}

// ----------------------------------------------------------------------------- drag

export function drag() {
  let filter: Fn = function (this: unknown, event: unknown) {
    const e = event as {ctrlKey?: boolean; button?: number};
    return !e.ctrlKey && !e.button;
  };
  let container: Fn = function (this: unknown) {
    return (this as VNode).parentNode;
  };
  let subject: Fn = function (this: unknown, event: unknown, d: unknown) {
    const e = event as {x: number; y: number};
    return d == null ? {x: e.x, y: e.y} : d;
  };
  let touchable: Fn = () => false;
  const gestures: Record<string, (type: string, event: unknown, touch?: unknown) => void> = {};
  const listeners = dispatch('start', 'drag', 'end');
  let active = 0;
  let mousedownx = 0;
  let mousedowny = 0;
  let mousemoving = false;
  let touchending: Timer | null = null;
  let clickDistance2 = 0;

  function makeEvent(type: string, props: Record<string, unknown>) {
    const ev = {
      on(this: {_: Dispatch}, ...args: unknown[]) {
        const value = (this._.on as Fn).apply(this._, args);
        return value === this._ ? this : value;
      },
    };
    defineEvent(ev, {type, ...props});
    return ev;
  }

  function beforestart(
    that: VNode,
    cont: unknown,
    event: unknown,
    d: unknown,
    identifier: string,
    touch?: unknown,
  ) {
    const disp = listeners.copy();
    let p = pointer(touch || event, cont);
    const s = subject.call(
      that,
      makeEvent('beforestart', {sourceEvent: event, target: dragBehavior, identifier, active, x: p[0], y: p[1], dx: 0, dy: 0, _: disp}),
      d,
    ) as {x: number; y: number} | null | undefined;
    if (s == null) return undefined;
    const dx = s.x - p[0] || 0;
    const dy = s.y - p[1] || 0;
    const g = function (type: string, ev: unknown, t?: unknown) {
      const p0 = p;
      let n = 0;
      switch (type) {
        case 'start':
          gestures[identifier] = g;
          n = active++;
          break;
        case 'end':
          delete gestures[identifier];
          --active;
          p = pointer(t || ev, cont);
          n = active;
          break;
        case 'drag':
          p = pointer(t || ev, cont);
          n = active;
          break;
        default:
      }
      disp.call(
        type,
        that,
        makeEvent(type, {
          sourceEvent: ev,
          subject: s,
          target: dragBehavior,
          identifier,
          active: n,
          x: p[0] + dx,
          y: p[1] + dy,
          dx: p[0] - p0[0],
          dy: p[1] - p0[1],
          _: disp,
        }),
        d,
      );
    };
    return g;
  }

  function mousedowned(this: VNode, event: unknown, d: unknown) {
    if (touchending || !filter.call(this, event, d)) return;
    const g = beforestart(this, container.call(this, event, d), event, d, 'mouse');
    if (!g) return;
    const view = viewOf(this);
    const ev = event as {clientX?: number; clientY?: number};
    view
      .on('mousemove.drag', ((e: unknown) => {
        noevent(e);
        if (!mousemoving) {
          const me = e as {clientX?: number; clientY?: number};
          const dx = (me.clientX ?? 0) - mousedownx;
          const dy = (me.clientY ?? 0) - mousedowny;
          mousemoving = dx * dx + dy * dy > clickDistance2;
        }
        gestures['mouse']?.('drag', e);
      }) as never)
      .on('mouseup.drag', ((e: unknown) => {
        view.on('mousemove.drag mouseup.drag', null);
        noevent(e);
        gestures['mouse']?.('end', e);
      }) as never);
    nopropagation(event);
    mousemoving = false;
    mousedownx = ev.clientX ?? 0;
    mousedowny = ev.clientY ?? 0;
    g('start', event);
  }

  function touchstarted(this: VNode, event: unknown, d: unknown) {
    if (!filter.call(this, event, d)) return;
    const touches = Array.from((event as {changedTouches?: ArrayLike<{identifier: unknown}>}).changedTouches ?? []);
    const c = container.call(this, event, d);
    for (const t of touches) {
      const g = beforestart(this, c, event, d, String(t.identifier), t);
      if (g) {
        nopropagation(event);
        g('start', event, t);
      }
    }
  }

  function touchmoved(this: VNode, event: unknown) {
    for (const t of Array.from((event as {changedTouches?: ArrayLike<{identifier: unknown}>}).changedTouches ?? [])) {
      const g = gestures[String(t.identifier)];
      if (g) {
        noevent(event);
        g('drag', event, t);
      }
    }
  }

  function touchended(this: VNode, event: unknown) {
    if (touchending) touchending.stop();
    touchending = timeout(() => {
      touchending = null;
    }, 500);
    for (const t of Array.from((event as {changedTouches?: ArrayLike<{identifier: unknown}>}).changedTouches ?? [])) {
      const g = gestures[String(t.identifier)];
      if (g) {
        nopropagation(event);
        g('end', event, t);
      }
    }
  }

  /** Host-recognized drags (`dragstart` / `drag` / `dragend` inputs). */
  function hostDragged(this: VNode, phase: string, raw: unknown, d: unknown) {
    const p = raw as {x?: number; y?: number};
    const ev = {...(raw as object), clientX: p.x ?? 0, clientY: p.y ?? 0, button: 0, type: 'mousedown'};
    if (phase === 'dragstart') {
      if (!select(this).on('mousedown.drag') || !filter.call(this, ev, d)) return;
      const g = beforestart(this, container.call(this, ev, d), ev, d, 'mouse');
      if (g) g('start', ev);
    } else {
      gestures['mouse']?.(phase === 'drag' ? 'drag' : 'end', {...ev, type: phase === 'drag' ? 'mousemove' : 'mouseup'});
    }
  }

  const dragBehavior = function (selection: Selection) {
    selection
      .each(function (this: VNode) {
        reportBehavior(this, {kind: 'drag'});
        for (const phase of ['dragstart', 'drag', 'dragend']) {
          this.listeners.set(`__${phase}`, {
            type: phase,
            name: 'behavior',
            callback: ((raw: unknown, d: unknown) => hostDragged.call(this, phase, raw, d)) as never,
          });
        }
      })
      .on('mousedown.drag', mousedowned as never)
      .filter(touchable as never)
      .on('touchstart.drag', touchstarted as never)
      .on('touchmove.drag', touchmoved as never)
      .on('touchend.drag touchcancel.drag', touchended as never)
      .style('touch-action', 'none')
      .style('-webkit-tap-highlight-color', 'rgba(0,0,0,0)');
  } as ((selection: Selection) => void) & Record<string, Fn>;

  dragBehavior['filter'] = function (v?: unknown) {
    if (v === undefined) return filter;
    filter = typeof v === 'function' ? (v as Fn) : constant(!!v);
    return dragBehavior;
  };
  dragBehavior['container'] = function (v?: unknown) {
    if (v === undefined) return container;
    container = typeof v === 'function' ? (v as Fn) : constant(v);
    return dragBehavior;
  };
  dragBehavior['subject'] = function (v?: unknown) {
    if (v === undefined) return subject;
    subject = typeof v === 'function' ? (v as Fn) : constant(v);
    return dragBehavior;
  };
  dragBehavior['touchable'] = function (v?: unknown) {
    if (v === undefined) return touchable;
    touchable = typeof v === 'function' ? (v as Fn) : constant(!!v);
    return dragBehavior;
  };
  dragBehavior['on'] = function (...args: unknown[]) {
    const value = (listeners.on as Fn).apply(listeners, args);
    return value === listeners ? dragBehavior : value;
  };
  dragBehavior['clickDistance'] = function (v?: unknown) {
    if (v === undefined) return Math.sqrt(clickDistance2);
    const n = +(v as number);
    clickDistance2 = n * n;
    return dragBehavior;
  };
  return dragBehavior;
}

/**
 * `d3.dragDisable(view)`: suppresses native drag-and-drop and text selection during a gesture.
 * The engine has neither, so this records the request on the view's root element.
 */
export function dragDisable(view: unknown): void {
  const root = (view as {document?: {documentElement?: Record<string, unknown>}})?.document?.documentElement;
  if (root) root['__noselect'] = true;
}

/** `d3.dragEnable(view, noclick)`: undoes dragDisable (click suppression has no effect here). */
export function dragEnable(view: unknown, noclick?: boolean): void {
  const root = (view as {document?: {documentElement?: Record<string, unknown>}})?.document?.documentElement;
  if (root) delete root['__noselect'];
  void noclick;
}

// ----------------------------------------------------------------------------- brush

interface BrushDim {
  name: 'x' | 'y' | 'xy';
  handles: Array<{type: string}>;
  input(v: unknown, e: Ext): Ext | null;
  output(xy: Ext | null): unknown;
}

const MODE_DRAG = {name: 'drag'};
const MODE_SPACE = {name: 'space'};
const MODE_HANDLE = {name: 'handle'};
const MODE_CENTER = {name: 'center'};

const brushType = (t: string) => ({type: t});
function number1(e: ArrayLike<unknown>): [number, number] {
  return [+(e[0] as number), +(e[1] as number)];
}
function number2(e: ArrayLike<ArrayLike<unknown>>): Ext {
  return [number1(e[0]), number1(e[1])];
}

const DIM_X: BrushDim = {
  name: 'x',
  handles: ['w', 'e'].map(brushType),
  input: (x, e) => (x == null ? null : [[+(x as number[])[0], e[0][1]], [+(x as number[])[1], e[1][1]]]),
  output: (xy) => xy && [xy[0][0], xy[1][0]],
};
const DIM_Y: BrushDim = {
  name: 'y',
  handles: ['n', 's'].map(brushType),
  input: (y, e) => (y == null ? null : [[e[0][0], +(y as number[])[0]], [e[1][0], +(y as number[])[1]]]),
  output: (xy) => xy && [xy[0][1], xy[1][1]],
};
const DIM_XY: BrushDim = {
  name: 'xy',
  handles: ['n', 'w', 'e', 's', 'nw', 'ne', 'sw', 'se'].map(brushType),
  input: (xy) => (xy == null ? null : number2(xy as Ext)),
  output: (xy) => xy,
};

const CURSORS: Record<string, string> = {
  overlay: 'crosshair',
  selection: 'move',
  n: 'ns-resize',
  e: 'ew-resize',
  s: 'ns-resize',
  w: 'ew-resize',
  nw: 'nwse-resize',
  ne: 'nesw-resize',
  se: 'nwse-resize',
  sw: 'nesw-resize',
};
const FLIP_X: Record<string, string> = {e: 'w', w: 'e', nw: 'ne', ne: 'nw', se: 'sw', sw: 'se'};
const FLIP_Y: Record<string, string> = {n: 's', s: 'n', nw: 'sw', ne: 'se', se: 'ne', sw: 'nw'};
const SIGNS_X: Record<string, number | null> = {overlay: 1, selection: 1, n: null, e: 1, s: null, w: -1, nw: -1, ne: 1, se: 1, sw: -1};
const SIGNS_Y: Record<string, number | null> = {overlay: 1, selection: 1, n: -1, e: null, s: 1, w: null, nw: -1, ne: -1, se: 1, sw: 1};

interface BrushState {
  selection: Ext | null;
  extent: Ext;
  dim: BrushDim;
  emitter?: BrushEmitter;
}

interface BrushEmitter {
  that: AnyNode;
  args: unknown[];
  state: BrushState;
  active: number;
  clean?: boolean;
  starting?: boolean;
  moved?: (e: unknown) => void;
  ended?: (e: unknown) => void;
  beforestart(): BrushEmitter;
  start(event?: unknown, mode?: string): BrushEmitter;
  brush(event?: unknown, mode?: string): BrushEmitter;
  end(event?: unknown, mode?: string): BrushEmitter;
}

function localBrush(node: VNode | null): BrushState | undefined {
  let n = node as AnyNode | null;
  while (n && !n['__brush']) n = n.parentNode as AnyNode | null;
  return n ? (n['__brush'] as BrushState) : undefined;
}

function emptyExtent(e: Ext): boolean {
  return e[0][0] === e[1][0] || e[0][1] === e[1][1];
}

export function brushSelection(node: unknown): unknown {
  const state = (node as AnyNode | null)?.['__brush'] as BrushState | undefined;
  return state ? state.dim.output(state.selection) : null;
}

function createBrush(dim: BrushDim) {
  let extent: Fn = function (this: unknown) {
    return svgRootExtent(this as VNode);
  };
  let filter: Fn = function (this: unknown, event: unknown) {
    const e = event as {ctrlKey?: boolean; button?: number};
    return !e.ctrlKey && !e.button;
  };
  let touchable: Fn = () => false;
  let keys = true;
  const listeners = dispatch('start', 'brush', 'end');
  let handleSize = 6;
  let touchending: Timer | null = null;

  function redraw(this: VNode) {
    const group = select(this);
    const selection = localBrush(this)!.selection;
    if (selection) {
      group
        .selectAll('.selection')
        .style('display', null)
        .attr('x', selection[0][0])
        .attr('y', selection[0][1])
        .attr('width', selection[1][0] - selection[0][0])
        .attr('height', selection[1][1] - selection[0][1]);
      group
        .selectAll('.handle')
        .style('display', null)
        .attr('x', ((d: {type: string}) =>
          d.type[d.type.length - 1] === 'e' ? selection[1][0] - handleSize / 2 : selection[0][0] - handleSize / 2) as never)
        .attr('y', ((d: {type: string}) =>
          d.type[0] === 's' ? selection[1][1] - handleSize / 2 : selection[0][1] - handleSize / 2) as never)
        .attr('width', ((d: {type: string}) =>
          d.type === 'n' || d.type === 's' ? selection[1][0] - selection[0][0] + handleSize : handleSize) as never)
        .attr('height', ((d: {type: string}) =>
          d.type === 'e' || d.type === 'w' ? selection[1][1] - selection[0][1] + handleSize : handleSize) as never);
    } else {
      group
        .selectAll('.selection,.handle')
        .style('display', 'none')
        .attr('x', null)
        .attr('y', null)
        .attr('width', null)
        .attr('height', null);
    }
    reportBehavior(this, {
      kind: 'brush',
      brushAxis: dim.name,
      brushExtent: localBrush(this)!.extent,
      selection: (dim.output(selection) as readonly number[] | null) ?? null,
    });
  }

  function emitter(that: AnyNode, args: unknown[], clean?: boolean): BrushEmitter {
    const emit = (that['__brush'] as BrushState).emitter;
    return emit && (!clean || !emit.clean) ? emit : makeEmitter(that, args, clean);
  }

  function makeEmitter(that: AnyNode, args: unknown[], clean?: boolean): BrushEmitter {
    const state = that['__brush'] as BrushState;
    const em: BrushEmitter = {
      that,
      args,
      state,
      active: 0,
      clean,
      beforestart() {
        if (++em.active === 1) {
          state.emitter = em;
          em.starting = true;
        }
        return em;
      },
      start(event, mode) {
        if (em.starting) {
          em.starting = false;
          send('start', event, mode);
        } else {
          send('brush', event);
        }
        return em;
      },
      brush(event, mode) {
        send('brush', event, mode);
        return em;
      },
      end(event, mode) {
        if (--em.active === 0) {
          delete state.emitter;
          send('end', event, mode);
        }
        return em;
      },
    };
    const send = (type: string, event?: unknown, mode?: string) => {
      const d = select(that).datum();
      const ev = {};
      defineEvent(ev, {type, sourceEvent: event, target: brushBehavior, selection: dim.output(state.selection), mode, _: listeners});
      listeners.call(type, that, ev, d);
    };
    return em;
  }

  function started(this: AnyNode, event: unknown, ...rest: unknown[]) {
    const ev = event as {
      touches?: ArrayLike<unknown>;
      target?: AnyNode;
      metaKey?: boolean;
      altKey?: boolean;
      shiftKey?: boolean;
      changedTouches?: ArrayLike<unknown>;
    };
    if (touchending && !ev.touches) return;
    if (!filter.apply(this, [event, ...rest])) return;
    const that = this;
    let type = ((ev.target?.['__data__'] as {type?: string}) ?? {}).type ?? 'overlay';
    if (keys && ev.metaKey) type = 'overlay';
    let mode = type === 'selection' ? MODE_DRAG : keys && ev.altKey ? MODE_CENTER : MODE_HANDLE;
    let signX = dim === DIM_Y ? null : SIGNS_X[type];
    let signY = dim === DIM_X ? null : SIGNS_Y[type];
    const state = localBrush(that)!;
    const ext = state.extent;
    let selection = state.selection;
    const W = ext[0][0];
    const N = ext[0][1];
    const E = ext[1][0];
    const S = ext[1][1];
    let w0 = 0;
    let w1 = 0;
    let n0 = 0;
    let n1 = 0;
    let e0 = 0;
    let e1 = 0;
    let s0 = 0;
    let s1 = 0;
    let dx = 0;
    let dy = 0;
    let moving = false;
    const shifting = !!(signX && signY && keys && ev.shiftKey);
    let lockX = false;
    let lockY = false;
    type Pt = [number, number] & {point0: [number, number]; identifier?: unknown; cur?: [number, number]};
    const points: Pt[] = Array.from(ev.touches || [event], (t) => {
      const id = (t as {identifier?: unknown}).identifier;
      const p = pointer(t, that) as Pt;
      p.point0 = [p[0], p[1]];
      p.identifier = id;
      return p;
    });

    interrupt(that);
    const emit = emitter(that, [event, ...rest], true).beforestart();

    const group = select(that).attr('pointer-events', 'none');
    const overlay = group.selectAll('.overlay').attr('cursor', CURSORS[type]);

    const move = (e: unknown) => {
      const point = points[0];
      const point0 = point.point0;
      let t: number;
      dx = point[0] - point0[0];
      dy = point[1] - point0[1];
      switch (mode) {
        case MODE_SPACE:
        case MODE_DRAG: {
          if (signX) {
            dx = Math.max(W - w0, Math.min(E - e0, dx));
            w1 = w0 + dx;
            e1 = e0 + dx;
          }
          if (signY) {
            dy = Math.max(N - n0, Math.min(S - s0, dy));
            n1 = n0 + dy;
            s1 = s0 + dy;
          }
          break;
        }
        case MODE_HANDLE: {
          if (points[1]) {
            if (signX) {
              w1 = Math.max(W, Math.min(E, points[0][0]));
              e1 = Math.max(W, Math.min(E, points[1][0]));
              signX = 1;
            }
            if (signY) {
              n1 = Math.max(N, Math.min(S, points[0][1]));
              s1 = Math.max(N, Math.min(S, points[1][1]));
              signY = 1;
            }
          } else {
            if (signX! < 0) {
              dx = Math.max(W - w0, Math.min(E - w0, dx));
              w1 = w0 + dx;
              e1 = e0;
            } else if (signX! > 0) {
              dx = Math.max(W - e0, Math.min(E - e0, dx));
              w1 = w0;
              e1 = e0 + dx;
            }
            if (signY! < 0) {
              dy = Math.max(N - n0, Math.min(S - n0, dy));
              n1 = n0 + dy;
              s1 = s0;
            } else if (signY! > 0) {
              dy = Math.max(N - s0, Math.min(S - s0, dy));
              n1 = n0;
              s1 = s0 + dy;
            }
          }
          break;
        }
        case MODE_CENTER: {
          if (signX) {
            w1 = Math.max(W, Math.min(E, w0 - dx * signX));
            e1 = Math.max(W, Math.min(E, e0 + dx * signX));
          }
          if (signY) {
            n1 = Math.max(N, Math.min(S, n0 - dy * signY));
            s1 = Math.max(N, Math.min(S, s0 + dy * signY));
          }
          break;
        }
        default:
      }
      if (e1 < w1) {
        signX = signX! * -1;
        t = w0;
        w0 = e0;
        e0 = t;
        t = w1;
        w1 = e1;
        e1 = t;
        if (type in FLIP_X) overlay.attr('cursor', CURSORS[(type = FLIP_X[type])]);
      }
      if (s1 < n1) {
        signY = signY! * -1;
        t = n0;
        n0 = s0;
        s0 = t;
        t = n1;
        n1 = s1;
        s1 = t;
        if (type in FLIP_Y) overlay.attr('cursor', CURSORS[(type = FLIP_Y[type])]);
      }
      if (state.selection) selection = state.selection;
      if (lockX) {
        w1 = selection![0][0];
        e1 = selection![1][0];
      }
      if (lockY) {
        n1 = selection![0][1];
        s1 = selection![1][1];
      }
      if (selection![0][0] !== w1 || selection![0][1] !== n1 || selection![1][0] !== e1 || selection![1][1] !== s1) {
        state.selection = [
          [w1, n1],
          [e1, s1],
        ];
        redraw.call(that);
        emit.brush(e, mode.name);
      }
    };

    if (type === 'overlay') {
      if (selection) moving = true;
      const pts = [points[0], points[1] || points[0]];
      state.selection = selection = [
        [
          (w0 = dim === DIM_Y ? W : Math.min(pts[0][0], pts[1][0])),
          (n0 = dim === DIM_X ? N : Math.min(pts[0][1], pts[1][1])),
        ],
        [
          (e0 = dim === DIM_Y ? E : Math.max(pts[0][0], pts[1][0])),
          (s0 = dim === DIM_X ? S : Math.max(pts[0][1], pts[1][1])),
        ],
      ];
      if (points.length > 1) move(event);
    } else {
      w0 = selection![0][0];
      n0 = selection![0][1];
      e0 = selection![1][0];
      s0 = selection![1][1];
    }
    w1 = w0;
    n1 = n0;
    e1 = e0;
    s1 = s0;

    const moved = (e: unknown) => {
      for (const p of Array.from(((e as {changedTouches?: ArrayLike<unknown>}).changedTouches || [e]))) {
        for (const d of points) {
          if (d.identifier === (p as {identifier?: unknown}).identifier) d.cur = pointer(p, that);
        }
      }
      if (shifting && !lockX && !lockY && points.length === 1) {
        const point = points[0];
        if (Math.abs(point.cur![0] - point[0]) > Math.abs(point.cur![1] - point[1])) lockY = true;
        else lockX = true;
      }
      for (const point of points) {
        if (point.cur) {
          point[0] = point.cur[0];
          point[1] = point.cur[1];
        }
      }
      moving = true;
      noevent(e);
      move(e);
    };

    const view = viewOf(that);
    const ended = (e: unknown) => {
      nopropagation(e);
      const te = e as {touches?: ArrayLike<unknown>};
      if (te.touches) {
        if (te.touches.length) return;
        if (touchending) touchending.stop();
        touchending = timeout(() => {
          touchending = null;
        }, 500);
      } else {
        view.on('keydown.brush keyup.brush mousemove.brush mouseup.brush', null);
      }
      group.attr('pointer-events', 'all');
      overlay.attr('cursor', CURSORS['overlay']);
      if (state.selection) selection = state.selection;
      if (emptyExtent(selection!)) {
        state.selection = null;
        redraw.call(that);
      }
      emit.end(e, mode.name);
      void moving;
    };

    const keydowned = (e: unknown) => {
      switch ((e as {keyCode?: number}).keyCode) {
        case 16:
          lockX = lockY = false;
          break;
        case 18:
          if (mode === MODE_HANDLE) {
            if (signX) {
              e0 = e1 - dx * signX;
              w0 = w1 + dx * signX;
            }
            if (signY) {
              s0 = s1 - dy * signY;
              n0 = n1 + dy * signY;
            }
            mode = MODE_CENTER;
            move(e);
          }
          break;
        case 32:
          if (mode === MODE_HANDLE || mode === MODE_CENTER) {
            if (signX! < 0) e0 = e1 - dx;
            else if (signX! > 0) w0 = w1 - dx;
            if (signY! < 0) s0 = s1 - dy;
            else if (signY! > 0) n0 = n1 - dy;
            mode = MODE_SPACE;
            overlay.attr('cursor', CURSORS['selection']);
            move(e);
          }
          break;
        default:
          return;
      }
      noevent(e);
    };

    const keyupped = (e: unknown) => {
      switch ((e as {keyCode?: number}).keyCode) {
        case 16:
          if (lockX || lockY) {
            lockX = lockY = false;
            move(e);
          }
          break;
        case 18:
          if (mode === MODE_CENTER) {
            if (signX! < 0) e0 = e1;
            else if (signX! > 0) w0 = w1;
            if (signY! < 0) s0 = s1;
            else if (signY! > 0) n0 = n1;
            mode = MODE_HANDLE;
            move(e);
          }
          break;
        case 32:
          if (mode === MODE_SPACE) {
            if ((e as {altKey?: boolean}).altKey) {
              if (signX) {
                e0 = e1 - dx * signX;
                w0 = w1 + dx * signX;
              }
              if (signY) {
                s0 = s1 - dy * signY;
                n0 = n1 + dy * signY;
              }
              mode = MODE_CENTER;
            } else {
              if (signX! < 0) e0 = e1;
              else if (signX! > 0) w0 = w1;
              if (signY! < 0) s0 = s1;
              else if (signY! > 0) n0 = n1;
              mode = MODE_HANDLE;
            }
            overlay.attr('cursor', CURSORS[type]);
            move(e);
          }
          break;
        default:
          return;
      }
      noevent(e);
    };

    if (ev.touches) {
      emit.moved = moved;
      emit.ended = ended;
    } else {
      view.on('mousemove.brush', moved as never).on('mouseup.brush', ended as never);
      if (keys) view.on('keydown.brush', keydowned as never).on('keyup.brush', keyupped as never);
    }
    redraw.call(that);
    emit.start(event, mode.name);
  }

  function touchmoved(this: AnyNode, event: unknown, ...rest: unknown[]) {
    emitter(this, [event, ...rest]).moved?.(event);
  }

  function touchended(this: AnyNode, event: unknown, ...rest: unknown[]) {
    emitter(this, [event, ...rest]).ended?.(event);
  }

  function initialize(this: AnyNode, ...args: unknown[]): BrushState {
    const state = (this['__brush'] as BrushState) || {selection: null};
    state.extent = number2(extent.apply(this, args) as Ext);
    state.dim = dim;
    return state;
  }

  /** Host-recognized brushes (`brush` inputs carry the new selection in output form). */
  function hostBrushed(this: AnyNode, raw: unknown) {
    if (!select(this).on('mousedown.brush')) return;
    const state = this['__brush'] as BrushState;
    const sel = dim.input((raw as {selection?: unknown}).selection ?? null, state.extent);
    const emit = emitter(this, [raw], true).beforestart();
    interrupt(this);
    state.selection = sel && emptyExtent(sel) ? null : sel;
    redraw.call(this);
    emit.start(raw, 'drag').brush(raw, 'drag').end(raw, 'drag');
  }

  const brushBehavior = function (group: Selection) {
    const overlay = group
      .property('__brush', initialize as never)
      .each(function (this: VNode) {
        (this as AnyNode)['__brush'] = this.properties.get('__brush');
      })
      .selectAll('.overlay')
      .data([brushType('overlay')]) as Selection;

    overlay
      .enter()
      .append('rect')
      .attr('class', 'overlay')
      .attr('pointer-events', 'all')
      .attr('cursor', CURSORS['overlay'])
      .merge(overlay as never)
      .each(function (this: VNode) {
        const e = localBrush(this)!.extent;
        select(this)
          .attr('x', e[0][0])
          .attr('y', e[0][1])
          .attr('width', e[1][0] - e[0][0])
          .attr('height', e[1][1] - e[0][1]);
      });

    (group
      .selectAll('.selection')
      .data([brushType('selection')]) as Selection)
      .enter()
      .append('rect')
      .attr('class', 'selection')
      .attr('cursor', CURSORS['selection'])
      .attr('fill', '#777')
      .attr('fill-opacity', 0.3)
      .attr('stroke', '#fff')
      .attr('shape-rendering', 'crispEdges');

    const handle = group.selectAll('.handle').data(dim.handles, ((d: {type: string}) => d.type) as never) as Selection;
    handle.exit().remove();
    handle
      .enter()
      .append('rect')
      .attr('class', ((d: {type: string}) => `handle handle--${d.type}`) as never)
      .attr('cursor', ((d: {type: string}) => CURSORS[d.type]) as never);

    group
      .each(redraw as never)
      .each(function (this: VNode) {
        this.listeners.set('__brush', {type: '__brush', name: 'behavior', callback: hostBrushed.bind(this as AnyNode) as never});
      })
      .attr('fill', 'none')
      .attr('pointer-events', 'all')
      .on('mousedown.brush', started as never)
      .filter(touchable as never)
      .on('touchstart.brush', started as never)
      .on('touchmove.brush', touchmoved as never)
      .on('touchend.brush touchcancel.brush', touchended as never)
      .style('touch-action', 'none')
      .style('-webkit-tap-highlight-color', 'rgba(0,0,0,0)');
  } as ((group: Selection) => void) & Record<string, Fn>;

  brushBehavior['move'] = function (group: unknown, selection: unknown, event?: unknown) {
    const g = group as Selection | Transition;
    if ((g as Transition).tween) {
      (g as Transition)
        .on('start.brush', function (this: VNode, ...args: unknown[]) {
          emitter(this as AnyNode, args).beforestart().start(args[0]);
        })
        .on('interrupt.brush end.brush', function (this: VNode, ...args: unknown[]) {
          emitter(this as AnyNode, args).end(args[0]);
        })
        .tween('brush', function (this: VNode, ...args: unknown[]) {
          const that = this as AnyNode;
          const state = that['__brush'] as BrushState;
          const emit = emitter(that, args);
          const selection0 = state.selection;
          const selection1 = dim.input(
            typeof selection === 'function' ? (selection as Fn).apply(this, args) : selection,
            state.extent,
          );
          const i = interpolateValue(selection0, selection1) as (t: number) => Ext;
          const tween = (t: number) => {
            state.selection = t === 1 && selection1 === null ? null : i(t);
            redraw.call(that);
            emit.brush();
          };
          return selection0 !== null && selection1 !== null ? tween : (tween(1), undefined);
        } as never);
    } else {
      (g as Selection).each(function (this: VNode, ...args: unknown[]) {
        const that = this as AnyNode;
        const state = that['__brush'] as BrushState;
        const selection1 = dim.input(
          typeof selection === 'function' ? (selection as Fn).apply(that, args) : selection,
          state.extent,
        );
        const emit = emitter(that, args).beforestart();
        interrupt(that);
        state.selection = selection1 === null ? null : selection1;
        redraw.call(that);
        emit.start(event).brush(event).end(event);
      });
    }
  };
  brushBehavior['clear'] = function (group: unknown, event?: unknown) {
    brushBehavior['move'](group, null, event);
  };
  brushBehavior['extent'] = function (v?: unknown) {
    if (v === undefined) return extent;
    if (typeof v === 'function') extent = v as Fn;
    else {
      const fixed = number2(v as Ext);
      extent = constant(fixed);
    }
    return brushBehavior;
  };
  brushBehavior['filter'] = function (v?: unknown) {
    if (v === undefined) return filter;
    filter = typeof v === 'function' ? (v as Fn) : constant(!!v);
    return brushBehavior;
  };
  brushBehavior['touchable'] = function (v?: unknown) {
    if (v === undefined) return touchable;
    touchable = typeof v === 'function' ? (v as Fn) : constant(!!v);
    return brushBehavior;
  };
  brushBehavior['handleSize'] = function (v?: unknown) {
    if (v === undefined) return handleSize;
    handleSize = +(v as number);
    return brushBehavior;
  };
  brushBehavior['keyModifiers'] = function (v?: unknown) {
    if (v === undefined) return keys;
    keys = !!v;
    return brushBehavior;
  };
  brushBehavior['on'] = function (...args: unknown[]) {
    const value = (listeners.on as Fn).apply(listeners, args);
    return value === listeners ? brushBehavior : value;
  };
  return brushBehavior;
}

export function brush() {
  return createBrush(DIM_XY);
}

export function brushX() {
  return createBrush(DIM_X);
}

export function brushY() {
  return createBrush(DIM_Y);
}
