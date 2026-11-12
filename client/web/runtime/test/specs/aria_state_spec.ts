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
});
