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
 * The browser globals a chart script may reach for, backed by the virtual document and clock:
 * `document`, `window`, `setTimeout` / `setInterval` / `requestAnimationFrame` (virtual timers),
 * and `performance.now()`. Scripts see these as lexical bindings, never as real globals.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {now, timeout, interval, type Timer} from './transition';
import {VDocument, VNode} from './vdom';

export const ENV_NAMES = [
  'document', 'window', 'self', 'globalThis', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval',
  'requestAnimationFrame', 'cancelAnimationFrame', 'performance', 'getComputedStyle',
] as const;

function computedStyle(node: VNode): Record<string, unknown> {
  const style = node.style as Record<string, unknown>;
  return new Proxy({}, {
    get(_t, key) {
      if (key === 'getPropertyValue') {
        return (k: string) => node.getStyle(k) || node.getAttribute(k) || '';
      }
      if (typeof key !== 'string') return undefined;
      const kebab = key.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());
      return (style[key] as string) || node.getAttribute(kebab) || '';
    },
  });
}

/** Builds the bindings for one render of a document `width` × `height`. */
export function makeEnv(doc: VDocument, width: number, height: number): Record<string, unknown> {
  const timers = new Map<number, Timer>();
  let seq = 0;
  const track = (t: Timer) => {
    timers.set(++seq, t);
    return seq;
  };
  const clear = (id: unknown) => {
    const t = timers.get(Number(id));
    if (t) {
      t.stop();
      timers.delete(Number(id));
    }
  };
  const call = (fn: unknown, args: unknown[]) => {
    if (typeof fn === 'function') fn(...args);
  };
  const getComputedStyle = (node: VNode) => computedStyle(node);
  const document = doc;
  const window: Record<string, unknown> = {
    document,
    innerWidth: width,
    innerHeight: height,
    devicePixelRatio: 1,
    getComputedStyle,
    addEventListener: () => {},
    removeEventListener: () => {},
    matchMedia: () => ({matches: false, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {}}),
  };
  doc.defaultView = window;
  const env: Record<string, unknown> = {
    document,
    window,
    self: window,
    globalThis: window,
    getComputedStyle,
    performance: {now: () => now()},
    setTimeout: (fn: unknown, ms?: number, ...args: unknown[]) => track(timeout(() => call(fn, args), Math.max(0, +(ms ?? 0) || 0))),
    clearTimeout: clear,
    setInterval: (fn: unknown, ms?: number, ...args: unknown[]) => track(interval(() => call(fn, args), Math.max(1, +(ms ?? 0) || 1))),
    clearInterval: clear,
    requestAnimationFrame: (fn: unknown) => track(timeout(() => call(fn, [now()]), 0)),
    cancelAnimationFrame: clear,
  };
  for (const k of ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'requestAnimationFrame', 'cancelAnimationFrame', 'performance']) {
    window[k] = env[k];
  }
  return env;
}
