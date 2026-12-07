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

// In-page anchor scrolling (spa.ts scrollElementIntoContainer): a hash link
// scrolls the region that actually scrolls, such as the docs shell's <main>,
// not the screen root around it. (jsdom has no scrolling, so the elements'
// sizes, positions and scroll methods are stand-ins.)

import {scrollElementIntoContainer} from '../../src/plugins/spa';
import {describeDom} from '../harness';

function sized(el: HTMLElement, scrollHeight: number, clientHeight: number) {
  Object.defineProperty(el, 'scrollHeight', {value: scrollHeight});
  Object.defineProperty(el, 'clientHeight', {value: clientHeight});
}

function at(el: HTMLElement, top: number) {
  el.getBoundingClientRect = () =>
    ({top, left: 0, right: 0, bottom: top, width: 0, height: 0}) as DOMRect;
}

describeDom('scrollElementIntoContainer', () => {
  let saved: {document: any; window: any};
  let dom: any;

  beforeEach(() => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM('<!DOCTYPE html><html><body></body></html>', {
      url: 'https://aether.example/docs.html',
    });
    const g = globalThis as any;
    saved = {document: g.document, window: g.window};
    g.document = dom.window.document;
    g.window = dom.window;
  });

  afterEach(() => {
    const g = globalThis as any;
    g.document = saved.document;
    g.window = saved.window;
    dom.window.close();
  });

  it('scrolls the nearest scrolling ancestor, not the screen root', () => {
    document.body.innerHTML =
      '<div id="ae-root" class="ae-screen">' +
      '<main id="main" style="overflow-y: auto">' +
      '<h2 id="supported-platforms">Supported platforms</h2></main></div>';
    const root = document.getElementById('ae-root') as HTMLElement;
    const main = document.getElementById('main') as HTMLElement;
    const heading = document.getElementById('supported-platforms') as HTMLElement;
    sized(root, 900, 900);
    sized(main, 2400, 840);
    at(main, 60);
    at(heading, 1370);
    const rootScroll = jasmine.createSpy('scrollTo');
    (root as any).scrollTo = rootScroll;
    const mainScroll = jasmine.createSpy('scrollTo');
    (main as any).scrollTo = mainScroll;

    scrollElementIntoContainer(heading, 'auto');

    expect(mainScroll).toHaveBeenCalledWith({top: 1310, behavior: 'auto'});
    expect(rootScroll).not.toHaveBeenCalled();
  });

  it('falls back to scrollIntoView when no ancestor scrolls', () => {
    document.body.innerHTML =
      '<div id="ae-root" class="ae-screen"><h2 id="intro">Intro</h2></div>';
    const root = document.getElementById('ae-root') as HTMLElement;
    const heading = document.getElementById('intro') as HTMLElement;
    sized(root, 900, 900);
    const rootScroll = jasmine.createSpy('scrollTo');
    (root as any).scrollTo = rootScroll;
    const intoView = jasmine.createSpy('scrollIntoView');
    (heading as any).scrollIntoView = intoView;

    scrollElementIntoContainer(heading, 'auto');

    expect(intoView).toHaveBeenCalledWith({behavior: 'auto', block: 'start'});
    expect(rootScroll).not.toHaveBeenCalled();
  });

  it('scrolls a scroll container itself to its top', () => {
    document.body.innerHTML = '<div id="ae-root" class="ae-screen"></div>';
    const root = document.getElementById('ae-root') as HTMLElement;
    const rootScroll = jasmine.createSpy('scrollTo');
    (root as any).scrollTo = rootScroll;

    scrollElementIntoContainer(root, 'auto');

    expect(rootScroll).toHaveBeenCalledWith({top: 0, behavior: 'auto'});
  });
});
