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

// React/JSX attribute semantics for `ae-attr` bindings:
// - `""` sets an empty attribute, overwriting any previous value (except `src`,
//   where empty `src=""` is ignored to avoid spurious self-fetches).
// - `null` and `undefined` remove the attribute (and omit it when unset).
// - HTML boolean attributes reflect presence (removed on `false`, `null`,
//   `undefined`, or `""`).
// - Throwing expressions leave SSR-rendered attributes untouched in both
//   production and development manifests.

import {applyAttrSpec} from '../../src/attr_spec';
import {
  handleIframeSrcAttribute,
  handleIframeSrcdocAttribute,
} from '../../src/plugins/iframe';
import {BootedPage, bootGoldenPage, describeDom} from '../harness';

function makeFakeElement(localName = 'div') {
  const attrs = new Map<string, string>();
  return {
    localName,
    tagName: localName.toUpperCase(),
    getAttribute: (k: string) => attrs.get(k) ?? null,
    hasAttribute: (k: string) => attrs.has(k),
    setAttribute: (k: string, v: string) => {
      attrs.set(k, v);
    },
    removeAttribute: (k: string) => {
      attrs.delete(k);
    },
  } as unknown as HTMLElement;
}

describe('applyAttrSpec React/JSX attribute semantics', () => {
  it('distinguishes empty string (setAttribute "") from null/undefined (removeAttribute)', () => {
    const el = makeFakeElement('div');

    // Unset attribute: null and undefined omit it rather than adding attr="".
    applyAttrSpec(el, 'data-selection', null);
    expect(el.hasAttribute('data-selection')).toBe(false);
    applyAttrSpec(el, 'data-selection', undefined);
    expect(el.hasAttribute('data-selection')).toBe(false);

    // Explicit empty string sets attr="".
    applyAttrSpec(el, 'data-selection', '');
    expect(el.hasAttribute('data-selection')).toBe(true);
    expect(el.getAttribute('data-selection')).toBe('');

    // Non-empty value -> empty string overwrites the previous value.
    applyAttrSpec(el, 'data-selection', 'mesh_1');
    expect(el.getAttribute('data-selection')).toBe('mesh_1');
    applyAttrSpec(el, 'data-selection', '');
    expect(el.hasAttribute('data-selection')).toBe(true);
    expect(el.getAttribute('data-selection')).toBe('');

    // null and undefined remove an existing attribute.
    applyAttrSpec(el, 'data-selection', 'mesh_2');
    applyAttrSpec(el, 'data-selection', null);
    expect(el.hasAttribute('data-selection')).toBe(false);

    applyAttrSpec(el, 'data-selection', 'mesh_3');
    applyAttrSpec(el, 'data-selection', undefined);
    expect(el.hasAttribute('data-selection')).toBe(false);
  });

  it('handles HTML boolean attributes by presence across boolean, nullish, and empty values', () => {
    const btn = makeFakeElement('button');

    applyAttrSpec(btn, 'disabled', null);
    expect(btn.hasAttribute('disabled')).toBe(false);
    applyAttrSpec(btn, 'disabled', undefined);
    expect(btn.hasAttribute('disabled')).toBe(false);
    applyAttrSpec(btn, 'disabled', '');
    expect(btn.hasAttribute('disabled')).toBe(false);

    applyAttrSpec(btn, 'disabled', true);
    expect(btn.hasAttribute('disabled')).toBe(true);
    expect(btn.getAttribute('disabled')).toBe('');

    applyAttrSpec(btn, 'disabled', false);
    expect(btn.hasAttribute('disabled')).toBe(false);

    applyAttrSpec(btn, 'disabled', true);
    applyAttrSpec(btn, 'disabled', null);
    expect(btn.hasAttribute('disabled')).toBe(false);

    applyAttrSpec(btn, 'disabled', true);
    applyAttrSpec(btn, 'disabled', undefined);
    expect(btn.hasAttribute('disabled')).toBe(false);

    applyAttrSpec(btn, 'disabled', true);
    applyAttrSpec(btn, 'disabled', '');
    expect(btn.hasAttribute('disabled')).toBe(false);
  });

  it('removes src on empty string, null and undefined (kernel-only path)', () => {
    const img = makeFakeElement('img');

    applyAttrSpec(img, 'src', '');
    expect(img.hasAttribute('src')).toBe(false);

    applyAttrSpec(img, 'src', 'https://example.com/a.png');
    expect(img.getAttribute('src')).toBe('https://example.com/a.png');

    applyAttrSpec(img, 'src', '');
    expect(img.hasAttribute('src')).toBe(false);

    applyAttrSpec(img, 'src', 'https://example.com/a.png');
    applyAttrSpec(img, 'src', null);
    expect(img.hasAttribute('src')).toBe(false);

    applyAttrSpec(img, 'src', 'https://example.com/b.png');
    applyAttrSpec(img, 'src', undefined);
    expect(img.hasAttribute('src')).toBe(false);
  });

  it('allows empty string overwrite and null/undefined removal on href', () => {
    const link = makeFakeElement('a');
    applyAttrSpec(link, 'href', '/docs');
    expect(link.getAttribute('href')).toBe('/docs');

    applyAttrSpec(link, 'href', '');
    expect(link.hasAttribute('href')).toBe(true);
    expect(link.getAttribute('href')).toBe('');

    applyAttrSpec(link, 'href', null);
    expect(link.hasAttribute('href')).toBe(false);
  });

  it('removes src on empty or nullish values and srcdoc on nullish values in iframe handlers', () => {
    const img = makeFakeElement('img');
    handleIframeSrcAttribute(img, '');
    expect(img.hasAttribute('src')).toBe(false);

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

    const frame = makeFakeElement('iframe');
    handleIframeSrcdocAttribute(frame, '<p>hi</p>');
    expect(frame.getAttribute('srcdoc')).toBe('<p>hi</p>');

    handleIframeSrcdocAttribute(frame, '');
    expect(frame.hasAttribute('srcdoc')).toBe(true);
    expect(frame.getAttribute('srcdoc')).toBe('');

    handleIframeSrcdocAttribute(frame, null);
    expect(frame.hasAttribute('srcdoc')).toBe(false);

    handleIframeSrcdocAttribute(frame, '<p>again</p>');
    handleIframeSrcdocAttribute(frame, undefined);
    expect(frame.hasAttribute('srcdoc')).toBe(false);
  });
});

describeDom('attribute semantics on a booted page', () => {
  let page: BootedPage | undefined;

  afterEach(() => {
    page?.close();
    page = undefined;
  });

  function boot(markup: string): BootedPage {
    return bootGoldenPage('blank/index', {
      beforeBoot(window: any) {
        const root = window.document.getElementById('ae-root');
        root.insertAdjacentHTML('beforeend', markup);
      },
    });
  }

  it('overwrites SSR attributes on empty string and removes them on null/undefined', async () => {
    page = boot(
      '<!--ae-attr:spec_box:sel:data-selection-->' +
        '<div id="spec_box" data-selection="ssr_initial"></div>' +
        '<!--ae-attr:spec_btn:locked:disabled-->' +
        '<button id="spec_btn" disabled>Go</button>' +
        '<!--ae-attr:spec_img:pic:src-->' +
        '<img id="spec_img" src="https://example.com/ssr.png" alt="">',
    );
    const {Aether, document} = page;
    const box = document.getElementById('spec_box')!;
    const btn = document.getElementById('spec_btn')!;
    const img = document.getElementById('spec_img')!;

    // Cold boot preserves SSR-rendered attributes untouched.
    expect(box.getAttribute('data-selection')).toBe('ssr_initial');
    expect(btn.hasAttribute('disabled')).toBe(true);
    expect(img.getAttribute('src')).toBe('https://example.com/ssr.png');

    // Explicit "" overwrites data-selection, and removes boolean disabled and src.
    Aether.state.sel = '';
    Aether.state.locked = '';
    Aether.state.pic = '';
    await page.settle();
    expect(box.hasAttribute('data-selection')).toBe(true);
    expect(box.getAttribute('data-selection')).toBe('');
    expect(btn.hasAttribute('disabled')).toBe(false);
    expect(img.hasAttribute('src')).toBe(false);

    // null removes all three attributes (including src).
    Aether.state.sel = 'mesh_1';
    Aether.state.locked = true;
    Aether.state.pic = 'https://example.com/live.png';
    await page.settle();
    expect(img.getAttribute('src')).toBe('https://example.com/live.png');
    expect(box.getAttribute('data-selection')).toBe('mesh_1');
    expect(btn.hasAttribute('disabled')).toBe(true);

    Aether.state.sel = null;
    Aether.state.locked = null;
    Aether.state.pic = null;
    await page.settle();
    expect(box.hasAttribute('data-selection')).toBe(false);
    expect(btn.hasAttribute('disabled')).toBe(false);
    expect(img.hasAttribute('src')).toBe(false);

    // undefined (delete / explicit undefined) also removes all three.
    Aether.state.sel = 'mesh_2';
    Aether.state.locked = true;
    Aether.state.pic = 'https://example.com/live.png';
    await page.settle();
    expect(box.getAttribute('data-selection')).toBe('mesh_2');
    expect(btn.hasAttribute('disabled')).toBe(true);
    expect(img.getAttribute('src')).toBe('https://example.com/live.png');

    Aether.state.sel = undefined;
    Aether.state.locked = undefined;
    Aether.state.pic = undefined;
    await page.settle();
    expect(box.hasAttribute('data-selection')).toBe(false);
    expect(btn.hasAttribute('disabled')).toBe(false);
    expect(img.hasAttribute('src')).toBe(false);
    expect(page.errors).toEqual([]);
  });

  it('never writes an empty src on a hidden image whose SSR markup omits it', async () => {
    // `{url ? <img src={url} /> : null}` with `url` initially "": the SSR keeps
    // the hidden <img> and leaves `src` off.
    page = boot(
      '<!--ae-attr:cond_img:url:src-->' +
        '<img id="cond_img" style="display:none" alt="">',
    );
    const {Aether, document} = page;
    const img = document.getElementById('cond_img')!;
    const writes: string[] = [];
    const setAttribute = img.setAttribute.bind(img);
    img.setAttribute = (name: string, value: string) => {
      if (name === 'src') writes.push(value);
      setAttribute(name, value);
    };

    Aether.applyStateUpdate({url: ''});
    await page.settle();
    expect(img.hasAttribute('src')).toBe(false);

    Aether.state.url = 'https://example.com/a.png';
    await page.settle();
    expect(img.getAttribute('src')).toBe('https://example.com/a.png');

    Aether.state.url = '';
    await page.settle();
    expect(img.hasAttribute('src')).toBe(false);
    expect(writes).toEqual(['https://example.com/a.png']);
    expect(page.errors).toEqual([]);
  });

  it('propagates missing nested object properties as undefined (removing attribute) rather than ""', async () => {
    page = boot(
      '<!--ae-attr:spec_nested:profile.badge:data-badge-->' +
        '<div id="spec_nested"></div>',
    );
    const {Aether, document} = page;
    const el = document.getElementById('spec_nested')!;

    Aether.state.profile = {badge: 'pro'};
    await page.settle();
    expect(el.getAttribute('data-badge')).toBe('pro');

    Aether.state.profile = {badge: ''};
    await page.settle();
    expect(el.hasAttribute('data-badge')).toBe(true);
    expect(el.getAttribute('data-badge')).toBe('');

    Aether.state.profile = {};
    await page.settle();
    expect(el.hasAttribute('data-badge')).toBe(false);
    expect(page.errors).toEqual([]);
  });

  it('preserves SSR attributes when an expression throws in production or development manifests', async () => {
    page = boot(
      '<!--ae-attr:spec_prod:trigger:data-title:e_prod_boom-->' +
        '<div id="spec_prod" data-title="SSR Prod"></div>' +
        '<!--ae-attr:spec_dev:trigger:data-title:e_dev_boom-->' +
        '<div id="spec_dev" data-title="SSR Dev"></div>',
    );
    const {Aether, document, window} = page;
    const errSpy = spyOn(window.console, 'error');

    // Production manifest entry: uncaught throw caught by aether.ts evalExpr.
    window.__ae_expr_manifest['e_prod_boom'] = (s: any) => {
      if (s?.trigger === 'throw') throw new TypeError('not ready');
      return s?.trigger;
    };
    // Development manifest entry: self-guarded with __ae_expr_err, returning ''.
    window.__ae_expr_err = (id: string, e: unknown) => {
      if (window.Aether && window.Aether._exprErr) {
        window.Aether._exprErr(id, e);
      } else {
        window.console.error('[Aether Expressions] ' + id + ': ' + String(e));
      }
    };
    window.__ae_expr_manifest['e_dev_boom'] = (s: any) => {
      try {
        if (s?.trigger === 'throw') throw new TypeError('dev not ready');
        return s?.trigger;
      } catch (err) {
        window.__ae_expr_err('e_dev_boom', err);
        return '';
      }
    };

    Aether.state.trigger = 'throw';
    await page.settle();
    const prodEl = document.getElementById('spec_prod')!;
    const devEl = document.getElementById('spec_dev')!;
    expect(prodEl.getAttribute('data-title')).toBe('SSR Prod');
    expect(devEl.getAttribute('data-title')).toBe('SSR Dev');
    expect(errSpy).toHaveBeenCalledTimes(2);

    // Once the expression stops throwing, explicit "" and null apply normally.
    Aether.state.trigger = '';
    await page.settle();
    expect(prodEl.hasAttribute('data-title')).toBe(true);
    expect(prodEl.getAttribute('data-title')).toBe('');
    expect(devEl.hasAttribute('data-title')).toBe(true);
    expect(devEl.getAttribute('data-title')).toBe('');

    Aether.state.trigger = null;
    await page.settle();
    expect(prodEl.hasAttribute('data-title')).toBe(false);
    expect(devEl.hasAttribute('data-title')).toBe(false);
    expect(page.errors).toEqual([]);
  });

  it('preserves unbound SSR attributes on warm-boot Aether.init() while applying live state keys', async () => {
    page = boot('');
    const {Aether, document} = page;
    Aether.state.activeFilter = '';
    await page.settle();

    // Simulate a warm SPA route swap injecting SSR markup: one attribute's key
    // is absent from liveState (must remain intact), another is '' in liveState.
    const container = document.createElement('div');
    container.innerHTML =
      '<!--ae-attr:warm_unbound:neverHydratedKey:data-keep-->' +
      '<div id="warm_unbound" data-keep="from-ssr"></div>' +
      '<!--ae-attr:warm_bound:activeFilter:data-filter-->' +
      '<div id="warm_bound" data-filter="stale"></div>';
    document.getElementById('ae-root')!.appendChild(container);

    Aether.init(container);
    await page.settle();

    expect(document.getElementById('warm_unbound')!.getAttribute('data-keep')).toBe(
      'from-ssr',
    );
    expect(document.getElementById('warm_bound')!.hasAttribute('data-filter')).toBe(
      true,
    );
    expect(document.getElementById('warm_bound')!.getAttribute('data-filter')).toBe(
      '',
    );
    expect(page.errors).toEqual([]);
  });
});
