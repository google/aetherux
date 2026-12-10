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

// Pinch / rotate end events (STATE_SEMANTICS.md §31.4): lifting one of two
// fingers ends nothing; when the last pointer lifts the value settles and
// `onPinchEnd` then `onRotateEnd` run once each, with the last two-finger
// focal point.

import {AE} from '../../src/constants';
import {setupGestureListeners} from '../../src/plugins/gestures';

describe('pinch / rotate end events', () => {
  const GLOBALS = ['window', 'document'];
  let dom: any;
  let saved: Record<string, unknown>;
  let el: HTMLElement;
  let runs: Array<{expr: string; event: any}>;

  beforeEach(() => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!DOCTYPE html><html><body><div id="photo" ${AE.ATTR_GESTURE}='{"sk":"zoom","ms":[1,4],"tb":3}' ` +
        `${AE.ATTR_PINCH_END}="pinched" ${AE.ATTR_ROTATE_END}="rotated"></div></body></html>`,
    );
    const g = globalThis as any;
    saved = {};
    for (const k of GLOBALS) saved[k] = g[k];
    g.window = dom.window;
    g.document = dom.window.document;
    dom.window.Aether = {state: {zoom: 2}};
    runs = [];
    setupGestureListeners(((expr: string, _el: unknown, event: unknown) => {
      runs.push({expr, event});
      return true;
    }) as any);
    el = dom.window.document.getElementById('photo');
  });

  afterEach(() => {
    const g = globalThis as any;
    for (const k of GLOBALS) g[k] = saved[k];
    dom.window.close();
  });

  const pointer = (type: string, id: number, x: number, y: number) => {
    const e = new dom.window.Event(type, {bubbles: true, cancelable: true});
    Object.assign(e, {pointerId: id, clientX: x, clientY: y});
    el.dispatchEvent(e);
  };

  it('fires both ends once, pinch then rotate, when the last pointer lifts', () => {
    pointer('pointerdown', 1, 0, 0);
    pointer('pointerdown', 2, 100, 0);
    pointer('pointermove', 2, 200, 0);
    expect(dom.window.Aether.state.zoom).toBe(4);

    pointer('pointerup', 2, 200, 0);
    expect(runs).toEqual([]);
    pointer('pointermove', 1, 50, 50);
    expect(dom.window.Aether.state.zoom).toBe(4);

    pointer('pointerup', 1, 50, 50);
    expect(runs.map((r) => r.expr)).toEqual(['pinched', 'rotated']);
    expect(runs.map((r) => r.event.type)).toEqual(['onPinchEnd', 'onRotateEnd']);
    for (const r of runs) {
      expect(r.event.scale).toBe(4);
      expect(r.event.rotation).toBe(0);
      expect(r.event.focalX).toBe(100);
      expect(r.event.focalY).toBe(0);
    }
  });

  it('settles past the limit only when the last pointer lifts', () => {
    pointer('pointerdown', 1, 0, 0);
    pointer('pointerdown', 2, 100, 0);
    pointer('pointermove', 2, 30, 0);
    const under = dom.window.Aether.state.zoom;
    expect(under).toBeLessThan(1);
    pointer('pointercancel', 1, 0, 0);
    expect(dom.window.Aether.state.zoom).toBe(under);
    expect(runs).toEqual([]);
    pointer('pointerup', 2, 30, 0);
    expect(dom.window.Aether.state.zoom).toBe(1);
    expect(runs.map((r) => r.event.type)).toEqual(['onPinchEnd', 'onRotateEnd']);
    expect(runs[0].event.scale).toBe(1);
  });

  it('a lone pointer is not a pinch', () => {
    pointer('pointerdown', 1, 0, 0);
    pointer('pointermove', 1, 40, 0);
    pointer('pointerup', 1, 40, 0);
    expect(runs).toEqual([]);
  });
});
