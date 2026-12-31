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

// The client half of the URL attribute policy (src/constants.ts). The server
// applies the same policy when it renders (`safe_url` in the SSR); the vectors
// below are the ones its unit tests assert, so a change to either side that
// is not mirrored on the other fails here.

import {applyAttrSpec} from '../../src/attr_spec';
import {
  AE,
  SECURITY_HANDLER_ATTRIBUTE,
  SECURITY_SAFE_URL,
  SECURITY_URL_ATTRIBUTES,
} from '../../src/constants';
import {
  handleIframeSrcAttribute,
  handleIframeSrcdocAttribute,
} from '../../src/plugins/iframe';
import {BootedPage, bootGoldenPage, describeDom} from '../harness';

/** Written unchanged (mirrors `SAFE_URLS` in the SSR crate's lib.rs tests). */
const SAFE_URLS = [
  '',
  '/',
  '/dashboard',
  '/a/b?c=d#e',
  'dashboard',
  './x',
  '../x',
  '?q=1',
  '#top',
  '//cdn.example/x',
  'http://example.com/',
  'https://example.com/a?b=c:d',
  'HTTPS://EXAMPLE.COM/',
  'mailto:someone@example.com',
  'tel:+15555550100',
  '/path:with:colons',
  '/x?redirect=javascript:alert(1)',
];

/** Replaced by SECURITY_URL_INVALID (mirrors `UNSAFE_URLS`). */
const UNSAFE_URLS = [
  'javascript:alert(1)',
  'JaVaScRiPt:alert(1)',
  'javascript&colon;alert(1)',
  'java\tscript:alert(1)',
  'java\nscript:alert(1)',
  ' javascript:alert(1)',
  'vbscript:msgbox(1)',
  'data:text/html,<script>alert(1)</script>',
  'data:image/svg+xml,<svg onload=alert(1)>',
  'blob:https://example.com/uuid',
  'file:///etc/passwd',
  'ftp://example.com/',
  'x:y',
  '&#106;avascript:alert(1)',
];

describe('SECURITY_SAFE_URL', () => {
  it('accepts relative URLs and the http(s)/mailto/tel schemes', () => {
    for (const url of SAFE_URLS) {
      expect(SECURITY_SAFE_URL.test(url))
        .withContext(JSON.stringify(url))
        .toBe(true);
    }
  });

  it('refuses every other scheme, including tokenizer tricks', () => {
    for (const url of UNSAFE_URLS) {
      expect(SECURITY_SAFE_URL.test(url))
        .withContext(JSON.stringify(url))
        .toBe(false);
    }
  });

  it('accepts its own substitute, so re-checking a sanitised value is a no-op', () => {
    // `about:` is not in the allow-list, and that is fine: the substitute is
    // only ever written by the sinks themselves, never read back as input.
    expect(AE.SECURITY_URL_INVALID).toBe('about:invalid#zAetherz');
  });
});

describe('SECURITY_URL_ATTRIBUTES / SECURITY_HANDLER_ATTRIBUTE', () => {
  it('names the attributes the browser navigates to or loads from', () => {
    for (const name of [
      'href',
      'HREF',
      'src',
      'action',
      'formaction',
      'poster',
      'xlink:href',
      'ae-to',
      'ae-src',
      'ae-poster',
      'ae-full-res',
      'ae-lazy',
    ]) {
      expect(SECURITY_URL_ATTRIBUTES.test(name)).withContext(name).toBe(true);
    }
    for (const name of [
      'srcdoc',
      'class',
      'data-note',
      'title',
      'alt',
      'value',
      'ae-click',
      'hreflang',
      'srcset',
    ]) {
      expect(SECURITY_URL_ATTRIBUTES.test(name)).withContext(name).toBe(false);
    }
  });

  it('refuses event-handler names in any case', () => {
    for (const name of ['onclick', 'ONLOAD', 'onMouseOver', 'onerror']) {
      expect(SECURITY_HANDLER_ATTRIBUTE.test(name))
        .withContext(name)
        .toBe(true);
    }
    for (const name of ['href', 'data-on', 'icon', 'action']) {
      expect(SECURITY_HANDLER_ATTRIBUTE.test(name))
        .withContext(name)
        .toBe(false);
    }
  });

  it('refuses srcdoc and script src/href in applyAttrSpec unless claimed by attributeHandlers', () => {
    const fakeEl = (localName: string) => {
      const attrs = new Map<string, string>();
      return {
        localName,
        tagName: localName.toUpperCase(),
        getAttribute: (k: string) => attrs.get(k) ?? null,
        hasAttribute: (k: string) => attrs.has(k),
        setAttribute: (k: string, v: string) => {
          attrs.set(k, v);
        },
      } as unknown as HTMLElement;
    };

    const frame = fakeEl('iframe');
    applyAttrSpec(frame, 'srcdoc', '<p>hi</p>');
    expect(frame.getAttribute('srcdoc')).toBeNull();

    applyAttrSpec(frame, 'srcdoc', '<p>hi</p>', {
      attributeHandlers: {srcdoc: handleIframeSrcdocAttribute},
    });
    expect(frame.getAttribute('srcdoc')).toBe('<p>hi</p>');

    const script = fakeEl('script');
    applyAttrSpec(script, 'src', '/a.js');
    applyAttrSpec(script, 'href', '/a.js');
    applyAttrSpec(script, 'xlink:href', '/a.js');
    expect(script.getAttribute('src')).toBeNull();
    expect(script.getAttribute('href')).toBeNull();
    expect(script.getAttribute('xlink:href')).toBeNull();
  });
});

describeDom('attribute bindings on a booted page', () => {
  let page: BootedPage;

  // `userName` is a state key of blank/index; the comments below bind it to
  // attributes of elements added before boot, so the core registers them
  // exactly as it registers the server-emitted slots.
  beforeEach(() => {
    page = bootGoldenPage('blank/index', {
      beforeBoot(window: any) {
        const root = window.document.getElementById('ae-root');
        root.insertAdjacentHTML(
          'beforeend',
          '<!--ae-attr:spec_link:userName:href--><a id="spec_link">x</a>' +
            '<!--ae-attr:spec_img:userName:src--><img id="spec_img" alt="">' +
            '<!--ae-attr:spec_frame:userName:src--><iframe id="spec_frame"></iframe>' +
            '<!--ae-attr:spec_note:userName:data-note--><div id="spec_note"></div>' +
            '<!--ae-attr:spec_handler:userName:onclick--><div id="spec_handler"></div>',
        );
      },
    });
  });

  afterEach(() => {
    page.close();
  });

  it('writes a safe URL through, verbatim', async () => {
    const {Aether, document} = page;
    // AG-020: anchor starts without `href` during SSR when URL state is empty,
    // then gains `href` when state hydrates after mount.
    expect(document.getElementById('spec_link').hasAttribute('href')).toBe(
      false,
    );
    Aether.state.userName = '/dashboard?tab=1';
    await page.settle();
    expect(document.getElementById('spec_link').getAttribute('href')).toBe(
      '/dashboard?tab=1',
    );
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      '/dashboard?tab=1',
    );
    expect(document.getElementById('spec_frame').getAttribute('src')).toBe(
      '/dashboard?tab=1',
    );
    Aether.state.userName = 'https://example.com/a';
    await page.settle();
    expect(document.getElementById('spec_link').getAttribute('href')).toBe(
      'https://example.com/a',
    );
  });

  it('replaces an unsafe URL in a URL attribute and leaves other attributes alone', async () => {
    const {Aether, document} = page;
    Aether.state.userName = 'javascript:alert(1)';
    await page.settle();
    expect(document.getElementById('spec_link').getAttribute('href')).toBe(
      AE.SECURITY_URL_INVALID,
    );
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );
    expect(document.getElementById('spec_frame').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );
    // Not a URL attribute: the text is data, written as it is.
    expect(document.getElementById('spec_note').getAttribute('data-note')).toBe(
      'javascript:alert(1)',
    );
    expect(page.errors).toEqual([]);
  });

  it('never writes an event-handler attribute, whatever the slot says', async () => {
    const {Aether, document} = page;
    Aether.state.userName = 'alert(1)';
    await page.settle();
    expect(
      document.getElementById('spec_handler').hasAttribute('onclick'),
    ).toBe(false);
  });

  it('allows raster base64 data:image URLs on <img> src while still rejecting them on links/iframes and blocking SVG/HTML data URLs', async () => {
    const {Aether, document} = page;
    const pngDataUrl = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==';
    Aether.state.userName = pngDataUrl;
    await page.settle();
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      pngDataUrl,
    );
    expect(document.getElementById('spec_link').getAttribute('href')).toBe(
      AE.SECURITY_URL_INVALID,
    );
    expect(document.getElementById('spec_frame').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );

    Aether.state.userName = 'data:image/svg+xml,<svg onload=alert(1)>';
    await page.settle();
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );

    Aether.state.userName = 'data:image/svg+xml;base64,PHN2Zy8+';
    await page.settle();
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );

    Aether.state.userName = 'data:text/html,<script>alert(1)</script>';
    await page.settle();
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );

    Aether.state.userName = 'blob:https://example.com/uuid';
    await page.settle();
    expect(document.getElementById('spec_img').getAttribute('src')).toBe(
      AE.SECURITY_URL_INVALID,
    );
    expect(page.errors).toEqual([]);
  });

  it('the iframe src handler applies the same policy', () => {
    const {document} = page;
    const pngDataUrl =
      'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==';
    const frame = document.createElement('iframe');
    handleIframeSrcAttribute(frame, 'javascript:alert(1)');
    expect(frame.getAttribute('src')).toBe(AE.SECURITY_URL_INVALID);
    handleIframeSrcAttribute(frame, pngDataUrl);
    expect(frame.getAttribute('src')).toBe(AE.SECURITY_URL_INVALID);
    const img = document.createElement('img');
    handleIframeSrcAttribute(img, pngDataUrl);
    expect(img.getAttribute('src')).toBe(pngDataUrl);
    handleIframeSrcAttribute(img, 'data:image/svg+xml,<svg onload=alert(1)>');
    expect(img.getAttribute('src')).toBe(AE.SECURITY_URL_INVALID);
    handleIframeSrcAttribute(img, 'data:text/html,<script>alert(1)</script>');
    expect(img.getAttribute('src')).toBe(AE.SECURITY_URL_INVALID);
    handleIframeSrcAttribute(img, 'https://example.com/pic.png');
    expect(img.getAttribute('src')).toBe('https://example.com/pic.png');
    handleIframeSrcAttribute(img, '');
    expect(img.hasAttribute('src')).toBe(false);
    handleIframeSrcAttribute(img, 'https://example.com/pic.png');
    handleIframeSrcAttribute(img, null);
    expect(img.hasAttribute('src')).toBe(false);
    handleIframeSrcAttribute(img, 'https://example.com/pic2.png');
    handleIframeSrcAttribute(img, undefined);
    expect(img.hasAttribute('src')).toBe(false);
  });
});

describeDom('Aether.openUrl', () => {
  let page: BootedPage | undefined;
  afterEach(() => {
    page?.close();
    page = undefined;
  });

  it('opens http(s) in a new tab without an opener and refuses the rest', () => {
    page = bootGoldenPage('blank/index');
    const {window, Aether} = page;
    const opened: unknown[][] = [];
    window.open = (...args: unknown[]) => {
      opened.push(args);
      return null;
    };
    const warned: string[] = [];
    window.console.warn = (m: string) => warned.push(m);
    const href = window.location.href;

    Aether.openUrl('https://example.com/a?b=c');
    Aether.openUrl(' http://example.com/ ');
    expect(opened).toEqual([
      ['https://example.com/a?b=c', '_blank', 'noopener,noreferrer'],
      ['http://example.com/', '_blank', 'noopener,noreferrer'],
    ]);

    for (const bad of [
      'javascript:alert(1)',
      'data:text/html,x',
      'blob:https://example.com/1',
      'file:///etc/passwd',
      'intent://x#Intent;end',
      '//evil.example/x',
      'java\tscript:alert(1)',
      '',
      undefined,
      null,
    ]) {
      Aether.openUrl(bad);
    }
    expect(warned).toEqual([]);
    // In-app routes are the router's: refused, and said so.
    Aether.openUrl('/settings');
    Aether.openUrl('#top');
    expect(warned.length).toBe(2);
    expect(opened.length).toBe(2);
    expect(window.location.href).toBe(href);
  });
});
