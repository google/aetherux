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

// Bound ARIA states (a chip's `aria-pressed` / `aria-selected`). The SSR's
// manifest expression for them already yields "true" / "false" (or "mixed"),
// so the kernel writes it as is. A pressed toggle is also the style switch's
// `selected` flag, so a pressable chip with atomic style classes swaps to its
// selected case.

import {
  ATTR_STYLE_SWITCH,
  refreshStyleSwitch,
  STYLE_FLAG_ATTRIBUTE,
} from '../../src/style_switch';
import { bootGoldenPage, describeDom, BootedPage } from '../harness';

describeDom('bound ARIA states on a booted page', () => {
  let page: BootedPage | undefined;

  afterEach(() => {
    page?.close();
    page = undefined;
  });

  /** Boots the scaffolded home route with `markup` appended to its root. */
  function boot(markup: string): BootedPage {
    return bootGoldenPage('blank/index', {
      beforeBoot(window: any) {
        const root = window.document.getElementById('ae-root');
        root.insertAdjacentHTML('beforeend', markup);
      },
    });
  }

  it('treats aria-pressed="true" as the selected style flag', () => {
    // The style switch is a lazy plugin the blank page does not preload, so
    // its module is driven directly on an element of a booted document.
    page = boot('');
    const { document } = page;
    const cases = JSON.stringify({
      s: 'ae-chip',
      c: { 'ae-chip|': 'x_base', 'ae-chip|selected': 'x_base x_sel' },
      k: 'ae-chip|',
    });
    const chip = document.createElement('button');
    chip.setAttribute(ATTR_STYLE_SWITCH, cases);
    chip.className = 'x_base';
    document.body.appendChild(chip);

    expect(STYLE_FLAG_ATTRIBUTE.test('aria-pressed')).toBe(true);
    chip.setAttribute('aria-pressed', 'true');
    refreshStyleSwitch(chip);
    expect(chip.classList.contains('x_sel')).toBe(true);

    chip.setAttribute('aria-pressed', 'false');
    refreshStyleSwitch(chip);
    expect(chip.classList.contains('x_sel')).toBe(false);
    expect(chip.classList.contains('x_base')).toBe(true);
  });

  // The `style_switch` chunk loads lazily on clean-URL pages, so a binding can
  // change before it arrives. `loadStyleSwitch` stands in for its arrival.
  const CASES = JSON.stringify({
    s: 'chip',
    c: {'chip|': 'x_base', 'chip|disabled': 'x_off', 'chip on|': 'x_on'},
    k: 'chip|',
  }).replace(/"/g, '&quot;');

  it('replays a flag that changed before the style chunk arrived', async () => {
    page = boot(
      '<!--ae-attr:late_flag:off:disabled:--><!--ae-attr:late_aria:off:aria-disabled:-->' +
        `<button id="late_flag" class="x_base" ae-sw="${CASES}"></button>` +
        `<div id="late_aria" class="x_base" ae-sw="${CASES}"></div>`,
    );
    const {Aether, document} = page;
    Aether.state.off = true;
    await page.settle();
    const flag = document.getElementById('late_flag')!;
    const aria = document.getElementById('late_aria')!;
    expect(flag.disabled).toBe(true);
    expect(flag.className).toBe('x_base');

    page.loadPlugin('style_switch');
    await page.settle();
    expect(flag.className).toBe('x_off');
    expect(aria.className).toBe('x_off');

    Aether.state.off = false;
    await page.settle();
    expect(flag.className).toBe('x_base');
    expect(aria.className).toBe('x_base');
    expect(page.errors).toEqual([]);
  });

  it('replays row bindings that changed before the style chunk arrived', async () => {
    const rows = [
      {id: 1, off: true, cls: '', on: false},
      {id: 2, off: false, cls: 'on', on: false},
      {id: 3, off: false, cls: '', on: true},
      {id: 4, off: false, cls: '', on: false},
    ];
    const row =
      '<div class="row"><!--ae-attr::rows:disabled:e_off-->' +
      `<button class="b x_base" ae-sw="${CASES}"></button>` +
      '<!--ae-attr::rows:class:e_cls:-->' +
      `<div class="c x_base" ae-sw="${CASES}"></div>` +
      '<!--ae-attr::rows:class=on:e_on-->' +
      `<div class="n x_base" ae-sw="${CASES}"></div></div>`;
    page = bootGoldenPage('blank/index', {
      beforeBoot(window: any) {
        const doc = window.document;
        const stateEl = doc.getElementById('__AE_STATE__');
        const state = JSON.parse(stateEl.textContent || '{}');
        state.rows = [];
        stateEl.textContent = JSON.stringify(state);
        window.__ae_expr_manifest = {
          ...window.__ae_expr_manifest,
          e_off: (_s: unknown, p: any) => p?.row?.off,
          e_cls: (_s: unknown, p: any) => p?.row?.cls,
          e_on: (_s: unknown, p: any) => p?.row?.on,
        };
        doc
          .getElementById('ae-root')
          .insertAdjacentHTML(
            'beforeend',
            '<div id="list"><template id="ae-tpl:rows" ae-as="row" ae-key="row.id">' +
              `${row}</template><!--ae-r:rows--><!--/ae-r:rows--></div>`,
          );
      },
    });
    const {Aether, document} = page;
    Aether.state.rows = rows;
    await page.settle();
    const picked = (cls: string) =>
      Array.from(document.querySelectorAll(`#list .${cls}`)).map((el: any) =>
        Array.from(el.classList)
          .filter((c: any) => c.startsWith('x_'))
          .join(' '),
      );
    expect(picked('b')).toEqual(['x_base', 'x_base', 'x_base', 'x_base']);

    page.loadPlugin('style_switch');
    await page.settle();
    expect(picked('b')).toEqual(['x_off', 'x_base', 'x_base', 'x_base']);
    expect(picked('c')).toEqual(['x_base', 'x_on', 'x_base', 'x_base']);
    expect(picked('n')).toEqual(['x_base', 'x_base', 'x_on', 'x_base']);

    Aether.state.rows = rows.map((r) => ({...r, off: !r.off, cls: '', on: false}));
    await page.settle();
    expect(picked('b')).toEqual(['x_base', 'x_off', 'x_off', 'x_off']);
    expect(picked('c')).toEqual(['x_base', 'x_base', 'x_base', 'x_base']);
    expect(picked('n')).toEqual(['x_base', 'x_base', 'x_base', 'x_base']);
    expect(page.errors).toEqual([]);
  });
});
