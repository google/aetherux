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

  it('horizontal-only swipe axis ignores vertical scroll drags and dispatches horizontal swipes', () => {
    const row = dom.window.document.createElement('div');
    row.setAttribute(AE.ATTR_GESTURE, '{"ax":"x"}');
    row.setAttribute(AE.ATTR_DRAG_END, 'on_row_swipe');
    dom.window.document.body.appendChild(row);
    const dispatchRow = (type: string, x: number, y: number) => {
      const e = new dom.window.Event(type, {bubbles: true, cancelable: true});
      Object.assign(e, {pointerId: 7, clientX: x, clientY: y});
      row.dispatchEvent(e);
    };

    // Vertical drag yields to enclosing vertical scroll view, does NOT preventDefault
    // touchmove (so mobile scrolling stays native), and does not fire onDragEnd.
    dispatchRow('pointerdown', 100, 200);
    const vertTouchMove = new dom.window.Event('touchmove', {
      bubbles: true,
      cancelable: true,
    });
    row.dispatchEvent(vertTouchMove);
    expect(vertTouchMove.defaultPrevented).toBe(false);
    dispatchRow('pointermove', 102, 180);
    dispatchRow('pointermove', 104, 100);
    dispatchRow('pointerup', 104, 100);
    expect(runs).toEqual([]);

    // Horizontal left swipe locks onto 'x', suppresses touchmove scrolling once locked,
    // and preserves 'left' even if the pointer drifts vertically before release.
    dispatchRow('pointerdown', 200, 100);
    dispatchRow('pointermove', 160, 102);
    const horizTouchMove = new dom.window.Event('touchmove', {
      bubbles: true,
      cancelable: true,
    });
    row.dispatchEvent(horizTouchMove);
    expect(horizTouchMove.defaultPrevented).toBe(true);
    dispatchRow('pointermove', 100, 250);
    dispatchRow('pointerup', 100, 250);
    expect(runs.length).toBe(1);
    expect(runs[0].expr).toBe('on_row_swipe');
    expect(runs[0].event.direction).toBe('left');
    expect(runs[0].event.dy).toBe(0);
  });
});
