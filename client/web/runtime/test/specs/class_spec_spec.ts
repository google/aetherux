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

// The `class` spec: a node's `class_expr` is a list added to what the element
// already carries, and taken back when the value changes. The classes an
// element gets from the layout, from animations and from the frozen
// background registry are not the expression's to remove.

import { bootGoldenPage, describeDom, BootedPage } from '../harness';

describeDom('the class spec on a booted page', () => {
  let page: BootedPage | undefined;

  afterEach(() => {
    page?.close();
    page = undefined;
  });

  /**
   * Boots the scaffolded home route with `markup` appended to its root, before
   * any script runs -- so `Aether.boot()` walks the injected `ae-attr` comment
   * exactly as it would one the server emitted.
   */
  function boot(markup: string): BootedPage {
    return bootGoldenPage('blank/index', {
      beforeBoot(window: any) {
        const root = window.document.getElementById('ae-root');
        root.insertAdjacentHTML('beforeend', markup);
      },
    });
  }

  /** Registers `id` in the page's own expression manifest. */
  function manifest(p: BootedPage, id: string, fn: (state: any) => string): void {
    p.window.__ae_expr_manifest[id] = fn;
  }

  it('adds the new list and removes only the one it put on', async () => {
    // The server painted `theme-light` and says so in the fifth field, so
    // that is what the first update is allowed to take back. `ae-col` and
    // `card` are the element's own, and must survive.
    page = boot(
      '<!--ae-attr:spec_card:mode:class:e_mode:theme-light-->' +
        '<div id="spec_card" class="ae-col card theme-light"></div>',
    );
    const { Aether, document } = page;
    manifest(page, 'e_mode', (state: any) => 'theme-' + String(state?.mode ?? 'light'));

    Aether.state.mode = 'dark';
    await page.settle();

    const el = document.getElementById('spec_card')!;
    expect(el.classList.contains('theme-dark')).toBe(true);
    expect(el.classList.contains('theme-light')).toBe(false);
    expect(el.classList.contains('ae-col')).toBe(true);
    expect(el.classList.contains('card')).toBe(true);
    expect(page.errors).toEqual([]);
  });

  it('never removes a class it shares with a static selector', async () => {
    // The expression evaluates to `card`, which was already on the element,
    // so the server added nothing and the seed is empty. Changing the value
    // must not take `card` off: the expression did not put it there.
    page = boot(
      '<!--ae-attr:spec_shared:mode:class:e_shared:-->' +
        '<div id="spec_shared" class="card"></div>',
    );
    const { Aether, document } = page;
    manifest(page, 'e_shared', (state: any) =>
      state?.mode === 'dark' ? 'shadowed' : 'card',
    );

    Aether.state.mode = 'dark';
    await page.settle();

    const el = document.getElementById('spec_shared')!;
    expect(el.classList.contains('card')).toBe(true);
    expect(el.classList.contains('shadowed')).toBe(true);
    expect(page.errors).toEqual([]);
  });

  it('toggles one named class for a `class=NAME` spec', async () => {
    page = boot(
      '<!--ae-attr:spec_named:on:class=active:-->' +
        '<div id="spec_named" class="row"></div>',
    );
    const { Aether, document } = page;

    Aether.state.on = true;
    await page.settle();
    const el = document.getElementById('spec_named')!;
    expect(el.classList.contains('active')).toBe(true);
    expect(el.classList.contains('row')).toBe(true);

    Aether.state.on = false;
    await page.settle();
    expect(el.classList.contains('active')).toBe(false);
    expect(el.classList.contains('row')).toBe(true);
    expect(page.errors).toEqual([]);
  });
});
