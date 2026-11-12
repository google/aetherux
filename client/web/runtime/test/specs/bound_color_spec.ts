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

// List rows apply their colour and run bindings when the state they read changes.

import {BootedPage, bootGoldenPage, describeDom} from '../harness';

const RANGE_ID = 'rows:list';

/** The SSR markup of a list whose rows bind a colour and a run colour to state. */
function listHtml(): string {
  const row = (i: number, title: string) =>
    `<p ae-item="${i}" style="color: #111111"><span data-ae-run="0" ` +
    `style="color: #222222">${title}</span></p>`;
  return (
    `<template id="ae-tpl:${RANGE_ID}" ae-as="item">` +
    `<!--ae-attr:row_txt:tint:style.color:e_row_tint-->` +
    `<!--ae-attr:row_txt:accent:run.0.color:e_row_accent-->` +
    `<p style="color: #111111"><span data-ae-run="0" style="color: #222222">x</span></p>` +
    `</template>` +
    `<!--ae-r:${RANGE_ID}-->${row(0, 'a')}${row(1, 'b')}<!--/ae-r:${RANGE_ID}-->`
  );
}

describeDom('list row colour and run bindings', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  it('re-apply to every row when the state outside the item changes', async () => {
    page = bootGoldenPage('blank/index', {
      plugins: ['rich_text'],
      beforeBoot(window: any) {
        const doc = window.document;
        const stateEl = doc.getElementById('__AE_STATE__');
        const state = JSON.parse(stateEl.textContent || '{}');
        state.rows = [{title: 'a'}, {title: 'b'}];
        state.tint = '#111111';
        state.accent = '#222222';
        stateEl.textContent = JSON.stringify(state);
        window.__ae_expr_manifest = {
          e_row_tint: (s: Record<string, unknown>) => s.tint,
          e_row_accent: (s: Record<string, unknown>) => s.accent,
        };
        doc
          .getElementById('ae-root')
          .insertAdjacentHTML('beforeend', listHtml());
      },
    });
    expect(page.errors).toEqual([]);
    page.Aether.state.tint = '#00ff00';
    page.Aether.state.accent = '#0000ff';
    await page.settle();
    const rows = Array.from(
      page.document.querySelectorAll('[ae-item]'),
    ) as HTMLElement[];
    expect(rows.length).toBe(2);
    for (const row of rows) {
      expect(row.style.color).toBe('rgb(0, 255, 0)');
      const run = row.querySelector('[data-ae-run="0"]') as HTMLElement;
      expect(run.style.color).toBe('rgb(0, 0, 255)');
    }
  });
});
