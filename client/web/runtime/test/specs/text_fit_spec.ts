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

// The text_fit chunk (src/plugins/text_fit.ts): start / middle / word cuts,
// custom indicators and auto-size from the SSR's `ae-fit` spec. jsdom does no
// layout, so the measurement is a stand-in: a line holds `200 / (0.5 * font
// size)` characters (20 at 20px), an image counting as one.

import {describeDom} from '../harness';
import {
  editFitContent,
  FitMeasure,
  fitElement,
  parseFitSpec,
  setFitIndicator,
  setTextFitMeasure,
} from '../../src/plugins/text_fit';

describe('text_fit: the ae-fit spec', () => {
  it('keeps only well-formed fields', () => {
    expect(parseFitSpec('{"t":"middle","l":2,"a":[10,20,1],"c":[18,14]}')).toEqual({
      t: 'middle',
      l: 2,
      a: [10, 20, 1],
      c: [18, 14],
    });
    expect(parseFitSpec('{"t":"sideways","l":0,"a":[10,-1,1],"c":[]}')).toEqual({});
    expect(parseFitSpec('not json')).toBeNull();
    expect(parseFitSpec(null)).toBeNull();
  });
});

describeDom('text_fit: fitting text', () => {
  let dom: any;
  let doc: Document;
  let saved: FitMeasure;

  const capacity = (el: HTMLElement) => {
    const size = parseFloat(el.style.fontSize) || 20;
    return Math.floor(200 / (0.5 * size));
  };
  const units = (el: HTMLElement) =>
    (el.textContent ?? '').length + el.querySelectorAll('img').length;

  beforeEach(() => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM('<!DOCTYPE html><html><body></body></html>');
    doc = dom.window.document;
    saved = setTextFitMeasure({
      lines: (el) => Math.max(1, Math.ceil(units(el) / capacity(el))),
      overflowsX: (el) => units(el) > capacity(el),
      overflows: (el) => units(el) > capacity(el),
    });
  });

  afterEach(() => {
    setTextFitMeasure(saved);
    dom.window.close();
  });

  function make(html: string): HTMLElement {
    doc.body.innerHTML = html;
    return doc.body.firstElementChild as HTMLElement;
  }

  it('cuts at the end with a custom indicator whose actions stay live', () => {
    const el = make(
      '<p ae-fit=\'{"t":"end","l":1}\'>The quick brown fox jumps over the lazy dog' +
        '<template ae-fit-i>…<span ae-click="a_more" role="button">more</span></template></p>',
    );
    fitElement(el);
    expect(el.textContent).toBe('The quick brown…more');
    expect(el.querySelector('template')).toBeNull();
    expect(el.querySelector('[ae-click="a_more"]')?.textContent).toBe('more');
    // Refitting starts from the server-rendered text.
    fitElement(el);
    expect(el.textContent).toBe('The quick brown…more');
  });

  it('keeps both ends for a middle cut and the end for a start cut', () => {
    const middle = make('<p ae-fit=\'{"t":"middle","l":1}\'>abcdefghijklmnopqrstuvwxyz0123456789</p>');
    fitElement(middle);
    expect(middle.textContent).toBe('abcdefghij…123456789');

    const start = make('<p ae-fit=\'{"t":"start","l":1}\'>abcdefghijklmnopqrstuvwxyz0123456789</p>');
    fitElement(start);
    expect(start.textContent).toBe('…rstuvwxyz0123456789');
  });

  it('backs a word cut off to a word boundary', () => {
    const el = make('<p ae-fit=\'{"t":"word","l":1}\'>hello wonderful world again</p>');
    fitElement(el);
    expect(el.textContent).toBe('hello wonderful…');
  });

  it('keeps run elements and attachments of the kept text', () => {
    const el = make(
      '<p ae-fit=\'{"t":"end","l":1}\'>Go <img src="/b.png" alt="">' +
        '<a ae-click="a_tap" role="button">tap target</a> then a long tail of words</p>',
    );
    fitElement(el);
    expect(el.querySelector('img')).not.toBeNull();
    expect(el.querySelector('[ae-click="a_tap"]')?.textContent).toBe('tap target');
    expect(el.textContent).toBe('Go tap target then…');
  });

  it('re-renders a bound indicator and keeps run binding edits across cuts', () => {
    const el = make(
      '<p ae-fit=\'{"t":"end","l":1}\'><span data-ae-run="1">The</span> quick brown fox ' +
        'jumps over the lazy dog<template ae-fit-i ae-runs="[]">\u2026</template></p>',
    );
    expect(editFitContent(el, () => {})).toBeFalse();
    fitElement(el);
    expect(el.textContent).toBe('The quick brown fox…');
    let shipped: string | null = null;
    expect(
      setFitIndicator(el, (frag, runs) => {
        shipped = runs;
        frag.replaceChildren(doc.createTextNode(' more'));
      }),
    ).toBeTrue();
    expect(shipped as string | null).toBe('[]');
    expect(
      editFitContent(el, (root) => {
        for (const child of Array.from(root.childNodes)) {
          if ((child as Element).getAttribute?.('data-ae-run') === '1') {
            (child as HTMLElement).style.color = 'red';
          }
        }
      }),
    ).toBeTrue();
    fitElement(el);
    // The longer indicator leaves room for less of the text.
    expect(el.textContent).toBe('The quick brown more');
    expect((el.querySelector('[data-ae-run="1"]') as HTMLElement).style.color).toBe('red');
  });

  it('leaves text that fits alone', () => {
    const el = make('<p ae-fit=\'{"t":"middle","l":1}\'>short</p>');
    fitElement(el);
    expect(el.textContent).toBe('short');
  });

  it('picks the largest auto-size that fits, then cuts if none does', () => {
    // 30 characters fit one line at 13px (30 per line) but not 14px (28).
    const el = make('<p ae-fit=\'{"l":1,"a":[10,20,1]}\'>abcdefghijklmnopqrstuvwxyz0123</p>');
    fitElement(el);
    expect(el.style.fontSize).toBe('13px');
    expect(el.textContent).toBe('abcdefghijklmnopqrstuvwxyz0123');

    const preset = make('<p ae-fit=\'{"l":1,"c":[12,18,16]}\'>abcdefghijklmnopqrstuvwxyz</p>');
    fitElement(preset);
    expect(preset.style.fontSize).toBe('12px');

    const cut = make(
      '<p ae-fit=\'{"t":"end","l":1,"a":[18,20,1]}\'>abcdefghijklmnopqrstuvwxyz0123</p>',
    );
    fitElement(cut);
    expect(cut.style.fontSize).toBe('18px');
    expect(cut.textContent).toBe('abcdefghijklmnopqrstu…');
  });
});
