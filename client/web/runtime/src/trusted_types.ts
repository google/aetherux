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

// client/web/runtime/src/trusted_types.ts
//
// The runtime's one Trusted Types policy, `aether`.
//
// Every Aether page enforces `require-trusted-types-for 'script'; trusted-types
// aether` (from its CSP meta tag and the server's header). Every DOM sink
// that parses HTML (innerHTML, createContextualFragment, srcdoc,
// DOMParser.parseFromString, ...) or loads a script URL (a script element's
// src) throws unless it is handed a TrustedHTML / TrustedScriptURL, and those
// can only be minted by this policy. The web runtime source guard
// (tools/testing/run_web_runtime_test.py) checks that every sink in src/ goes
// through `trustedHTML` / `trustedScriptURL`.
//
// - Script URLs are narrowed: only same-origin http(s) URLs are accepted,
//   matching `script-src 'self'` (import-map origins are reached through
//   `import()`, which is not a Trusted Types sink). Anything else throws.
// - HTML is passed through. Every HTML the runtime hands a sink is markup the
//   server rendered (and sanitized) or the runtime built from constants;
//   narrowing it would need an HTML sanitizer here, which is a separate change.

// Several runtime files are separate esbuild bundles (gestures, media,
// offline, overlays, iframe, react_bridge), each with its own copy of this
// module. A second `createPolicy('aether')` throws when the header does not
// say 'allow-duplicates', so the policy is created once per realm and kept on
// a `globalThis` expando that every copy reads; no copy caches it locally.

/** The policy name the CSP header's `trusted-types` directive allows. */
export const TT_POLICY_NAME = 'aether';

/** The `globalThis` expando every bundle's copy of this module shares. */
const POLICY_KEY = '__aeTrustedTypesPolicy';

interface AetherPolicy {
  createHTML(s: string): unknown;
  createScriptURL(u: string): unknown;
}

/**
 * The shared policy, created on first use; `null` when Trusted Types is not
 * available (or creating the policy failed), in which case callers fall back
 * to the plain string.
 */
function policy(): AetherPolicy | null {
  const g = globalThis as any;
  const cached = g[POLICY_KEY];
  if (cached !== undefined) return cached;
  const tt = g.trustedTypes;
  if (!tt || typeof tt.createPolicy !== 'function') return null;
  let created: AetherPolicy | null = null;
  try {
    created = tt.createPolicy(TT_POLICY_NAME, {
      createHTML: (s: string) => s,
      createScriptURL: (u: string) => sameOriginScriptURL(u),
    });
  } catch (_) {
    // The header does not allow `aether`, or another copy already created it
    // outside this expando. Remember the failure so the throw is not repeated
    // on every sink.
    created = null;
  }
  try {
    Object.defineProperty(g, POLICY_KEY, { value: created, configurable: true, writable: false, enumerable: false });
  } catch (_) {
    g[POLICY_KEY] = created;
  }
  return created;
}

/** `s` as TrustedHTML (or as itself without Trusted Types), for an HTML sink. */
export function trustedHTML(s: string): string {
  const p = policy();
  if (!p) return s;
  return p.createHTML(s) as unknown as string;
}

/**
 * `u` if it is a same-origin http(s) URL (relative URLs resolve against the
 * document); throws otherwise. The same rule applies with or without Trusted
 * Types, so behaviour does not depend on the browser.
 */
export function sameOriginScriptURL(u: string): string {
  const loc = typeof location !== 'undefined' ? location : undefined;
  const base =
    (typeof document !== 'undefined' && document.baseURI) || loc?.href || 'http://aether.invalid/';
  let url: URL;
  try {
    url = new URL(u, base);
  } catch (_) {
    throw new TypeError(`[Aether] Refusing script URL that does not parse: ${u}`);
  }
  const baseUrl = new URL(base);
  if (baseUrl.protocol === 'file:' && url.protocol === 'file:') {
    return u;
  }
  const origin = loc?.origin && loc.origin !== 'null' ? loc.origin : baseUrl.origin;
  if ((url.protocol !== 'https:' && url.protocol !== 'http:') || url.origin !== origin) {
    throw new TypeError(`[Aether] Refusing cross-origin script URL: ${u}`);
  }
  return u;
}

/** `u` as TrustedScriptURL (or as itself without Trusted Types), for a script URL sink. */
export function trustedScriptURL(u: string): string {
  const p = policy();
  if (!p) return sameOriginScriptURL(u);
  return p.createScriptURL(u) as unknown as string;
}

/**
 * The value to hand `el.setAttribute(name, value)` when `name` is not fixed
 * at the call site (the generic attribute binding sinks). The attributes
 * Trusted Types guards are wrapped: an iframe's `srcdoc` as HTML, a script
 * element's `src` (and an SVG script's `href`) as a script URL. Anything else
 * is returned unchanged.
 */
export function trustedAttrValue(el: Element, name: string, value: string): string {
  const attr = name.toLowerCase();
  const tag = el.localName;
  if (attr === 'srcdoc' && tag === 'iframe') return trustedHTML(value);
  if (tag === 'script' && (attr === 'src' || attr === 'href' || attr === 'xlink:href')) {
    try {
      return trustedScriptURL(value);
    } catch (_) {
      // A bound cross-origin script URL: bind an empty src (the browser
      // fires `error` without fetching) rather than fail the render.
      return trustedScriptURL('');
    }
  }
  return value;
}
