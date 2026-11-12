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

// client/web/runtime/src/plugins/route_document.ts
// A route's page, fetched: the one transport the runtime reads routes in.
//
// A route is its HTML page plus its route script
// (`/_aether/scripts/routes/<route>.<hash>.js`). A navigation runs the
// page's inline copy of the script; everything that fetches a page instead
// (the SPA, the route cache, lazy views, the studio) parses it inertly --
// nothing in it runs -- and imports the route script by URL. No route code
// ever reaches the page as text.

import {AE} from '../constants';
import {trustedHTML} from '../trusted_types';
import {
  AetherLayoutPayload,
  SlotFragment,
  normalizeRouteKey,
  resolveBasePathTarget,
  trustFromResponse,
} from './common';

/** The only media type a route page fetch may answer with. */
export const ROUTE_DOCUMENT_MEDIA_TYPES: readonly string[] = ['text/html'];

/** The `Accept` a route page fetch sends. */
export const ROUTE_DOCUMENT_ACCEPT = 'text/html';

// Mirror the SSR producer (`html::ROUTE_SCRIPTS_URL_PREFIX`,
// `html::ATTR_ROUTE_SCRIPT`).
export const ROUTE_SCRIPTS_URL_PREFIX = '/_aether/scripts/routes/';
export const ATTR_ROUTE_SCRIPT = 'ae-route-script';

/** The URL of `route`'s page: its path, without a legacy extension, resolved against the active base_path. */
export function routeDocumentUrl(route: string): string {
  const path = (route || '/').split(/[?#]/)[0].replace(/\.(html|json)$/, '');
  const normalized = path.startsWith('/') ? path : `/${path}`;
  return resolveBasePathTarget(normalized);
}

/**
 * Fetches a route document URL and, when a plain static file server (without
 * `aether_server` headers or extensionless clean-URL rewriting) answers `404`,
 * retries `<path>.html` and `<path>/index.html`.
 */
export async function fetchRouteDocumentWithStaticFallback(
  fetchFn: (
    url: string,
    init?: RequestInit & {
      aetherAuth?: {kind: string; trusted: boolean};
      enableOfflineFallback?: boolean;
      maxAttempts?: number;
      retryDelayMs?: number;
    },
  ) => Promise<Response>,
  docFetchUrl: string,
  init?: RequestInit & {
    aetherAuth?: {kind: string; trusted: boolean};
    enableOfflineFallback?: boolean;
    maxAttempts?: number;
    retryDelayMs?: number;
  },
): Promise<Response> {
  const res = await fetchFn(docFetchUrl, init);
  if (
    !res ||
    res.status !== 404 ||
    res.headers?.get(AE.HEADER_TRUST) != null ||
    res.headers?.get('x-aether-error') != null
  ) {
    return res;
  }
  const qIdx = docFetchUrl.indexOf('?');
  const pathPart = qIdx >= 0 ? docFetchUrl.slice(0, qIdx) : docFetchUrl;
  const querySuffix = qIdx >= 0 ? docFetchUrl.slice(qIdx) : '';
  if (pathPart.endsWith('.html')) {
    return res;
  }
  const trimmed = pathPart.replace(/\/+$/, '');
  const candidates: string[] = [];
  if (qIdx >= 0) {
    try {
      const lang = new URLSearchParams(querySuffix.slice(1))
        .get('lang')
        ?.trim();
      if (
        lang &&
        lang !== 'en' &&
        /^[A-Za-z]{2,3}(?:-[A-Za-z0-9]{2,8})*$/.test(lang) &&
        !trimmed.startsWith(`/${lang}/`) &&
        trimmed !== `/${lang}`
      ) {
        const locBase =
          trimmed === '' ? `/${lang}/index` : `/${lang}${trimmed}`;
        candidates.push(
          `${locBase}.html${querySuffix}`,
          `${locBase}/index.html${querySuffix}`,
        );
      }
    } catch (_) {}
  }
  if (trimmed === '') {
    candidates.push(`/index.html${querySuffix}`);
  } else {
    candidates.push(
      `${trimmed}.html${querySuffix}`,
      `${trimmed}/index.html${querySuffix}`,
    );
  }
  for (const candidate of candidates) {
    try {
      const retryRes = await fetchFn(candidate, init);
      if (retryRes && retryRes.ok) {
        return retryRes;
      }
    } catch (_) {}
  }
  return res;
}

/** Whether `url` is a route script (or route sandbox script) URL. */
export function isRouteScriptUrl(
  url: string | null | undefined,
): url is string {
  return (
    typeof url === 'string' &&
    url.startsWith(ROUTE_SCRIPTS_URL_PREFIX) &&
    url.endsWith('.js') &&
    !url.includes('..') &&
    !/[?#\\]/.test(url)
  );
}

/** Parses markup into an inert document: nothing in it runs. */
export function parseInertDocument(html: string): Document {
  return new DOMParser().parseFromString(trustedHTML(html), 'text/html');
}

/**
 * `html` as nodes of this document, parsed inertly: its scripts never run
 * (unlike `createContextualFragment`, whose scripts run when inserted).
 */
export function parseInertFragment(html: string): DocumentFragment {
  const parsed = parseInertDocument(`<!DOCTYPE html><body>${html}`);
  const frag = document.createDocumentFragment();
  for (const node of Array.from(parsed.body.childNodes)) {
    frag.appendChild(document.adoptNode(node));
  }
  return frag;
}

function readJson(doc: Document, id: string): any {
  const text = doc.getElementById(id)?.textContent;
  if (!text) return undefined;
  try {
    return JSON.parse(text);
  } catch (_) {
    return undefined;
  }
}

/** The route script a response's `Link: <...>; rel=modulepreload` names. */
export function routeScriptFromLink(
  res: Response | undefined,
): string | undefined {
  const link = res?.headers?.get('Link') || '';
  for (const part of link.split(',')) {
    const m = /^\s*<([^>]+)>\s*;(.*)$/.exec(part);
    if (m && /\brel="?modulepreload"?/i.test(m[2]) && isRouteScriptUrl(m[1]))
      return m[1];
  }
  return undefined;
}

/**
 * A page's deferred slot fragments: each `<template>` the page swaps into a
 * placeholder once streamed. The page's swap scripts do not run in an inert
 * parse, so the fragments are applied by the caller.
 */
function deferredFragments(doc: Document): SlotFragment[] {
  const out: SlotFragment[] = [];
  for (const tpl of Array.from(
    doc.querySelectorAll<HTMLTemplateElement>('template[id]'),
  )) {
    const slotId = tpl.id.replace('tmpl', 'slot');
    if (slotId === tpl.id || !doc.getElementById(slotId)) continue;
    out.push({
      slot_id: slotId,
      html_content: tpl.innerHTML,
      timing: 'deferred',
    } as SlotFragment);
  }
  return out;
}

function utf8ByteLength(str: string): number {
  try {
    return new TextEncoder().encode(str).length;
  } catch (_) {
    return str.length;
  }
}

export function computeDocumentByteMetrics(
  doc: Document,
  rawHtml: string,
  sysRouteJsBytes: number,
  diagnostics?: any[],
) {
  let rawGlobalCssBytes = 0;
  let rawRouteCssBytes = 0;
  for (const el of Array.from(doc.querySelectorAll('style'))) {
    if (el.hasAttribute(AE.ATTR_STYLES)) {
      rawGlobalCssBytes += utf8ByteLength(el.outerHTML);
    } else {
      rawRouteCssBytes += utf8ByteLength(el.outerHTML);
    }
  }

  let rawGlobalJsBytes = 0;
  let rawFrameworkInlineJsBytes = 0;
  let rawInlinedRouteJsBytes = 0;
  for (const el of Array.from(doc.querySelectorAll('script'))) {
    if (el.hasAttribute('src')) continue;
    if (el.id === '__AE_BRIDGE__') continue;
    if (el.getAttribute('type') === 'application/json') continue;
    if (el.hasAttribute(ATTR_ROUTE_SCRIPT)) {
      rawInlinedRouteJsBytes += utf8ByteLength(el.outerHTML);
    } else if (el.id === AE.ID_RUNTIME) {
      rawGlobalJsBytes += utf8ByteLength(el.outerHTML);
    } else {
      rawFrameworkInlineJsBytes += utf8ByteLength(el.outerHTML);
    }
  }

  const routeScriptEl = doc.querySelector(`script[${ATTR_ROUTE_SCRIPT}]`);
  const attrRouteBytes =
    Number(routeScriptEl?.getAttribute('ae-route-bytes')) || 0;
  const rawRouteJsBytes =
    sysRouteJsBytes || attrRouteBytes || rawInlinedRouteJsBytes;

  const bridgeEl = doc.getElementById('__AE_BRIDGE__');
  const devPillEl = doc.getElementById('__ae_dev_pill__');
  const devPillScriptEl = doc.querySelector('script[src*="dev_pill.js"]');
  const diagBytes =
    Array.isArray(diagnostics) && diagnostics.length > 0
      ? utf8ByteLength(',"diagnostics":' + JSON.stringify(diagnostics))
      : 0;
  const rawDevOnlyBytes =
    (bridgeEl ? utf8ByteLength(bridgeEl.outerHTML) : 0) +
    (devPillEl ? utf8ByteLength(devPillEl.outerHTML) : 0) +
    (devPillScriptEl ? utf8ByteLength(devPillScriptEl.outerHTML) : 0) +
    diagBytes;

  const rawTotalBytes = utf8ByteLength(rawHtml);
  const rawRouteHtmlBytes = Math.max(
    0,
    rawTotalBytes -
      rawGlobalCssBytes -
      rawGlobalJsBytes -
      rawFrameworkInlineJsBytes -
      rawRouteCssBytes -
      rawInlinedRouteJsBytes -
      rawDevOnlyBytes,
  );
  const rawRouteBytes = rawRouteHtmlBytes + rawRouteCssBytes + rawRouteJsBytes;

  return {
    egressBytes: rawRouteBytes,
    routeHtmlBytes: rawRouteHtmlBytes,
    routeCssBytes: rawRouteCssBytes,
    routeJsBytes: rawRouteJsBytes,
    inlinedCssBytes: rawGlobalCssBytes,
    inlinedJsBytes: rawGlobalJsBytes,
    rawTotalBytes,
  };
}

function documentTrust(
  root: Element | null,
  system: Record<string, unknown>,
): boolean {
  if (root) {
    const aeTrusted =
      root.getAttribute(AE.ATTR_TRUSTED) ??
      root.getAttribute(`data-${AE.ATTR_TRUSTED}`);
    if (aeTrusted === 'true') return true;
    if (
      aeTrusted === 'false' ||
      root.getAttribute(AE.ATTR_DATA_SANDBOXED) === 'true'
    ) {
      return false;
    }
  }
  if (typeof system?.is_trusted === 'boolean') return system.is_trusted;
  if (typeof system?.trusted === 'boolean') return system.trusted;
  if (system?.sandboxed === true) return false;
  return false;
}

/**
 * The layout payload a route page describes. Trust comes from `X-Aether-Trust`
 * when the server sends it (with an explicit `0` overriding any markup) and
 * falls back to the pre-rendered document's `#ae-root[ae-trusted]` /
 * `__AE_SYSTEM__.is_trusted` on a static CDN response where the header is
 * absent. The route script is the `Link` header's, else the one the page's
 * inline script names.
 */
export function routeDocumentToPayload(
  html: string,
  res: Response,
  fallbackRoute: string,
): AetherLayoutPayload {
  const doc = parseInertDocument(html);
  const manifest = readJson(doc, AE.ID_MANIFEST) || {};
  const system = readJson(doc, AE.ID_SYSTEM) || {};
  const dynamicState = readJson(doc, AE.ID_STATE);
  const rawOfflineMode = readJson(doc, AE.ID_OFFLINE_MODE);
  const offlineMode =
    typeof rawOfflineMode === 'string' && rawOfflineMode
      ? rawOfflineMode
      : undefined;
  const root = doc.getElementById(AE.ID_ROOT);
  const routeHeader = res.headers?.get(AE.HEADER_ROUTE);

  const styleEl =
    doc.getElementById(AE.ID_STYLES) ??
    doc.querySelector(`link[${AE.ATTR_STYLES}], style[${AE.ATTR_STYLES}]`);
  const isStyleLink = styleEl?.tagName === 'LINK';
  const routeStyleUrls = Array.from(
    doc.head?.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"]') ?? [],
  )
    .filter((l) => l !== styleEl)
    .map((l) => l.getAttribute('href') || '')
    .filter(Boolean);
  // Companion scripts: the page's classic external scripts.
  const scriptUrls = Array.from(doc.body?.querySelectorAll('script[src]') ?? [])
    .filter((s) => s.getAttribute('type') !== 'module')
    .map((s) => s.getAttribute('src') || '')
    .filter(Boolean);
  const pluginUrls = Array.from(
    doc.head?.querySelectorAll<HTMLLinkElement>('link[rel="modulepreload"]') ??
      [],
  )
    .map((l) => l.getAttribute('href') || '')
    .filter((h) => h.includes('/plugins/'));

  const routeScriptEl = doc.querySelector(`script[${ATTR_ROUTE_SCRIPT}]`);
  const inlineRouteScript = routeScriptEl?.getAttribute(ATTR_ROUTE_SCRIPT);
  const routeScript =
    routeScriptFromLink(res) ||
    (isRouteScriptUrl(inlineRouteScript) ? inlineRouteScript : undefined);
  const sandboxScript =
    isRouteScriptUrl(system.sandbox_script) &&
    system.sandbox_script.endsWith('.sandbox.js')
      ? system.sandbox_script
      : undefined;

  const byteMetrics = computeDocumentByteMetrics(
    doc,
    html,
    Number(system.route_js_bytes) || 0,
    dynamicState?.diagnostics,
  );

  return {
    route: routeHeader
      ? normalizeRouteKey(routeHeader)
      : manifest.route || fallbackRoute,
    lfh: manifest.lfh,
    revalidate_seconds: manifest.revalidate_seconds,
    page_title: doc.title || undefined,
    html_content: root ? root.outerHTML : '',
    style_hash: styleEl?.getAttribute(AE.ATTR_STYLES) || undefined,
    style_url: isStyleLink
      ? styleEl?.getAttribute('href') || undefined
      : undefined,
    style_content:
      styleEl && !isStyleLink ? styleEl.textContent || undefined : undefined,
    route_style_urls: routeStyleUrls,
    js_hash:
      doc.getElementById(AE.ID_RUNTIME)?.getAttribute(AE.ATTR_HASH) ||
      undefined,
    dynamic_state: dynamicState,
    resources: readJson(doc, AE.ID_RESOURCES),
    fragments: deferredFragments(doc),
    script_urls: scriptUrls,
    plugin_urls: pluginUrls,
    route_script_url: routeScript,
    sandbox_script: sandboxScript,
    headers: res.headers,
    is_trusted: trustFromResponse(res, documentTrust(root, system)),
    etag: res.headers?.get('ETag') || undefined,
    offline_mode: offlineMode,
    html_lang:
      doc.documentElement?.getAttribute('lang') ||
      root?.getAttribute('lang') ||
      system.locale ||
      dynamicState?.sys?.locale ||
      undefined,
    html_dir:
      doc.documentElement?.getAttribute('dir') ||
      root?.getAttribute('dir') ||
      system.dir ||
      dynamicState?.sys?.dir ||
      undefined,
    locale:
      system.locale ||
      dynamicState?.sys?.locale ||
      doc.documentElement?.getAttribute('lang') ||
      undefined,
    messages:
      system.messages && typeof system.messages === 'object'
        ? system.messages
        : undefined,
    ...byteMetrics,
  };
}

/** Reads a verified route page response into its payload. */
export async function readRouteDocument(
  res: Response,
  fallbackRoute: string,
): Promise<AetherLayoutPayload> {
  const html = await res.text();
  return routeDocumentToPayload(html, res, fallbackRoute);
}

/**
 * Whether the page was rendered for another runtime than the one running.
 * Its route script was compiled against that runtime, so the only safe way
 * to show it is a full navigation.
 */
export function isForeignRuntime(payload: AetherLayoutPayload): boolean {
  const live = document
    .getElementById(AE.ID_RUNTIME)
    ?.getAttribute(AE.ATTR_HASH);
  return Boolean(payload.js_hash && live && payload.js_hash !== live);
}

/** Records that a route script URL has already been executed in this document. */
export function markRouteScriptExecuted(url: string | null | undefined): void {
  if (!isRouteScriptUrl(url)) return;
  const win = window as any;
  if (!win.__ae_executed_route_scripts) {
    win.__ae_executed_route_scripts = new Set<string>();
  }
  win.__ae_executed_route_scripts.add(url);
}

/** Whether a route script URL has already been executed in this document. */
export function isRouteScriptExecuted(url: string | null | undefined): boolean {
  if (!isRouteScriptUrl(url)) return false;
  const win = window as any;
  return Boolean(win.__ae_executed_route_scripts?.has(url));
}

/**
 * Each trusted route's `__ae_derive` (the compiler's derived state), by
 * route script URL. A route module publishes its derive function on the
 * shared `Aether.helpers` and runs once per document, so after a navigation
 * the helpers would hold the previous route's -- running on a page that
 * does not show its keys, or, on a revisit, in place of the route's own.
 * The kernel's `runDerive` runs whatever the helpers hold, so they are made
 * to hold the active route's and nothing else.
 */
function routeDerives(win: any): Map<string, unknown> {
  if (!win.__ae_route_derives) win.__ae_route_derives = new Map();
  return win.__ae_route_derives;
}

/**
 * Credits the derive function the landing page's inline route script left on
 * the helpers to that script's URL, once, before the first navigation
 * replaces it. (A landing page whose script URL is unknown is imported again
 * when revisited, which registers its function anew.)
 */
export function adoptLandingDerive(win: any): void {
  if (win.__ae_landing_derive_adopted || typeof document === 'undefined') {
    return;
  }
  win.__ae_landing_derive_adopted = true;
  const landing = document
    .querySelector(`script[${ATTR_ROUTE_SCRIPT}]`)
    ?.getAttribute(ATTR_ROUTE_SCRIPT);
  const fn = win.Aether?.helpers?.__ae_derive;
  if (isRouteScriptUrl(landing) && typeof fn === 'function') {
    routeDerives(win).set(landing, fn);
  }
  if (isRouteScriptUrl(landing)) {
    routeEntityBindings(win).set(landing, entityBindingsOf(win));
  }
}

/**
 * Each route's `useEntity` bindings (`window.__ae_entity_bindings`), by route
 * script URL. A route script registers them when it runs, which is once per
 * document, while every navigation clears the previous route's bindings
 * (spa.ts). Without this a revisited route's `entities.<name>` keys stayed
 * cleared and its text kept the values its cached markup was rendered with.
 */
function routeEntityBindings(win: any): Map<string, unknown[]> {
  if (!win.__ae_route_entity_bindings) {
    win.__ae_route_entity_bindings = new Map();
  }
  return win.__ae_route_entity_bindings;
}

/** The entity bindings the last route script published, or none. */
function entityBindingsOf(win: any): unknown[] {
  return Array.isArray(win.__ae_entity_bindings)
    ? win.__ae_entity_bindings.slice()
    : [];
}

/** Makes `url`'s entity bindings (or none) the registered ones. */
function activateRouteEntityBindings(win: any, url: string | null): void {
  const bindings = (url && routeEntityBindings(win).get(url)) || [];
  win.__ae_entity_bindings = bindings.slice();
  win.Aether?.registerEntityBindings?.(win.__ae_entity_bindings);
}

/** Makes `url`'s derive function (or none) the one the helpers hold. */
function activateRouteDerive(win: any, url: string | null): void {
  const helpers = win.Aether?.helpers;
  if (!helpers) return;
  const fn = url ? routeDerives(win).get(url) : undefined;
  if (typeof fn === 'function') helpers.__ae_derive = fn;
  else delete helpers.__ae_derive;
}

/**
 * Runs a fetched route's code: imports its route script (expressions and, on
 * a trusted route, the module), and has the sandbox frame load its sandbox
 * script. A module import runs once per URL; the script only defines, so a
 * route visited again already has its definitions. The route's derived state
 * becomes the only one that runs (`activateRouteDerive`), and is brought up
 * to the current state; its entity bindings are registered again
 * (`activateRouteEntityBindings`).
 */
export async function runRouteScripts(
  payload: AetherLayoutPayload,
): Promise<void> {
  const win = window as any;
  adoptLandingDerive(win);
  if (payload.plugin_urls?.length) {
    await Promise.all(
      payload.plugin_urls.map((u) =>
        import(/* @vite-ignore */ u).catch(() => {}),
      ),
    );
  }
  const routeScript = isRouteScriptUrl(payload.route_script_url)
    ? payload.route_script_url
    : null;
  if (routeScript && !isRouteScriptExecuted(routeScript)) {
    // Whatever derive function the helpers hold is another route's.
    if (win.Aether?.helpers) delete win.Aether.helpers.__ae_derive;
    try {
      await import(/* @vite-ignore */ routeScript);
      markRouteScriptExecuted(routeScript);
    } catch (err) {
      console.error(`❌ [Aether SPA] Route script ${routeScript} failed:`, err);
    }
    routeDerives(win).set(routeScript, win.Aether?.helpers?.__ae_derive);
    routeEntityBindings(win).set(routeScript, entityBindingsOf(win));
  }
  activateRouteDerive(win, routeScript);
  activateRouteEntityBindings(win, routeScript);
  win.Aether?._runDerive?.();
  // A route without a sandbox script must not have the page's state changes
  // forwarded to the previous route's sandboxed derivation, nor have that
  // route reactivated by a reload after the frame is torn down.
  if (!isRouteScriptUrl(payload.sandbox_script) && win.Aether?.sandbox) {
    win.Aether.sandbox.derives = false;
    win.Aether.sandbox.currentRoute = null;
  }
  if (isRouteScriptUrl(payload.sandbox_script)) {
    if (typeof win.Aether?.loadSandboxRouteScript !== 'function') {
      // Resolved by the page's import map at run time, never by the bundler.
      const sandboxModule = 'aether/plugins/sandbox';
      await import(/* @vite-ignore */ sandboxModule).catch(() => {});
    }
    const load = win.Aether?.loadSandboxRouteScript;
    if (typeof load === 'function') {
      Promise.resolve(load(payload.sandbox_script)).catch((err: any) => {
        setTimeout(() => {
          throw err;
        });
      });
    } else {
      setTimeout(() => {
        throw new Error(
          "[Aether Security] This route's script must run in the sandbox, but the sandbox runtime is not loaded; it was not run.",
        );
      });
    }
  }
}
