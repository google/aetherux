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

/** Core `d3-dispatch` and `d3-selection` pointer coordinate helpers. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {VNode} from './vdom';

type Fn = (this: unknown, ...args: unknown[]) => unknown;

interface Handler {
  name: string;
  value: Fn;
}

export class Dispatch {
  /** @internal */
  readonly _: Record<string, Handler[]>;

  constructor(handlers: Record<string, Handler[]>) {
    this._ = handlers;
  }

  on(typename: string): Fn | undefined;
  on(typename: string, callback: Fn | null): this;
  on(typename: string, callback?: Fn | null): Fn | undefined | this {
    const _ = this._;
    const T = parseTypenames(`${typename}`, _);
    if (arguments.length < 2) {
      for (const t of T) {
        if (t.type) {
          const found = getHandler(_[t.type], t.name);
          if (found) return found;
        }
      }
      return undefined;
    }
    if (callback != null && typeof callback !== 'function') {
      throw new Error(`invalid callback: ${callback}`);
    }
    for (const t of T) {
      if (t.type) _[t.type] = setHandler(_[t.type], t.name, callback ?? null);
      else if (callback == null) {
        for (const k of Object.keys(_)) _[k] = setHandler(_[k], t.name, null);
      }
    }
    return this;
  }

  copy(): Dispatch {
    const copy: Record<string, Handler[]> = {};
    for (const k of Object.keys(this._)) copy[k] = this._[k].slice();
    return new Dispatch(copy);
  }

  call(type: string, that?: unknown, ...args: unknown[]): void {
    if (!Object.prototype.hasOwnProperty.call(this._, type)) {
      throw new Error(`unknown type: ${type}`);
    }
    const t = this._[type];
    for (let i = 0, n = t.length; i < n; ++i) t[i].value.apply(that, args);
  }

  apply(type: string, that?: unknown, args?: ArrayLike<unknown>): void {
    if (!Object.prototype.hasOwnProperty.call(this._, type)) {
      throw new Error(`unknown type: ${type}`);
    }
    const t = this._[type];
    for (let i = 0, n = t.length; i < n; ++i) {
      t[i].value.apply(that, Array.from(args ?? []));
    }
  }
}

function parseTypenames(typenames: string, types: Record<string, Handler[]>) {
  return typenames
    .trim()
    .split(/^|\s+/)
    .map((t) => {
      let name = '';
      const i = t.indexOf('.');
      if (i >= 0) {
        name = t.slice(i + 1);
        t = t.slice(0, i);
      }
      if (t && !Object.prototype.hasOwnProperty.call(types, t)) {
        throw new Error(`unknown type: ${t}`);
      }
      return {type: t, name};
    });
}

function getHandler(type: Handler[], name: string): Fn | undefined {
  for (const h of type) if (h.name === name) return h.value;
  return undefined;
}

function setHandler(
  type: Handler[],
  name: string,
  callback: Fn | null,
): Handler[] {
  for (let i = 0, n = type.length; i < n; ++i) {
    if (type[i].name === name) {
      type = type.slice(0, i).concat(type.slice(i + 1));
      break;
    }
  }
  if (callback != null) type.push({name, value: callback});
  return type;
}

export function dispatch(...types: string[]): Dispatch {
  const _: Record<string, Handler[]> = {};
  for (const raw of types) {
    const t = `${raw}`;
    if (!t || t in _ || /[\s.]/.test(t)) throw new Error(`illegal type: ${t}`);
    _[t] = [];
  }
  return new Dispatch(_);
}
dispatch.prototype = Dispatch.prototype;

export type Dispatcher = Dispatch;

interface PointerEventLike {
  sourceEvent?: unknown;
  currentTarget?: unknown;
  clientX?: number;
  clientY?: number;
  pageX?: number;
  pageY?: number;
  x?: number;
  y?: number;
  touches?: ArrayLike<unknown>;
  target?: unknown;
}

function sourceEventOf(event: unknown): PointerEventLike {
  let e = event as PointerEventLike;
  let s: unknown;
  while ((s = e?.sourceEvent)) e = s as PointerEventLike;
  return e;
}

export function pointer(event: unknown, node?: unknown): [number, number] {
  const e = sourceEventOf(event);
  if (node === undefined) node = e.currentTarget;
  const cx = e.clientX ?? e.x ?? 0;
  const cy = e.clientY ?? e.y ?? 0;
  if (node instanceof VNode) {
    const m = node.getScreenCTM().inverse();
    return [m.a * cx + m.c * cy + m.e, m.b * cx + m.d * cy + m.f];
  }
  if (
    node &&
    typeof (node as {getBoundingClientRect?: unknown}).getBoundingClientRect ===
      'function'
  ) {
    const n = node as {
      getBoundingClientRect(): {left: number; top: number};
      clientLeft?: number;
      clientTop?: number;
    };
    const rect = n.getBoundingClientRect();
    return [
      cx - rect.left - (n.clientLeft ?? 0),
      cy - rect.top - (n.clientTop ?? 0),
    ];
  }
  return [e.pageX ?? cx, e.pageY ?? cy];
}

export function pointers(
  events: unknown,
  target?: unknown,
): Array<[number, number]> {
  let list: ArrayLike<unknown> | Iterable<unknown> =
    events as ArrayLike<unknown>;
  if (events && (events as PointerEventLike).target) {
    const e = sourceEventOf(events);
    if (target === undefined) target = e.currentTarget;
    list = (e.touches as ArrayLike<unknown>) || [e];
  }
  return Array.from(list as ArrayLike<unknown>, (ev) => pointer(ev, target));
}
