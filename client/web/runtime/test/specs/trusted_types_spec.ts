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

// The runtime's Trusted Types policy (src/trusted_types.ts). Several runtime
// files are separate bundles, each with its own copy of the module, and a
// second createPolicy('aether') throws under `trusted-types aether`; so the
// policy lives on a globalThis expando, is created once per realm, and every
// copy reuses it. Without Trusted Types the helpers return the plain string.

import {
  TT_POLICY_NAME,
  sameOriginScriptURL,
  trustedAttrValue,
  trustedHTML,
  trustedScriptURL,
} from '../../src/trusted_types';

const POLICY_KEY = '__aeTrustedTypesPolicy';

/** A stand-in for `window.trustedTypes` that records every createPolicy. */
function fakeTrustedTypes(opts: { throws?: boolean } = {}) {
  const created: string[] = [];
  return {
    created,
    createPolicy(name: string, rules: { createHTML(s: string): string; createScriptURL(u: string): string }) {
      created.push(name);
      if (opts.throws) throw new TypeError(`Policy "${name}" disallowed.`);
      return {
        createHTML: (s: string) => ({ kind: 'html', value: rules.createHTML(s) }),
        createScriptURL: (u: string) => ({ kind: 'script-url', value: rules.createScriptURL(u) }),
      };
    },
  };
}

describe('trusted_types: the aether policy', () => {
  const g = globalThis as any;
  let savedTrustedTypes: PropertyDescriptor | undefined;

  beforeEach(() => {
    savedTrustedTypes = Object.getOwnPropertyDescriptor(g, 'trustedTypes');
    delete g.trustedTypes;
    delete g[POLICY_KEY];
  });

  afterEach(() => {
    delete g.trustedTypes;
    delete g[POLICY_KEY];
    if (savedTrustedTypes) Object.defineProperty(g, 'trustedTypes', savedTrustedTypes);
  });

  it('is named aether, the name the CSP trusted-types directive allows', () => {
    expect(TT_POLICY_NAME).toBe('aether');
  });

  it('creates the policy once, however many sinks and bundle copies use it', () => {
    const tt = fakeTrustedTypes();
    g.trustedTypes = tt;

    const html = trustedHTML('<b>x</b>') as any;
    const url = trustedScriptURL('/_aether/scripts/a.js') as any;
    trustedHTML('<i>y</i>');
    expect(html).toEqual({ kind: 'html', value: '<b>x</b>' });
    expect(url).toEqual({ kind: 'script-url', value: '/_aether/scripts/a.js' });
    expect(tt.created).toEqual(['aether']);

    // Another bundle's copy of the module keeps no state of its own: it finds
    // the policy on the shared expando and never calls createPolicy again.
    const shared = g[POLICY_KEY];
    expect(shared).toBeTruthy();
    expect(trustedScriptURL('/b.js') as any).toEqual({ kind: 'script-url', value: '/b.js' });
    expect(g[POLICY_KEY]).toBe(shared);
    expect(tt.created).toEqual(['aether']);
  });

  it('reuses a policy another bundle already created', () => {
    const tt = fakeTrustedTypes();
    g.trustedTypes = tt;
    g[POLICY_KEY] = {
      createHTML: (s: string) => `other:${s}`,
      createScriptURL: (u: string) => `other:${u}`,
    };
    expect(trustedHTML('<p>')).toBe('other:<p>');
    expect(trustedScriptURL('/c.js')).toBe('other:/c.js');
    expect(tt.created).toEqual([]);
  });

  it('returns the plain string when Trusted Types is absent', () => {
    expect(g.trustedTypes).toBeUndefined();
    expect(trustedHTML('<b>x</b>')).toBe('<b>x</b>');
    expect(trustedScriptURL('/a.js')).toBe('/a.js');
  });

  it('returns the plain string, and stops asking, when createPolicy throws', () => {
    const tt = fakeTrustedTypes({ throws: true });
    g.trustedTypes = tt;
    expect(trustedHTML('<b>x</b>')).toBe('<b>x</b>');
    expect(trustedScriptURL('/a.js')).toBe('/a.js');
    expect(tt.created).toEqual(['aether']);
  });

  it('accepts only same-origin http(s) script URLs', () => {
    expect(sameOriginScriptURL('/_aether/scripts/sandbox_runner.js')).toBe('/_aether/scripts/sandbox_runner.js');
    expect(sameOriginScriptURL('plugins/a.js')).toBe('plugins/a.js');
    for (const bad of ['https://evil.example/x.js', '//evil.example/x.js', 'javascript:alert(1)', 'data:text/javascript,1']) {
      expect(() => sameOriginScriptURL(bad)).toThrowError(TypeError);
    }
    // The policy applies the same rule, with and without Trusted Types.
    expect(() => trustedScriptURL('https://evil.example/x.js')).toThrowError(TypeError);
    g.trustedTypes = fakeTrustedTypes();
    expect(() => trustedScriptURL('https://evil.example/x.js')).toThrowError(TypeError);
  });

  it('trustedAttrValue wraps only the attributes Trusted Types guards', () => {
    g.trustedTypes = fakeTrustedTypes();
    const el = (localName: string) => ({ localName }) as unknown as Element;
    expect(trustedAttrValue(el('iframe'), 'srcdoc', '<p>') as any).toEqual({ kind: 'html', value: '<p>' });
    expect(trustedAttrValue(el('iframe'), 'SRCDOC', '<p>') as any).toEqual({ kind: 'html', value: '<p>' });
    expect(trustedAttrValue(el('script'), 'src', '/a.js') as any).toEqual({ kind: 'script-url', value: '/a.js' });
    expect(trustedAttrValue(el('script'), 'href', '/a.js') as any).toEqual({ kind: 'script-url', value: '/a.js' });
    expect(trustedAttrValue(el('script'), 'src', 'https://evil.example/x.js') as any).toEqual({ kind: 'script-url', value: '' });
    expect(trustedAttrValue(el('img'), 'src', '/a.png')).toBe('/a.png');
    expect(trustedAttrValue(el('iframe'), 'src', '/frame')).toBe('/frame');
    expect(trustedAttrValue(el('div'), 'title', 'x')).toBe('x');
  });
});
