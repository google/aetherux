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

// Dynamic attributed strings (src/attributed.ts) against
// tools/testing/testdata/attributed_run_vectors.json -- the corpus
// aether_common::attributed (core, Android, iOS) and the SSR's attributed_html
// walk too. Also: the runtime re-renders a bound element, and command runs
// dispatch their command-table keys.

import {
  attributedFragment,
  layoutAttributed,
  layoutAttributedValue,
  MAX_RUNS_PER_NODE,
} from '../../src/attributed';
import {
  BootedPage,
  bootGoldenPage,
  describeDom,
  readTestdataJson,
} from '../harness';

interface AttributedCase {
  name: string;
  input: unknown;
  expected: {text: string; runs: Array<Record<string, unknown>>};
  warnings?: number;
  html?: string;
}

const vectors = readTestdataJson<{cases: AttributedCase[]}>(
  'attributed_run_vectors.json',
);

/** `runs` as plain JSON objects, so `toEqual` compares them like serde values. */
function asJson(v: unknown): unknown {
  return JSON.parse(JSON.stringify(v));
}

describe('attributed string vectors (shared with the core and the SSR)', () => {
  it('carries the corpus', () => {
    expect(vectors.cases.length).toBeGreaterThanOrEqual(30);
    expect(
      vectors.cases.filter((c) => c.html !== undefined).length,
    ).toBeGreaterThanOrEqual(8);
  });

  for (const c of vectors.cases) {
    it(`lays out ${c.name}`, () => {
      const got = layoutAttributed(c.input);
      expect(got.text).toBe(c.expected.text);
      expect(asJson(got.runs)).toEqual(asJson(c.expected.runs));
      if (c.warnings !== undefined)
        expect(got.warnings.length).toBe(c.warnings);
    });
  }
});

describeDom('attributed string markup (shared with the SSR)', () => {
  const {JSDOM} = require('jsdom');
  const doc: Document = new JSDOM('<!doctype html><body></body>').window
    .document;
  for (const c of vectors.cases) {
    if (c.html === undefined) continue;
    it(`renders ${c.name} as the SSR does`, () => {
      const want = doc.createElement('div');
      want.innerHTML = c.html!;
      const got = doc.createElement('div');
      got.appendChild(attributedFragment(layoutAttributed(c.input), doc));
      expect(got.isEqualNode(want) ? '' : got.innerHTML).toBe(
        got.isEqualNode(want) ? '' : want.innerHTML,
      );
    });
  }
});

describe('attributed values as bindings deliver them', () => {
  it('reads an object, JSON text, a number and plain text', () => {
    expect(
      layoutAttributedValue({t: 'ab', r: [{s: 1, weight: 700}]}).runs.length,
    ).toBe(1);
    expect(
      layoutAttributedValue('{"t":"ab","r":[{"s":1,"weight":700}]}').text,
    ).toBe('ab');
    expect(layoutAttributedValue(42).text).toBe('42');
    expect(layoutAttributedValue('hello').text).toBe('hello');
    expect(layoutAttributedValue(null).text).toBe('');
    const bad = layoutAttributedValue('{not json');
    expect(bad.text).toBe('{not json');
    expect(bad.warnings.length).toBe(1);
  });

  it('caps the run list', () => {
    const r = Array.from({length: MAX_RUNS_PER_NODE + 5}, (_, i) => ({
      s: i % 3,
      l: 1,
      weight: 700,
    }));
    const got = layoutAttributed({t: 'abc', r});
    expect(got.warnings.length).toBe(1);
    expect(asJson(got.runs)).toEqual([{s: 0, l: 3, weight: 700}]);
  });

  it('replaces lone surrogates, which a Rust string cannot hold', () => {
    expect(layoutAttributed('a\uD800b').text).toBe('a\uFFFDb');
  });
});

describeDom('a bound attributed element', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  function boot(): BootedPage {
    return bootGoldenPage('blank/index', {
      plugins: ['rich_text'],
      beforeBoot(window: any) {
        const doc = window.document;
        const stateEl = doc.getElementById('__AE_STATE__');
        const state = JSON.parse(stateEl.textContent || '{}');
        state.msg = {
          t: 'Hi @sam',
          r: [{s: 3, l: 4, weight: 700, cmd: ['log', 'open_sam']}],
        };
        stateEl.textContent = JSON.stringify(state);
        window.__ae_expr_manifest = {
          e_msg: (s: Record<string, unknown>) => s.msg,
        };
        doc
          .getElementById('ae-root')
          .insertAdjacentHTML(
            'beforeend',
            '<!--ae-attr:p:msg:attributed:e_msg-->' +
              '<span id="p" ae-attributed="e_msg">Hi <span style="font-weight: 700" role="link" ' +
              'tabindex="0" ae-cmdref="[&quot;log&quot;,&quot;open_sam&quot;]">@sam</span></span>',
          );
      },
    });
  }

  it('re-renders its children when the value changes', async () => {
    page = boot();
    expect(page.errors).toEqual([]);
    page.Aether.state.msg = {t: 'Bye <b>', r: [{s: 0, l: 3, italic: true}]};
    await page.settle();
    expect(page.document.getElementById('p').innerHTML).toBe(
      '<span style="font-style: italic">Bye</span> &lt;b&gt;',
    );
    page.Aether.state.msg = 'plain';
    await page.settle();
    expect(page.document.getElementById('p').innerHTML).toBe('plain');
  });

  it('renders at boot what the server left partial', () => {
    page = bootGoldenPage('blank/index', {
      plugins: ['rich_text'],
      beforeBoot(window: any) {
        const doc = window.document;
        window.__ae_expr_manifest = {
          e_calc: () => ({t: 'ab', r: [{s: 0, l: 1, weight: 700}]}),
        };
        doc
          .getElementById('ae-root')
          .insertAdjacentHTML(
            'beforeend',
            '<span id="q" ae-attributed="e_calc" ae-attributed-partial>ab</span>',
          );
      },
    });
    const el = page.document.getElementById('q');
    expect(el.innerHTML).toBe('<span style="font-weight: 700">a</span>b');
    expect(el.hasAttribute('ae-attributed-partial')).toBeFalse();
  });

  it('dispatches a command run on click and on Enter', () => {
    page = boot();
    const calls: unknown[] = [];
    page.window.Aether.runCommandsRef = (keys: unknown) => calls.push(keys);
    const run = page.document.querySelector('[ae-cmdref]') as HTMLElement;
    run.click();
    run.dispatchEvent(
      new page.window.KeyboardEvent('keydown', {key: 'Enter', bubbles: true}),
    );
    expect(calls).toEqual([
      ['log', 'open_sam'],
      ['log', 'open_sam'],
    ]);
  });
});

const ROWS = 'rows:list';

describeDom('attributed text in list rows', () => {
  let page: BootedPage;
  afterEach(() => page?.close());

  it('renders appended rows and re-renders rows when their item changes', async () => {
    page = bootGoldenPage('blank/index', {
      plugins: ['rich_text'],
      beforeBoot(window: any) {
        const doc = window.document;
        const stateEl = doc.getElementById('__AE_STATE__');
        const state = JSON.parse(stateEl.textContent || '{}');
        state.rows = [{msg: {t: 'a', r: [{s: 0, l: 1, weight: 700}]}}];
        stateEl.textContent = JSON.stringify(state);
        window.__ae_expr_manifest = {
          e_row_msg: (_s: unknown, p: any) => p?.item?.msg,
        };
        doc
          .getElementById('ae-root')
          .insertAdjacentHTML(
            'beforeend',
            `<template id="ae-tpl:${ROWS}" ae-as="item">` +
              '<!--ae-attr:row_txt:item.msg:attributed:e_row_msg-->' +
              '<p ae-attributed="e_row_msg">x</p></template>' +
              `<!--ae-r:${ROWS}--><p ae-item="0" ae-attributed="e_row_msg">` +
              `<span style="font-weight: 700">a</span></p><!--/ae-r:${ROWS}-->`,
          );
      },
    });
    expect(page.errors).toEqual([]);
    page.Aether.state.rows = [
      {msg: {t: 'a', r: [{s: 0, l: 1, italic: true}]}},
      {msg: {t: 'b', r: [{s: 0, l: 1, mono: true}]}},
    ];
    await page.settle();
    const rows = Array.from(
      page.document.querySelectorAll('[ae-item]'),
    ) as HTMLElement[];
    expect(rows.map((r) => r.innerHTML)).toEqual([
      '<span style="font-style: italic">a</span>',
      '<span style="font-family: monospace">b</span>',
    ]);
  });
});
