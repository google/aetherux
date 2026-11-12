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

// DOM tier: `<Suspense>` pending state (src/suspense.ts, README §7 rule 4d).
// A SUSPENSE's streamed content swaps in at once unless it holds a client-side
// suspension source (an unloaded lazy view, an `<McpApp>` frame); then the
// FALLBACK stays up, the content mounts hidden beside it (so its sources
// load), and it replaces the FALLBACK once every source settled -- without
// moving the content (a moved frame would reload).

import {
  ATTR_SUSPENSE_CONTENT,
  isInPendingSuspense,
  mountSuspenseContent,
  settleSuspense,
  suspendSuspense,
} from '../../src/suspense';
import {describeDom} from '../harness';

describeDom('suspense pending state', () => {
  let saved: Record<string, any>;
  let dom: any;
  let frames: Array<() => void>;

  function runFrames(): void {
    const queued = frames.splice(0);
    for (const cb of queued) cb();
  }

  beforeEach(() => {
    // eslint-disable-next-line @typescript-eslint/no-require-imports
    const {JSDOM} = require('jsdom');
    dom = new JSDOM('<!DOCTYPE html><html><body></body></html>');
    frames = [];
    const g = globalThis as any;
    saved = {
      document: g.document,
      requestAnimationFrame: g.requestAnimationFrame,
    };
    g.document = dom.window.document;
    g.requestAnimationFrame = (cb: () => void) => {
      frames.push(cb);
      return frames.length;
    };
  });

  afterEach(() => {
    const g = globalThis as any;
    g.document = saved['document'];
    g.requestAnimationFrame = saved['requestAnimationFrame'];
    dom.window.close();
  });

  /** A slot holding the FALLBACK, in a body, and the content to stream in. */
  function slotAnd(contentHtml: string): {
    slot: Element;
    content: DocumentFragment;
  } {
    const doc = dom.window.document;
    doc.body.innerHTML =
      '<main><div id="ae_suspense_slot_s1" class="ae-suspense-streamed">' +
      '<p class="fb">Waiting</p></div></main>';
    const tpl = doc.createElement('template');
    tpl.innerHTML = contentHtml;
    return {
      slot: doc.getElementById('ae_suspense_slot_s1'),
      content: tpl.content,
    };
  }

  it('swaps content with no suspension source in at once', () => {
    const {slot, content} = slotAnd('<p class="real">Ready</p>');
    expect(
      mountSuspenseContent(slot, content, 'ae_suspense_slot_s1'),
    ).toBeFalse();
    const doc = dom.window.document;
    expect(doc.querySelector('.fb')).toBeNull();
    expect(doc.querySelector('main > .real')?.textContent).toBe('Ready');
  });

  it('keeps the FALLBACK up until every source settles, then reveals in place', () => {
    const {slot, content} = slotAnd(
      '<div ae-lazy="/a" class="lv"></div><iframe data-ae-mcp-app="m"></iframe>',
    );
    expect(
      mountSuspenseContent(slot, content, 'ae_suspense_slot_s1'),
    ).toBeTrue();
    const doc = dom.window.document;
    const wrapper = doc.querySelector(
      `[${ATTR_SUSPENSE_CONTENT}]`,
    ) as HTMLElement;
    expect(wrapper.getAttribute(ATTR_SUSPENSE_CONTENT)).toBe(
      'ae_suspense_slot_s1',
    );
    expect(wrapper.style.visibility).toBe('hidden');
    expect(wrapper.style.position).toBe('absolute');
    expect(wrapper.hasAttribute('inert')).toBeTrue();
    const lv = doc.querySelector('.lv') as Element;
    const frame = doc.querySelector('iframe') as Element;
    expect(isInPendingSuspense(lv)).toBeTrue();

    // The content initialises: both sources register before the first frame.
    suspendSuspense(lv, 'lv:1');
    suspendSuspense(frame, 'mcp:1');
    runFrames();
    expect(doc.querySelector('.fb')?.textContent).toBe('Waiting');

    settleSuspense('lv:1');
    runFrames();
    expect(doc.querySelector('.fb')).not.toBeNull();

    settleSuspense('mcp:1');
    runFrames();
    expect(doc.querySelector('.fb')).toBeNull();
    // Nothing moved: the same frame element, now shown.
    expect(doc.querySelector('iframe')).toBe(frame);
    expect(wrapper.style.display).toBe('contents');
    expect(wrapper.hasAttribute('inert')).toBeFalse();
    expect(wrapper.hasAttribute('aria-hidden')).toBeFalse();
    // Revealed: a later load (a new `src`) suspends nothing.
    expect(isInPendingSuspense(lv)).toBeFalse();
    suspendSuspense(lv, 'lv:2');
    runFrames();
    expect(doc.querySelector('.fb')).toBeNull();
  });

  it('reveals on the first frame when no source registered', () => {
    const {slot, content} = slotAnd('<div ae-lazy="/a"></div>');
    mountSuspenseContent(slot, content, 'ae_suspense_slot_s1');
    const doc = dom.window.document;
    expect(doc.querySelector('.fb')).not.toBeNull();
    runFrames();
    expect(doc.querySelector('.fb')).toBeNull();
  });

  it('ignores sources outside pending content and unknown settles', () => {
    const doc = dom.window.document;
    doc.body.innerHTML = '<div ae-lazy="/a" class="lv"></div>';
    const lv = doc.querySelector('.lv') as Element;
    expect(isInPendingSuspense(lv)).toBeFalse();
    suspendSuspense(lv, 'lv:9');
    settleSuspense('lv:9');
    settleSuspense('never-registered');
    runFrames();
    expect(doc.querySelector('.lv')).toBe(lv);
  });
});
