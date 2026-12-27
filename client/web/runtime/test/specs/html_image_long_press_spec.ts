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

import {AE} from '../../src/constants';
import {
  attachImageLongPressListeners,
  initIframePlugin,
  isSafeImageLongPressUrl,
} from '../../src/plugins/iframe';

describe('<Html onImageLongPress>', () => {
  const GLOBALS = ['window', 'document', 'MutationObserver'];
  let dom: any;
  let saved: Record<string, unknown>;
  let runs: Array<{expr: string; el: unknown; event: any}>;

  beforeEach(() => {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!DOCTYPE html><html><body>` +
        `<iframe id="mail_body" ${AE.ATTR_IMAGE_LONG_PRESS}="a_imglp1"></iframe>` +
        `</body></html>`,
    );
    const g = globalThis as any;
    saved = {};
    for (const k of GLOBALS) saved[k] = g[k];
    g.window = dom.window;
    g.document = dom.window.document;
    g.MutationObserver = dom.window.MutationObserver;
    runs = [];
    dom.window.Aether = {
      executeAction: (expr: string, el: unknown, event: unknown) => {
        runs.push({expr, el, event});
        return true;
      },
    };
  });

  afterEach(() => {
    const g = globalThis as any;
    for (const k of GLOBALS) {
      if (saved[k] === undefined) delete g[k];
      else g[k] = saved[k];
    }
    dom.window.close();
  });

  it('validates allowed image URL schemes', () => {
    expect(isSafeImageLongPressUrl('/api/gmail/attachment?id=42')).toBe(true);
    expect(isSafeImageLongPressUrl('https://cdn.example/img.png')).toBe(true);
    expect(isSafeImageLongPressUrl('data:image/png;base64,AAAA')).toBe(true);
    expect(isSafeImageLongPressUrl('blob:https://app.example/123')).toBe(true);
    expect(isSafeImageLongPressUrl('javascript:alert(1)')).toBe(false);
    expect(isSafeImageLongPressUrl('file:///etc/passwd')).toBe(false);
    expect(isSafeImageLongPressUrl('data:text/html,<h1>x</h1>')).toBe(false);
    expect(isSafeImageLongPressUrl('')).toBe(false);
  });

  it('dispatches src and alt on contextmenu for <img> and ignores non-images', () => {
    const iframe = dom.window.document.getElementById(
      'mail_body',
    ) as HTMLIFrameElement;
    const childDoc = iframe.contentDocument!;
    childDoc.body.innerHTML =
      '<p id="txt">Body</p><img id="pic" src="/api/gmail/attachment?id=42" alt="Invoice" />';

    initIframePlugin(dom.window.document);
    attachImageLongPressListeners(iframe);

    const pEvt = new dom.window.Event('contextmenu', {
      bubbles: true,
      cancelable: true,
    });
    childDoc.getElementById('txt')!.dispatchEvent(pEvt);
    expect(runs).toEqual([]);
    expect(pEvt.defaultPrevented).toBe(false);

    const imgEvt = new dom.window.Event('contextmenu', {
      bubbles: true,
      cancelable: true,
    });
    childDoc.getElementById('pic')!.dispatchEvent(imgEvt);
    expect(imgEvt.defaultPrevented).toBe(true);
    expect(runs.length).toBe(1);
    expect(runs[0].expr).toBe('a_imglp1');
    expect(runs[0].el).toBe(iframe);
    expect(runs[0].event).toEqual({
      src: '/api/gmail/attachment?id=42',
      alt: 'Invoice',
    });
  });

  it('blocks unsafe image URLs and fails closed on inaccessible cross-origin frames', () => {
    const iframe = dom.window.document.getElementById(
      'mail_body',
    ) as HTMLIFrameElement;
    const childDoc = iframe.contentDocument!;
    childDoc.body.innerHTML =
      '<img id="evil" src="javascript:alert(1)" alt="bad" />';
    attachImageLongPressListeners(iframe);

    const evt = new dom.window.Event('contextmenu', {
      bubbles: true,
      cancelable: true,
    });
    childDoc.getElementById('evil')!.dispatchEvent(evt);
    expect(runs).toEqual([]);
    expect(evt.defaultPrevented).toBe(false);

    const crossOriginFrame = dom.window.document.createElement(
      'iframe',
    ) as HTMLIFrameElement;
    crossOriginFrame.setAttribute(AE.ATTR_IMAGE_LONG_PRESS, 'a_imglp2');
    Object.defineProperty(crossOriginFrame, 'contentDocument', {
      get() {
        throw new Error('SecurityError: cross-origin frame');
      },
    });
    expect(() => attachImageLongPressListeners(crossOriginFrame)).not.toThrow();
  });

  it('fires on single-finger touch hold, cancels on move, and deduplicates synthetic contextmenu', () => {
    jasmine.clock().install();
    try {
      const iframe = dom.window.document.getElementById(
        'mail_body',
      ) as HTMLIFrameElement;
      const childDoc = iframe.contentDocument!;
      childDoc.body.innerHTML =
        '<img id="pic" src="https://cdn.example/photo.png" alt="Photo" />';
      attachImageLongPressListeners(iframe);
      const img = childDoc.getElementById('pic')!;

      const makeTouch = (type: string, x: number, y: number) => {
        const ev = new dom.window.Event(type, {bubbles: true, cancelable: true});
        Object.defineProperty(ev, 'touches', {
          value: type === 'touchend' ? [] : [{clientX: x, clientY: y}],
        });
        return ev;
      };

      // Move beyond slop cancels the long-press timer.
      img.dispatchEvent(makeTouch('touchstart', 10, 10));
      img.dispatchEvent(makeTouch('touchmove', 40, 10));
      jasmine.clock().tick(600);
      expect(runs).toEqual([]);

      // Stationary 500ms hold fires once, and immediate synthetic contextmenu does not double-fire.
      img.dispatchEvent(makeTouch('touchstart', 10, 10));
      jasmine.clock().tick(500);
      expect(runs.length).toBe(1);
      expect(runs[0].event).toEqual({
        src: 'https://cdn.example/photo.png',
        alt: 'Photo',
      });

      const dupMenu = new dom.window.Event('contextmenu', {
        bubbles: true,
        cancelable: true,
      });
      img.dispatchEvent(dupMenu);
      expect(dupMenu.defaultPrevented).toBe(true);
      expect(runs.length).toBe(1);
    } finally {
      jasmine.clock().uninstall();
    }
  });

  it('auto-mounts dynamically inserted iframes and allows consecutive desktop right-clicks', async () => {
    initIframePlugin(dom.window.document);

    const dynamicFrame = dom.window.document.createElement(
      'iframe',
    ) as HTMLIFrameElement;
    dynamicFrame.setAttribute(AE.ATTR_IMAGE_LONG_PRESS, 'a_dyn1');
    dom.window.document.body.appendChild(dynamicFrame);

    // Flush MutationObserver microtasks and mount promises.
    await Promise.resolve();
    await Promise.resolve();

    const childDoc = dynamicFrame.contentDocument!;
    childDoc.body.innerHTML =
      '<img id="a" src="/a.png" alt="A" /><img id="b" src="/b.png" alt="B" />';
    dynamicFrame.dispatchEvent(new dom.window.Event('load'));

    childDoc
      .getElementById('a')!
      .dispatchEvent(
        new dom.window.Event('contextmenu', {bubbles: true, cancelable: true}),
      );
    childDoc
      .getElementById('b')!
      .dispatchEvent(
        new dom.window.Event('contextmenu', {bubbles: true, cancelable: true}),
      );

    expect(runs.length).toBe(2);
    expect(runs[0].event).toEqual({src: '/a.png', alt: 'A'});
    expect(runs[1].event).toEqual({src: '/b.png', alt: 'B'});
  });
});
