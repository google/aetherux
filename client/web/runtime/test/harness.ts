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

// client/web/runtime/test/harness.ts
//
// Test-only support for the runtime specs. Two tiers:
//
//   node  specs that import pure functions from src/plugins/* and need no DOM.
//   dom   specs that boot a real server-rendered page: an SSR golden from
//         client/web/ssr/testdata/golden (the exact HTML the server emits for
//         a compiled route, with the runtime placeholder swapped for the real
//         bundle) is parsed by jsdom, the runtime and program bundles are
//         evaluated in the page's realm and `Aether.boot()` is called, exactly
//         as the browser would. Specs then observe the same `window.Aether`
//         a page has.
//
// `describeDom` marks the DOM tier pending when run_specs.js was started with
// --tier=node (machines without jsdom).

import * as fs from 'fs';
import * as path from 'path';

declare const require: (id: string) => any;

export interface SpecEnv {
  tier: 'all' | 'node';
  /** Absolute path of the built runtime bundle (dist/aether.latest.js). */
  runtime: string;
  /** Absolute path of client/web/ssr/testdata/golden. */
  goldens: string;
  /** Absolute path of tools/testing/testdata (vectors shared with the SSR tests). */
  testdata: string;
  /** Absolute path of conformance/testdata (corpora shared with every client). */
  conformance: string;
}

export function specEnv(): SpecEnv {
  const env = (globalThis as any).__AETHER_SPEC_ENV__ as SpecEnv | undefined;
  if (!env) {
    throw new Error('specs must be started through test/run_specs.js');
  }
  return env;
}

/** Parses `<testdata>/<name>` as JSON. */
export function readTestdataJson<T = any>(name: string): T {
  const file = path.join(specEnv().testdata, name);
  return JSON.parse(fs.readFileSync(file, 'utf8')) as T;
}

/** Parses `<conformance>/<name>` as JSON. */
export function readConformanceJson<T = any>(name: string): T {
  const file = path.join(specEnv().conformance, name);
  return JSON.parse(fs.readFileSync(file, 'utf8')) as T;
}

export function describeDom(name: string, body: () => void): void {
  if (specEnv().tier === 'all') {
    describe(name, body);
  } else {
    xdescribe(`${name} [pending: DOM tier disabled with --tier=node]`, body);
  }
}

export interface BootedPage {
  window: any;
  document: any;
  Aether: any;
  /** Messages the page logged through console.error / jsdom errors. */
  errors: string[];
  /** Runs jsdom's pending timers/microtasks: await after state writes. */
  settle(): Promise<void>;
  /** Evaluates the lazy chunk `plugins/<name>.js` now, as a late arrival. */
  loadPlugin(name: string): void;
  close(): void;
}

export interface BootOptions {
  /**
   * Lazy plugin chunks (`plugins/<name>.js`) the page loads besides the ones
   * its modulepreload links name -- for a page a spec builds by hand.
   */
  plugins?: string[];
  /**
   * Edit the parsed document before any script runs -- e.g. flip the root's
   * `ae-trusted` attribute to simulate an untrusted route.
   */
  beforeBoot?: (window: any) => void;
  /**
   * Runs after the runtime bundle (and a main-realm route module) has
   * evaluated and before `Aether.boot()` -- e.g. to stand in for the sandbox
   * that boot hands an untrusted route's module to.
   */
  afterRuntime?: (window: any) => void;
  /**
   * The URL the page is served at, in place of `https://aether.example/` +
   * the route -- e.g. a static host's sub-path (`/apps/site/jsx/x.html`).
   */
  url?: string;
}

/** Reads a golden page (`blank/index`, `aetherux/jsx/02_interactive_states`, ...). */
export function goldenPageHtml(route: string): string {
  return fs.readFileSync(
    path.join(specEnv().goldens, `${route}.page.html`),
    'utf8',
  );
}

const RUNTIME_PLACEHOLDER = '/* aether runtime bundle */';

/**
 * Boots an SSR golden page under jsdom with the real runtime bundle.
 *
 * jsdom executes the classic inline scripts while parsing (the state/system
 * JSON is just data) but ignores `type="module"` scripts, so the module tags
 * are evaluated here in document order: `__AE_RUNTIME__` (the bundle), the
 * inline route script(s) (`<script type="module" ae-route-script=...>`: the
 * expression manifest and, on a trusted route, the route's helpers) and
 * `__AE_BOOT__` (`Aether.boot()`).
 */
export function bootGoldenPage(
  route: string,
  options: BootOptions = {},
): BootedPage {
  const env = specEnv();
  const {JSDOM, VirtualConsole} = require('jsdom');
  const html = goldenPageHtml(route);
  if (!html.includes(RUNTIME_PLACEHOLDER)) {
    throw new Error(
      `${route}: golden page has no runtime placeholder; regenerate the SSR goldens`,
    );
  }
  const runtimeJs = fs.readFileSync(env.runtime, 'utf8');

  const errors: string[] = [];
  const virtualConsole = new VirtualConsole();
  virtualConsole.on('error', (...args: any[]) =>
    errors.push(args.map(String).join(' ')),
  );
  virtualConsole.on('jsdomError', (err: any) => {
    // jsdom reports every unimplemented layout API (scrollTo, ...) here; those
    // are environment noise, not page errors. So is a stylesheet its CSSOM
    // (cssom 0.5) cannot parse: it rejects the `@layer a, b, ...;` statement
    // that orders the cascade layers, which every target browser supports.
    // The runtime never reads an inline stylesheet's rules.
    const message = String(err && err.message);
    if (
      !/not implemented/i.test(message) &&
      !/Could not parse CSS stylesheet/.test(message)
    ) {
      errors.push(String(err && err.stack ? err.stack : err));
    }
  });

  const dom = new JSDOM(html, {
    url:
      options.url ??
      'https://aether.example/' + route.split('/').slice(1).join('/'),
    runScripts: 'dangerously',
    pretendToBeVisual: true,
    virtualConsole,
    beforeParse(window: any) {
      installBrowserShims(window);
    },
  });
  const window = dom.window;
  const document = window.document;

  if (options.beforeBoot) options.beforeBoot(window);

  const runtimeTag = document.getElementById('__AE_RUNTIME__');
  const routeScriptTags = Array.from(
    document.querySelectorAll('script[ae-route-script]'),
  ) as any[];
  const bootTag = document.getElementById('__AE_BOOT__');
  if (!runtimeTag || !bootTag) {
    throw new Error(
      `${route}: expected __AE_RUNTIME__ and __AE_BOOT__ tags in the golden page`,
    );
  }
  // The runtime bundle, in place of the golden's placeholder.
  window.eval(runtimeJs);
  // Preloaded lazy plugins (e.g. `sandbox` on untrusted routes).
  const preloadLinks = Array.from(
    document.querySelectorAll('link[rel="modulepreload"]'),
  ) as Element[];
  const pluginsDir = path.join(path.dirname(env.runtime), 'plugins');
  for (const name of options.plugins ?? []) {
    window.eval(fs.readFileSync(path.join(pluginsDir, `${name}.js`), 'utf8'));
  }
  for (const link of preloadLinks) {
    const href = String(link.getAttribute('href') || '');
    const m =
      /\/_aether\/scripts\/plugins\/([a-z0-9_]+)(?:\.[a-z0-9]+)?\.js$/.exec(
        href,
      );
    if (!m) continue;
    const pluginPath = path.join(pluginsDir, `${m[1]}.js`);
    if (fs.existsSync(pluginPath)) {
      window.eval(fs.readFileSync(pluginPath, 'utf8'));
    }
  }
  // The route script(s), inline (they have no import statements). An
  // untrusted route's handlers are `{sandbox: id}` markers here; their code
  // is in the route's sandbox script, which only the sandbox frame loads.
  for (const tag of routeScriptTags) {
    const text = tag.textContent || '';
    if (!text.trim()) continue;
    if (/^\s*import\s/m.test(text)) {
      throw new Error(
        `${route}: the route script uses import statements; the jsdom harness cannot evaluate modules`,
      );
    }
    window.eval(text);
  }
  if (options.afterRuntime) options.afterRuntime(window);
  // The boot tag, verbatim.
  window.eval(bootTag.textContent || '');

  return {
    window,
    document,
    Aether: window.Aether,
    errors,
    settle: () => new Promise<void>((resolve) => window.setTimeout(resolve, 0)),
    loadPlugin: (name) => {
      window.eval(fs.readFileSync(path.join(pluginsDir, `${name}.js`), 'utf8'));
    },
    close: () => window.close(),
  };
}

/**
 * The few browser APIs the runtime touches that jsdom 19 does not provide.
 * Test-environment shims only; nothing here ships.
 */
function installBrowserShims(window: any): void {
  if (!window.CSS) window.CSS = {};
  if (typeof window.CSS.escape !== 'function') {
    // CSSOM `CSS.escape` per https://drafts.csswg.org/cssom/#serialize-an-identifier
    window.CSS.escape = (value: string): string => {
      const s = String(value);
      let out = '';
      for (let i = 0; i < s.length; i++) {
        const c = s.charCodeAt(i);
        const ch = s[i];
        if (c === 0) {
          out += '\uFFFD';
        } else if (
          (c >= 0x1 && c <= 0x1f) ||
          c === 0x7f ||
          (i === 0 && c >= 0x30 && c <= 0x39) ||
          (i === 1 && c >= 0x30 && c <= 0x39 && s.charCodeAt(0) === 0x2d)
        ) {
          out += '\\' + c.toString(16) + ' ';
        } else if (i === 0 && c === 0x2d && s.length === 1) {
          out += '\\' + ch;
        } else if (
          c >= 0x80 ||
          c === 0x2d ||
          c === 0x5f ||
          (c >= 0x30 && c <= 0x39) ||
          (c >= 0x41 && c <= 0x5a) ||
          (c >= 0x61 && c <= 0x7a)
        ) {
          out += ch;
        } else {
          out += '\\' + ch;
        }
      }
      return out;
    };
  }
  if (typeof window.matchMedia !== 'function') {
    window.matchMedia = (query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addListener() {},
      removeListener() {},
      addEventListener() {},
      removeEventListener() {},
      dispatchEvent() {
        return false;
      },
    });
  }
  class NoopObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
    takeRecords() {
      return [];
    }
  }
  if (typeof window.IntersectionObserver !== 'function')
    window.IntersectionObserver = NoopObserver;
  if (typeof window.ResizeObserver !== 'function')
    window.ResizeObserver = NoopObserver;
  if (typeof window.requestIdleCallback !== 'function') {
    window.requestIdleCallback = (cb: (d: any) => void) =>
      window.setTimeout(
        () => cb({didTimeout: false, timeRemaining: () => 50}),
        0,
      );
    window.cancelIdleCallback = (id: number) => window.clearTimeout(id);
  }
  if (
    typeof window.scrollTo !== 'function' ||
    String(window.scrollTo).includes('not implemented')
  ) {
    window.scrollTo = () => {};
  }
  // jsdom 19 has no Encoding API (the canvas2d chunk decodes AE2W frames).
  const util = require('util');
  if (typeof window.TextDecoder !== 'function')
    window.TextDecoder = util.TextDecoder;
  if (typeof window.TextEncoder !== 'function')
    window.TextEncoder = util.TextEncoder;
  if (!window.__ae_page_start) window.__ae_page_start = 0;
}
