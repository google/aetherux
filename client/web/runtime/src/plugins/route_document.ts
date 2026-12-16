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
import {trustedHTML, trustedScriptURL} from '../trusted_types';
import {
  AetherLayoutPayload,
  SlotFragment,
  appAssetUrl,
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
export const PLUGIN_SCRIPTS_URL_PREFIX = '/_aether/scripts/plugins/';
export const ATTR_ROUTE_SCRIPT = 'ae-route-script';

/**
 * [ROUTE_SCRIPTS_URL_PREFIX] under the app's base path: where this page's
 * route scripts are served (the SSR's `route_script_url`).
 */
export function routeScriptsUrlPrefix(): string {
  return appAssetUrl(ROUTE_SCRIPTS_URL_PREFIX);
}

/**
 * [PLUGIN_SCRIPTS_URL_PREFIX] under the app's base path: where classic lazy
 * plugin chunks (`url_style = "html"`) are served.
 */
export function pluginScriptsUrlPrefix(): string {
  return appAssetUrl(PLUGIN_SCRIPTS_URL_PREFIX);
}

/**
 * The URL of `route`'s page: the URL the address bar shows for it
 * (`resolveBasePathTarget`: under the app's base path, and `<route>.html` on a
 * plain static host). The page is fetched where it is shown, so a static host
 * serves the file and the server renders the route.
 */
export function routeDocumentUrl(route: string): string {
  const path = (route || '/').split(/[?#]/)[0].replace(/\.(html|json)$/, '');
  const normalized = path.startsWith('/') ? path : `/${path}`;
  return resolveBasePathTarget(normalized);
}

/**
 * Fetches a route document at `docFetchUrl` ([routeDocumentUrl], one request:
 * the explicit page URL needs no fallback on a static host).
 */
export async function fetchRouteDocument(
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
  return fetchFn(docFetchUrl, init);
}

/** Whether `url` is a route script (or route sandbox script) URL. */
export function isRouteScriptUrl(
  url: string | null | undefined,
): url is string {
  return (
    typeof url === 'string' &&
    url.startsWith(routeScriptsUrlPrefix()) &&
    url.endsWith('.js') &&
    !url.includes('..') &&
    !/[?#\\]/.test(url)
  );
}

/** Whether `url` is a built-in lazy plugin script URL under this app's base path. */
export function isPluginScriptUrl(
  url: string | null | undefined,
): url is string {
  return (
    typeof url === 'string' &&
    url.startsWith(pluginScriptsUrlPrefix()) &&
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
  // Under `url_style = "html"`, SSR emits classic `<script src defer>` tags in
  // `<head>` for lazy IIFE runtime plugins instead of `modulepreload` links.
  // Keep them separate from body `script_urls` so companion scripts remain gated
  // on route trust while runtime plugins load for both trusted and untrusted routes.
  const pluginScriptUrls = Array.from(
    doc.head?.querySelectorAll('script[src]') ?? [],
  )
    .filter((s) => s.getAttribute('type') !== 'module')
    .map((s) => s.getAttribute('src') || '')
    .filter(isPluginScriptUrl);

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
    plugin_script_urls: pluginScriptUrls,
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

interface RouteScriptWindow {
  origin?: string;
  location?: {readonly origin?: string};
  document?: Document;
  Aether?: {
    helpers?: Record<string, unknown>;
    routeScriptsInFlight?: number;
    _runDerive?: () => void;
    registerEntityBindings?: (bindings: unknown[]) => void;
    loadSandboxRouteScript?: (url: string) => unknown;
    sandbox?: {derives: boolean; currentRoute: string | null};
  };
  __ae_executed_route_scripts?: Set<string>;
  __ae_landing_derive_adopted?: boolean;
  __ae_route_derives?: Map<string, unknown>;
  __ae_route_helpers?: Map<string, Record<string, unknown>>;
  __ae_route_entity_bindings?: Map<string, unknown[]>;
  __ae_entity_bindings?: unknown[];
}

function executedRouteScripts(win: RouteScriptWindow): Set<string> {
  if (!win.__ae_executed_route_scripts) {
    win.__ae_executed_route_scripts = new Set<string>();
  }
  return win.__ae_executed_route_scripts;
}

/** Records that a route script URL has already been executed in this document. */
export function markRouteScriptExecuted(url: string | null | undefined): void {
  if (!isRouteScriptUrl(url)) return;
  if (typeof window === 'undefined') return;
  executedRouteScripts(window as unknown as RouteScriptWindow).add(url);
}

/** Whether a route script URL has already been executed in this document. */
export function isRouteScriptExecuted(url: string | null | undefined): boolean {
  if (!isRouteScriptUrl(url)) return false;
  if (typeof window === 'undefined') return false;
  const win = window as unknown as RouteScriptWindow;
  return Boolean(win.__ae_executed_route_scripts?.has(url));
}

/**
 * Preloads a route module via `<link rel="modulepreload">` so the browser
 * fetches and compiles it alongside the document body without evaluating its
 * top-level effects before swap time.
 */
export function preloadRouteScript(url: string | null | undefined): void {
  if (!isRouteScriptUrl(url) || isRouteScriptExecuted(url)) return;
  const win =
    typeof window !== 'undefined'
      ? (window as unknown as RouteScriptWindow)
      : undefined;
  if (win?.origin === 'null' || win?.location?.origin === 'null') return;
  const doc =
    win?.document ?? (typeof document !== 'undefined' ? document : undefined);
  if (!doc?.head) return;
  const alreadyPreloaded = Array.from(
    doc.head.querySelectorAll('link[rel="modulepreload"]'),
  ).some((l) => l.getAttribute('href') === url);
  if (alreadyPreloaded) return;
  const link = doc.createElement('link');
  link.rel = 'modulepreload';
  link.href = url;
  doc.head.appendChild(link);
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
function routeDerives(win: RouteScriptWindow): Map<string, unknown> {
  if (!win.__ae_route_derives) win.__ae_route_derives = new Map();
  return win.__ae_route_derives;
}

/**
 * Each trusted route's published `Aether.helpers` entries (other than
 * `__ae_derive`), by route script URL. Isolates hoisted canvas callbacks,
 * mount wrappers, and same-named helper functions across SPA route visits.
 */
function routeHelpers(
  win: RouteScriptWindow,
): Map<string, Record<string, unknown>> {
  if (!win.__ae_route_helpers) win.__ae_route_helpers = new Map();
  return win.__ae_route_helpers;
}

function clearCompilerHelpers(win: RouteScriptWindow): void {
  const helpers = win.Aether?.helpers;
  if (!helpers) return;
  for (const key of Object.keys(helpers)) {
    if (key.startsWith('__ae_')) delete helpers[key];
  }
}

function recordRouteHelpers(
  win: RouteScriptWindow,
  url: string,
  before: Record<string, unknown>,
): void {
  const helpers = win.Aether?.helpers;
  const own: Record<string, unknown> = {};
  if (helpers) {
    for (const key of Object.keys(helpers)) {
      if (key === '__ae_derive') continue;
      if (
        !Object.prototype.hasOwnProperty.call(before, key) ||
        helpers[key] !== before[key]
      ) {
        own[key] = helpers[key];
      }
    }
  }
  routeHelpers(win).set(url, own);
}

/**
 * Credits the derive function and helpers the landing page's inline route
 * script left on `Aether.helpers` to that script's URL, once, before the first
 * navigation replaces them, and marks that script executed so revisiting the
 * landing route restores its definitions instead of re-importing a cached ES
 * module no-op.
 */
export function adoptLandingDerive(win: unknown): void {
  const w = win as RouteScriptWindow | null | undefined;
  if (!w) return;
  const doc =
    w.document ?? (typeof document !== 'undefined' ? document : undefined);
  if (w.__ae_landing_derive_adopted || !doc) {
    return;
  }
  w.__ae_landing_derive_adopted = true;
  const landing = doc
    .querySelector(`script[${ATTR_ROUTE_SCRIPT}]`)
    ?.getAttribute(ATTR_ROUTE_SCRIPT);
  if (!isRouteScriptUrl(landing)) return;
  executedRouteScripts(w).add(landing);
  const fn = w.Aether?.helpers?.__ae_derive;
  if (typeof fn === 'function') {
    routeDerives(w).set(landing, fn);
  }
  recordRouteHelpers(w, landing, {});
  routeEntityBindings(w).set(landing, entityBindingsOf(w));
}

/**
 * Each route's `useEntity` bindings (`window.__ae_entity_bindings`), by route
 * script URL. A route script registers them when it runs, which is once per
 * document, while every navigation clears the previous route's bindings
 * (spa.ts). Without this a revisited route's `entities.<name>` keys stayed
 * cleared and its text kept the values its cached markup was rendered with.
 */
function routeEntityBindings(win: RouteScriptWindow): Map<string, unknown[]> {
  if (!win.__ae_route_entity_bindings) {
    win.__ae_route_entity_bindings = new Map();
  }
  return win.__ae_route_entity_bindings;
}

/** The entity bindings the last route script published, or none. */
function entityBindingsOf(win: RouteScriptWindow): unknown[] {
  return Array.isArray(win.__ae_entity_bindings)
    ? win.__ae_entity_bindings.slice()
    : [];
}

/** Makes `url`'s entity bindings (or none) the registered ones. */
function activateRouteEntityBindings(
  win: RouteScriptWindow,
  url: string | null,
): void {
  const bindings = (url && routeEntityBindings(win).get(url)) || [];
  win.__ae_entity_bindings = bindings.slice();
  win.Aether?.registerEntityBindings?.(win.__ae_entity_bindings);
}

/** Makes `url`'s helpers and derive function (or none) the active ones. */
function activateRouteHelpers(
  win: RouteScriptWindow,
  url: string | null,
): void {
  const helpers = win.Aether?.helpers;
  if (!helpers) return;
  clearCompilerHelpers(win);
  const saved = url ? routeHelpers(win).get(url) : undefined;
  if (saved) {
    Object.assign(helpers, saved);
  }
  const fn = url ? routeDerives(win).get(url) : undefined;
  if (typeof fn === 'function') helpers.__ae_derive = fn;
  else delete helpers.__ae_derive;
}

const inFlightScriptPromises = new Map<string, Promise<void>>();
const loadedScriptChunks = new Set<string>();

/** Loads a classic same-origin script chunk at most once per page. */
export function ensureScriptLoaded(url: string): Promise<void> {
  if (!url || typeof url !== 'string' || loadedScriptChunks.has(url))
    return Promise.resolve();
  if (inFlightScriptPromises.has(url)) return inFlightScriptPromises.get(url)!;

  const promise = new Promise<void>((resolve) => {
    const escaped =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(url)
        : url.replace(/["\\]/g, '\\$&');
    if (document.querySelector(`script[src="${escaped}"]`)) {
      loadedScriptChunks.add(url);
      resolve();
      return;
    }

    const script = document.createElement('script');
    try {
      script.src = trustedScriptURL(url);
    } catch (err) {
      // Cross-origin: script-src 'self' would block it anyway.
      console.debug('❌ [Aether SPA] Refused script chunk: %s', url, err);
      inFlightScriptPromises.delete(url);
      resolve();
      return;
    }
    script.async = true;
    const finish = () => {
      loadedScriptChunks.add(url);
      inFlightScriptPromises.delete(url);
      resolve();
    };
    script.onload = finish;
    script.onerror = () => {
      console.debug('❌ [Aether SPA] Failed to load script chunk: %s', url);
      inFlightScriptPromises.delete(url);
      resolve();
    };
    document.head.appendChild(script);
  });

  inFlightScriptPromises.set(url, promise);
  return promise;
}

/**
 * Imports a fetched route's plugin chunks and route script, and makes the
 * route's helpers, derived state, and entity bindings the active ones.
 */
async function importRouteCode(
  win: RouteScriptWindow,
  payload: AetherLayoutPayload,
): Promise<void> {
  const pluginLoads: Promise<unknown>[] = [];
  if (payload.plugin_urls?.length) {
    pluginLoads.push(
      ...payload.plugin_urls.map((u) =>
        import(/* @vite-ignore */ u).catch(() => {}),
      ),
    );
  }
  if (payload.plugin_script_urls?.length) {
    pluginLoads.push(
      ...payload.plugin_script_urls
        .filter(isPluginScriptUrl)
        .map(ensureScriptLoaded),
    );
  }
  if (pluginLoads.length) {
    await Promise.all(pluginLoads);
  }
  const routeScript = isRouteScriptUrl(payload.route_script_url)
    ? payload.route_script_url
    : null;
  if (routeScript && !executedRouteScripts(win).has(routeScript)) {
    // Strip previous routes' compiler-emitted helpers and derive before import.
    clearCompilerHelpers(win);
    const beforeHelpers = {...(win.Aether?.helpers ?? {})};
    try {
      await import(/* @vite-ignore */ routeScript);
      executedRouteScripts(win).add(routeScript);
      routeDerives(win).set(routeScript, win.Aether?.helpers?.__ae_derive);
      recordRouteHelpers(win, routeScript, beforeHelpers);
      routeEntityBindings(win).set(routeScript, entityBindingsOf(win));
    } catch (err) {
      console.error(`❌ [Aether SPA] Route script ${routeScript} failed:`, err);
    }
  }
  activateRouteHelpers(win, routeScript);
  activateRouteEntityBindings(win, routeScript);
  win.Aether?._runDerive?.();
}

/**
 * Runs a fetched route's code: imports its route script (expressions and, on
 * a trusted route, the module), and has the sandbox frame load its sandbox
 * script. A module import runs once per URL; the script only defines, so a
 * route visited again already has its definitions. The route's helpers and
 * derived state become the only ones active (`activateRouteHelpers`), and
 * derived state is brought up to the current state; its entity bindings are
 * registered again (`activateRouteEntityBindings`).
 *
 * `Aether.routeScriptsInFlight` counts the runs between importing the route's
 * plugin chunks and activating its route script. A lazy plugin chunk hydrates
 * the page as soon as it lands (aether.ts `hydrateLatePlugin`), before the
 * route script that defines the page's helpers has run, so a plugin that finds
 * a helper missing while this is non-zero waits for the hydration that follows
 * instead of reporting it.
 */
export async function runRouteScripts(
  payload: AetherLayoutPayload,
): Promise<void> {
  const win = window as unknown as RouteScriptWindow;
  adoptLandingDerive(win);
  const aether = win.Aether;
  if (aether) {
    aether.routeScriptsInFlight =
      (Number(aether.routeScriptsInFlight) || 0) + 1;
  }
  try {
    await importRouteCode(win, payload);
  } finally {
    if (aether)
      aether.routeScriptsInFlight = Math.max(
        0,
        (Number(aether.routeScriptsInFlight) || 0) - 1,
      );
  }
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
