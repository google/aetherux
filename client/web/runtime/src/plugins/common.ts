import {appAssetUrl, appBasePath, appUrlStyle} from '../app_base';
import {AE} from '../constants';
import type {
  DateTimeFormatOptions,
  I18nFormattedArg,
  I18nMessage,
  I18nPlural,
  I18nToken,
  NumberFormatOptions,
} from '../i18n_format';
import {displayUrl} from '../route_url';

// Build define: true only in production builds where every route is trusted
// (see `ALL_ROUTES_TRUSTED` in the runtime build plan). Untrusted-route guards
// test it inline so those builds drop the guard code entirely.
declare const ALL_ROUTES_TRUSTED: boolean;

export {appAssetUrl, appBasePath, appUrlStyle};
export type {
  DateTimeFormatOptions,
  I18nFormattedArg,
  I18nMessage,
  I18nPlural,
  I18nToken,
  NumberFormatOptions,
};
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

// client/web/runtime/src/plugins/common.ts
// Shared interfaces, DOM helpers, and clean state utilities for Aether plugins.

export type FragmentTiming = 'immediate' | 'deferred';

export interface SlotFragment {
  slot_id: string;
  html_content: string;
  timing?: FragmentTiming;
  expressions?: string;
  repeater_key?: string;
}

export interface AetherLayoutPayload {
  route?: string;
  lfh?: string;
  page_title?: string;
  html_content?: string;
  html_hash?: string;
  style_content?: string;
  style_hash?: string;
  style_url?: string;
  route_style_urls?: string[];
  css_url?: string;
  css_hash?: string;
  js_content?: string;
  js_hash?: string;
  expressions?: string;
  dynamic_state?: Record<string, any> | string;
  fragments?: SlotFragment[];
  telemetry?: any;
  headers?: any;
  script_urls?: string[];
  transition?: string;
  revalidate_seconds?: number;
  /**
   * The route's trust decision. Set by the runtime from the `HEADER_TRUST`
   * response header of the fetch that produced the payload (or from the root
   * element of the server-rendered document for the initial route); a value
   * carried in the body or in cached markup is never read.
   */
  is_trusted?: boolean;
  /** The `ETag` the server sent with the payload; replayed as `If-None-Match`. */
  etag?: string;
  /** "eager" | "lazy" when the route opts into offline caching; absent for "none". */
  offline_mode?: string;
  diagnostics?: any[];
  /** The route's resource specs (`__AE_RESOURCES__`). */
  resources?: any;
  /** The route script to import (`routes/<route>.<hash>.js`). */
  route_script_url?: string;
  /** An untrusted route's sandbox script, loaded by the sandbox frame. */
  sandbox_script?: string;
  /** Lazy plugin chunks (`/_aether/scripts/plugins/...`) preloaded by the route. */
  plugin_urls?: string[];
  /** Classic lazy plugin scripts (`/_aether/scripts/plugins/...`) emitted in `<head>` under `url_style = "html"`. */
  plugin_script_urls?: string[];
  /** Raw UTF-8 byte length of the route payload (route HTML + route CSS + route JS). */
  egressBytes?: number;
  /** Raw UTF-8 byte length of the route HTML (excluding CSS, JS, and dev overhead). */
  routeHtmlBytes?: number;
  /** Raw UTF-8 byte length of route-specific `<style>` tags. */
  routeCssBytes?: number;
  /** Raw UTF-8 byte length of route-specific `<script ae-route-script>` tags. */
  routeJsBytes?: number;
  /** Raw UTF-8 byte length of inlined global `<style ae-styles>` tags. */
  inlinedCssBytes?: number;
  /** Raw UTF-8 byte length of inlined global runtime/bootstrap `<script>` tags. */
  inlinedJsBytes?: number;
  /** Raw UTF-8 byte length of the entire fetched route document. */
  rawTotalBytes?: number;
  /** Effective `<html lang>` attribute of the fetched route document. */
  html_lang?: string;
  /** Effective `<html dir>` attribute (`ltr` | `rtl`) of the fetched route document. */
  html_dir?: string;
  /** Negotiated app locale (`__AE_SYSTEM__.locale`) of the fetched route document. */
  locale?: string;
  /** Pre-parsed localized message ASTs (`__AE_SYSTEM__.messages`) for the route. */
  messages?: Record<string, I18nMessage>;
}

export interface CacheEntry {
  route: string;
  payload: AetherLayoutPayload;
  timestamp: number;
  lfh: string;
  styleHash: string;
  isComplete?: boolean;
  reader?: any;
  offlineSynced?: boolean;
}

let isBatteryLow = false;
let batteryInitialized = false;

/**
 * Consolidated gate for background radio & speculative network operations.
 * Returns false if:
 * 1. Device is offline (navigator.onLine === false)
 * 2. Device is on Low Battery (< 20% unplugged)
 * 3. User enabled Data Saver (Save-Data header or prefers-reduced-data)
 * 4. Cellular connection is 2G or slow-2G
 */
export function isBackgroundActivityPermitted(): boolean {
  if (typeof navigator === 'undefined') return true;
  if (!navigator.onLine) return false;

  if (!batteryInitialized) {
    batteryInitialized = true;
    if (typeof (navigator as any).getBattery === 'function') {
      (navigator as any)
        .getBattery()
        .then((battery: any) => {
          const update = () => {
            isBatteryLow = !battery.charging && battery.level <= 0.2;
          };
          update();
          battery.addEventListener('levelchange', update);
          battery.addEventListener('chargingchange', update);
        })
        .catch(() => {});
    }
  }

  // 1. Battery Saver check
  if (isBatteryLow) return false;

  // 2. Data Saver & Cellular 2G check
  const conn =
    (navigator as any).connection ||
    (navigator as any).mozConnection ||
    (navigator as any).webkitConnection;

  if (conn) {
    if (conn.saveData === true) return false;
    if (conn.effectiveType === '2g' || conn.effectiveType === 'slow-2g')
      return false;
  }

  // 3. CSS Reduced Data check
  if (
    typeof window !== 'undefined' &&
    window.matchMedia?.('(prefers-reduced-data: reduce)').matches
  ) {
    return false;
  }

  return true;
}

export interface AetherResourceSpec {
  id: string;
  fetchUrl: string;
  fetchUrlExpr?: string;
  enabledExpr?: string;
  staleTimeMs?: number;
  revalidateOnFocus?: boolean;
  loadingKey?: string;
  errorKey?: string;
  tags?: string[];
  enabled?: boolean;
  appendKey?: string;
  cursorKey?: string;
  pageSize?: number;
  maxRetries?: number;
  retryBackoffMs?: number;
  persistMode?: string | number;
}

export function registerPlugin(name: string, instance: any): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins[name] = instance;
}

export interface PluginContext {
  root: Node;
  evalExpr: (expr: string, ctx?: Record<string, any>) => any;
  updateTextNode: (node: Node, val: any) => void;
  executeAction: (
    actionInput: string | Record<string, any> | Array<Record<string, any>>,
    element?: HTMLElement,
  ) => boolean;
  applyStateUpdate: (stateDelta: Record<string, unknown>) => void;
}

/**
 * Traverses upwards from an element looking for the specified attribute name,
 * stopping at document.body or document.documentElement.
 */
export function findClosestAttr(
  el: HTMLElement | null,
  attrName: string,
): string | null {
  let curr = el;
  while (curr && curr !== document.body && curr !== document.documentElement) {
    const val = curr.getAttribute(attrName);
    if (val !== null) return val;
    curr = curr.parentElement;
  }
  return null;
}

/** An absolute URL scheme (`https:`, `javascript:`, ...) at the start of a string. */
const SCHEME_PREFIX_RE = /^[a-zA-Z][a-zA-Z0-9+.-]*:/;
/** ASCII whitespace on both ends: the set `trim_route_whitespace` uses in the SSR. */
const ROUTE_TRIM_RE = /^[ \t\n\r\x0b\x0c]+|[ \t\n\r\x0b\x0c]+$/g;
/** A control byte or a backslash never names a route. */
const ROUTE_CONTROL_RE = /[\x00-\x1f\x7f\\]/;
/** `ROUTE_EXTENSIONS` in the SSR (client/web/ssr/src/route.rs), same order. */
const ROUTE_EXTENSIONS = [
  '.tsx',
  '.jsx',
  '.kt',
  '.kts',
  '.html',
  '.htm',
  '.md',
  '.json',
  '.pb',
];

/**
 * Normalizes route path strings by resolving dot segments (., ..), stripping extensions, hashes, and query params.
 *
 * Returns '' -- a key nothing is stored under -- for input that does not name
 * a route on this origin: a protocol-relative URL (`//host/x`), an absolute
 * URL of another origin (or of any origin when there is no window), a
 * backslash or a control byte. A same-origin absolute URL is reduced to its
 * path. Callers that navigate or fetch treat '' as "do nothing".
 */
export function effectiveOrigin(): string {
  if (typeof window === 'undefined') return '';
  const locOrigin = window.location?.origin;
  if (locOrigin && locOrigin !== 'null') return locOrigin;
  try {
    const base =
      (typeof document !== 'undefined' && document.baseURI) ||
      window.location?.href ||
      '';
    if (base) {
      const u = new URL(base);
      if (u.protocol === 'http:' || u.protocol === 'https:') return u.origin;
    }
  } catch (_) {}
  return '';
}

/**
 * Normalizes a route path or same-origin URL into a canonical route key.
 */
export function normalizeRouteKey(route: string): string {
  if (!route) return '/index';
  let key = String(route).replace(ROUTE_TRIM_RE, '');
  if (!key) return '/index';
  if (ROUTE_CONTROL_RE.test(key)) return '';
  if (SCHEME_PREFIX_RE.test(key)) {
    const origin = effectiveOrigin();
    if (!origin) return '';
    try {
      const url = new URL(key);
      if (url.origin !== origin) return '';
      key = url.pathname;
    } catch (_) {
      return '';
    }
  }
  if (key.startsWith('//')) return '';
  if (key.includes('?')) key = key.split('?')[0];
  if (key.includes('#')) key = key.split('#')[0];
  for (const ext of ROUTE_EXTENSIONS) {
    if (key.endsWith(ext)) {
      key = key.slice(0, -ext.length);
    }
  }

  // POSIX relative dot-segment collapsing
  const isAbsolute = key.startsWith('/');
  const segments = key.split('/').filter(Boolean);
  const resolved: string[] = [];
  for (const seg of segments) {
    if (seg === '.') continue;
    if (seg === '..') {
      resolved.pop();
    } else {
      resolved.push(seg);
    }
  }
  let normalized = resolved.join('/');
  if (isAbsolute || normalized.length > 0) {
    normalized = '/' + normalized;
  }
  if (normalized === '/' || normalized === '') return '/index';
  return normalized;
}

/** Locale URL prefix config (`i18n.url_strategy: "prefix"`) from `__AE_SYSTEM__`. */
export interface LocalePrefixConfig {
  locales: string[];
  default: string;
  prefix_default: boolean;
}

export function localePrefixConfig(): LocalePrefixConfig | null {
  if (typeof window === 'undefined') return null;
  const cfg = (window as any).Aether?.sys?.localePrefix;
  return cfg && Array.isArray(cfg.locales) && cfg.locales.length > 1
    ? (cfg as LocalePrefixConfig)
    : null;
}

const INTERNAL_AETHER_PATH_RE =
  /^\/_aether(?:\/(?:layout|api|dev|scripts|styles|bundles|icons|dict|native_views|studio|healthz|readyz)(?:\/|$)|$)/;

/**
 * The base path a locale prefix follows in `path`: the app's base path
 * ([appBasePath], `/apps/demo` on a static host) when `path` is under it,
 * else the legacy `/_aether` showcase base when `path` is under that, else
 * `''` (the prefix starts the path).
 */
function localeBaseOf(path: string): string {
  for (const base of [appBasePath(), '/_aether']) {
    if (base && (path === base || path.startsWith(`${base}/`))) return base;
  }
  return '';
}

/**
 * `path` without its base path ([localeBaseOf]): the app route as written,
 * `/` for the base itself (`/apps/demo/jsx/a.html` -> `/jsx/a.html`).
 */
export function stripAppBase(path: string): string {
  return path.slice(localeBaseOf(path).length) || '/';
}

/**
 * Splits a leading supported-locale segment, after any base path, off `path`
 * (`/es/docs` -> `['es', '/docs']`, `/_aether/es/docs` -> `['es', '/_aether/docs']`,
 * `/apps/demo/es/docs.html` -> `['es', '/apps/demo/docs.html']` under the base
 * path `/apps/demo`); `[null, path]` when there is none.
 */
export function splitLocalePrefix(path: string): [string | null, string] {
  const cfg = localePrefixConfig();
  if (!cfg) return [null, path];
  const base = localeBaseOf(path);
  const m = /^\/([A-Za-z0-9_-]+)(\/.*)?$/.exec(path.slice(base.length));
  if (!m) return [null, path];
  const seg = m[1].replace(/_/g, '-').toLowerCase();
  const loc = cfg.locales.find((l) => l.toLowerCase() === seg);
  if (!loc) return [null, path];
  return [loc, `${base}${m[2] || (base ? '' : '/')}`];
}

/**
 * The public path of `route` in `locale` under the prefix strategy: the
 * locale segment goes right after any base path (`/apps/demo/docs.html` ->
 * `/apps/demo/es/docs.html`).
 */
export function localizedPath(route: string, locale: string): string {
  const cfg = localePrefixConfig();
  if (!cfg || !locale || (locale === cfg.default && !cfg.prefix_default)) {
    return route;
  }
  const base = localeBaseOf(route);
  const rest = route.slice(base.length);
  if (rest === '' || rest === '/') {
    // The base's own index keeps its trailing slash (`/apps/demo/` ->
    // `/apps/demo/es/`, the directory a static host serves), as before for
    // the root and the legacy `/_aether` base.
    return rest && base && base !== '/_aether'
      ? `${base}/${locale}/`
      : `${base}/${locale}`;
  }
  return `${base}/${locale}${rest}`;
}

/**
 * Routes in the AetherUX showcase that are permanently English/LTR (Studio,
 * Home, and Tutorial lessons 00–16). Navigating or prefetching to these routes
 * from Lesson 17 must not carry Lesson 17's locale prefix or `?lang=` override.
 * Tested against the path without its base path or `.html` page extension.
 */
const UNLOCALIZED_TUTORIAL_ROUTE_RE =
  /^\/(?:index|studio|debug|dev_menu|error|(?:jsx|compose|swiftui|flutter)\/(?:0\d_|1[0-6]_)[^/?#]+)(?:\/|$|[?#])/;

/** Whether `path` (under any base path, clean or `.html`) is one of those. */
function isUnlocalizedTutorialRoute(path: string): boolean {
  return UNLOCALIZED_TUTORIAL_ROUTE_RE.test(
    stripAppBase(path).replace(/\.html(?=$|[?#])/, ''),
  );
}

/**
 * Keeps the current page's locale prefix on an internal navigation target:
 * on `/es/docs`, `navigate('/pricing')` goes to `/es/pricing` (and on
 * `/apps/demo/es/docs.html`, `/apps/demo/pricing.html` to
 * `/apps/demo/es/pricing.html`). Targets that already carry a locale prefix,
 * external URLs, hashes and internal `/_aether/` framework endpoints are
 * unchanged.
 */
export function localizeHref(target: string): string {
  if (typeof window === 'undefined' || !localePrefixConfig()) return target;
  const trimmed = String(target ?? '').trim();
  const base = appBasePath();
  if (
    !trimmed.startsWith('/') ||
    trimmed.startsWith('//') ||
    INTERNAL_AETHER_PATH_RE.test(trimmed) ||
    (base &&
      trimmed.startsWith(`${base}/`) &&
      INTERNAL_AETHER_PATH_RE.test(trimmed.slice(base.length)))
  ) {
    return target;
  }
  const [current] = splitLocalePrefix(window.location?.pathname || '/');
  if (!current) return target;
  const cut = trimmed.search(/[?#]/);
  const path = cut === -1 ? trimmed : trimmed.slice(0, cut);
  const tail = cut === -1 ? '' : trimmed.slice(cut);
  if (splitLocalePrefix(path)[0] || isUnlocalizedTutorialRoute(path)) {
    return target;
  }
  return localizedPath(path, current) + tail;
}

/**
 * A bare relative route (`01_lesson`, `./a`, `../b`) as an `<a href>` would
 * resolve it: against the current page's folder (`/_aether/swiftui/00_hub` +
 * `01_lesson` -> `/_aether/swiftui/01_lesson`). Compile-time literals are
 * already absolute; this covers targets computed at runtime
 * (`router.push(lesson.route)`). Anything that is not a plain path (absolute,
 * scheme, `#`/`?`, expression payloads) is returned unchanged.
 */
export function resolveRelativeRoute(target: string, pathname: string): string {
  if (!/^(?:\.{1,2}\/)*[\w~%-][\w.~%/-]*(?:[?#].*)?$/.test(target)) {
    return target;
  }
  const cut = target.search(/[?#]/);
  const path = cut === -1 ? target : target.slice(0, cut);
  const tail = cut === -1 ? '' : target.slice(cut);
  const segments = pathname.split('/').slice(0, -1);
  for (const seg of path.split('/')) {
    if (seg === '..') {
      if (segments.length > 1) segments.pop();
    } else if (seg !== '.' && seg !== '') {
      segments.push(seg);
    }
  }
  const joined = segments.join('/');
  return `${joined.startsWith('/') ? joined : `/${joined}`}${tail}`;
}

/**
 * The URL a navigation target loads and the address bar shows: relative
 * targets resolved against the page, then `aether_common::route_url`'s
 * `display_url` under [appBasePath] in [appUrlStyle] (`/site/studio` clean,
 * `/site/studio.html` on a plain static host). The page is fetched at this
 * same URL, so it works wherever the address bar's URL does. Idempotent, so a
 * link the bundler already resolved is left as it is.
 */
export function resolveBasePathTarget(rawTarget: string): string {
  if (!rawTarget || typeof window === 'undefined') return rawTarget;
  const pathname = window.location?.pathname || '';
  const trimmed = rawTarget.trim();
  // An in-page `<Router>` route (`router.push('/details')` or
  // `router.push('details')`) stays as written: it switches the sub-route in
  // place, so it never becomes a page URL under the app's base path.
  if (trimmed && typeof document !== 'undefined') {
    const cleanRouteAttr = trimmed.split(/[?#]/)[0];
    const escapedAttr =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(cleanRouteAttr)
        : cleanRouteAttr.replace(/["\\]/g, '\\$&');
    if (
      document.querySelector(
        `[${AE.ATTR_ROUTER}] [${AE.ATTR_ROUTE}="${escapedAttr}"]`,
      )
    ) {
      return rawTarget;
    }
  }
  const resolved = pathname ? resolveRelativeRoute(trimmed, pathname) : trimmed;
  if (!resolved.startsWith('/') || resolved.startsWith('//')) {
    return resolved === trimmed ? rawTarget : resolved;
  }
  const base = appBasePath();
  const style = appUrlStyle();
  if (!base && style === 'clean') {
    return resolved === trimmed ? rawTarget : resolved;
  }
  // Under a clean base path, the root is its index page and the base itself
  // is left as it is, as before.
  if (style === 'clean' && base) {
    if (resolved === '/') return `${base}/index`;
    if (resolved === base) return resolved === trimmed ? rawTarget : resolved;
  }
  return displayUrl(resolved, base, style);
}

/**
 * The files `url_base::page_link` links as they are rather than as routes:
 * `STATIC_ASSET_EXTENSIONS` (common/src/route.rs) less the pages.
 */
const STATIC_ASSET_PATH_RE =
  /\.(?:png|jpe?g|gif|webp|avif|svg|ico|css|m?js|wasm|woff2?|ttf|otf|mp4|webm|mp3|wav|pdf|zip)(?:[?#]|$)/i;

/**
 * A bound URL attribute's value under the app's base path, as the SSR
 * rebases the first value (`url_base::page_link` / `asset_url`): a route
 * link (`href`) through [resolveBasePathTarget], a file (`src`, `poster`, a
 * linked image) through [appAssetUrl]. Only root-absolute values change, and
 * both are idempotent. `ae-to` stays the canonical route the SPA resolves at
 * navigation; form actions are server endpoints.
 */
export function resolveBoundUrl(attrName: string, url: string): string {
  if (!url.startsWith('/') || url.startsWith('//')) return url;
  const name = attrName.toLowerCase();
  if (name === 'href' || name === 'xlink:href') {
    return STATIC_ASSET_PATH_RE.test(url)
      ? appAssetUrl(url)
      : resolveBasePathTarget(url);
  }
  return /^(?:src|poster|ae-src|ae-poster|ae-full-res|ae-lazy)$/.test(name)
    ? appAssetUrl(url)
    : url;
}

let pendingLocaleOverride: string | null = null;

/**
 * Temporarily overrides the negotiated locale read by `activeAppLocale` while a
 * `SET_LOCALE` revalidation request is in flight.
 */
export function setPendingLocaleOverride(locale: string | null): void {
  pendingLocaleOverride = locale;
}

/**
 * Whether a `SET_LOCALE` switch is in flight. Caches that do not record the
 * locale they were rendered in (the offline manifest) must not answer then.
 */
export function isLocaleSwitchPending(): boolean {
  return pendingLocaleOverride !== null;
}

/**
 * Returns the active negotiated app locale (`sys.locale`) or an explicit
 * `?lang=` query parameter from `explicitTargetUrl`.
 */
export function activeAppLocale(explicitTargetUrl?: string): string {
  if (pendingLocaleOverride !== null) {
    return pendingLocaleOverride;
  }
  if (explicitTargetUrl) {
    if (explicitTargetUrl.includes('?')) {
      const queryPart = explicitTargetUrl
        .slice(explicitTargetUrl.indexOf('?') + 1)
        .split('#')[0];
      try {
        const explicitLang = new URLSearchParams(queryPart).get('lang');
        if (explicitLang && explicitLang.trim()) {
          return explicitLang.trim();
        }
      } catch (_) {}
    }
    const pathPart = explicitTargetUrl.split(/[?#]/)[0];
    if (isUnlocalizedTutorialRoute(pathPart)) {
      return '';
    }
    const [prefixLocale, strippedPath] = splitLocalePrefix(pathPart);
    if (isUnlocalizedTutorialRoute(strippedPath)) {
      return '';
    }
    if (prefixLocale) {
      return prefixLocale;
    }
  }
  const win =
    typeof window !== 'undefined'
      ? (window as unknown as {
          Aether?: {
            sys?: Record<string, unknown>;
            _liveState?: Record<string, unknown> & {
              sys?: Record<string, unknown>;
            };
          };
        })
      : null;
  const fromSys =
    win?.Aether?.sys?.['locale'] ||
    win?.Aether?._liveState?.[AE.KEY_SYS_LOCALE] ||
    win?.Aether?._liveState?.sys?.['locale'];
  if (typeof fromSys === 'string' && fromSys.trim()) {
    return fromSys.trim();
  }
  return '';
}

/** `name` with every trailing route extension removed (`page.tsx.html` -> `page`). */
function stripRouteExtensions(name: string): string {
  let stem = name;
  for (;;) {
    const ext = ROUTE_EXTENSIONS.find((e) => stem.endsWith(e));
    if (ext === undefined) return stem;
    stem = stem.slice(0, -ext.length);
  }
}

/**
 * The canonical key a route is trusted under, or null when the input cannot
 * name a route: an empty segment (`//host/x`, `/a//b`), a `..` above the
 * root, a bad percent-escape, a second layer of encoding (`%252e`), a decoded
 * `/` `?` `#` `%`, a backslash or a control byte. The key has no leading
 * slash; the root is 'index'.
 *
 * This is the runtime mirror of `route_trust_key` in the SSR
 * (client/web/ssr/src/route.rs) and must stay identical to it: both sides
 * walk tools/testing/testdata/route_trust_vectors.json in their tests. The
 * server decides trust; the runtime uses the same key for the blocked-route
 * policy so the two never disagree about which route a path names.
 */
export function routeTrustKey(route: string): string | null {
  const trimmed = String(route ?? '').replace(ROUTE_TRIM_RE, '');
  if (ROUTE_CONTROL_RE.test(trimmed)) return null;
  const cut = trimmed.search(/[?#]/);
  let body = cut === -1 ? trimmed : trimmed.slice(0, cut);
  if (body.startsWith('/')) body = body.slice(1);
  if (body.endsWith('/')) body = body.slice(0, -1);

  const segments: string[] = [];
  if (body !== '') {
    for (const raw of body.split('/')) {
      if (raw === '') return null;
      let seg: string;
      try {
        seg = raw.includes('%') ? decodeURIComponent(raw) : raw;
      } catch (_) {
        return null;
      }
      if (ROUTE_CONTROL_RE.test(seg) || /[/%?#]/.test(seg)) return null;
      if (seg === '.') continue;
      if (seg === '..') {
        if (segments.length === 0) return null;
        segments.pop();
        continue;
      }
      segments.push(seg);
    }
  }
  if (segments.length > 0) {
    const last = segments.length - 1;
    const stem = stripRouteExtensions(segments[last]);
    if (stem === '') return null;
    segments[last] = stem;
  }
  return segments.length === 0 ? 'index' : segments.join('/');
}

/**
 * Whether trust key `key` (from `routeTrustKey`) is covered by one configured
 * `pattern`. `*` and `/*` cover every route; `stem/*` and `stem*` cover `stem`
 * and everything below it, never `stemx`; any other pattern names exactly one
 * route; an empty pattern matches nothing. Case-sensitive. Mirrors
 * `route_pattern_matches` in the SSR.
 */
export function routePatternMatches(key: string, pattern: string): boolean {
  const p = String(pattern ?? '').replace(ROUTE_TRIM_RE, '');
  if (p === '') return false;
  if (p === '*' || p === '/*') return true;
  const wildcard = p.endsWith('*');
  const patternKey = routeTrustKey(wildcard ? p.slice(0, -1) : p);
  if (patternKey === null) return false;
  return key === patternKey || (wildcard && key.startsWith(patternKey + '/'));
}

/** `route` against a `sandbox.trusted_routes`-style pattern list; mirrors `is_route_trusted` in the SSR. */
export function isRouteTrustedByPatterns(
  route: string,
  patterns: ReadonlyArray<string>,
): boolean {
  if (!Array.isArray(patterns) || patterns.length === 0) return false;
  const key = routeTrustKey(route);
  if (key === null) return false;
  return patterns.some(
    (p) => typeof p === 'string' && routePatternMatches(key, p),
  );
}

export type ViewportCallback = (
  entry: IntersectionObserverEntry,
  unobserve: () => void,
) => void;

const elementCallbackMap = new WeakMap<Element, ViewportCallback>();
/** One shared IntersectionObserver per root margin. */
const viewportObservers = new Map<string, IntersectionObserver>();
/** The observer each observed element is registered with. */
const elementObserverMap = new WeakMap<Element, IntersectionObserver>();
/** The IntersectionObserver class [viewportObservers] were made with. */
let viewportObserverClass: unknown = null;

/** The default margin: 100px above and below the viewport. */
export const DEFAULT_VIEWPORT_MARGIN = '100px 0px';

/**
 * The lazy-view load margin (STATE_SEMANTICS.md "Lazy view loading"): one
 * viewport on every side, so a view starts loading a screen before it shows.
 */
export const LAZY_LOAD_VIEWPORT_MARGIN = '100% 100% 100% 100%';

/**
 * Observes an element with the IntersectionObserver shared by every element
 * watched with the same `rootMargin`, and calls back once it intersects.
 * Automatically handles callback dispatch and clean unobservation.
 */
export function observeViewport(
  el: Element,
  callback: ViewportCallback,
  rootMargin: string = DEFAULT_VIEWPORT_MARGIN,
): void {
  if (typeof IntersectionObserver === 'undefined') {
    // Immediate fallback if IntersectionObserver is unsupported
    callback({target: el, isIntersecting: true} as any, () => {});
    return;
  }

  if (viewportObserverClass !== IntersectionObserver) {
    // A replaced global (a test's fake) starts a fresh set of observers.
    viewportObservers.clear();
    viewportObserverClass = IntersectionObserver;
  }
  let observer = viewportObservers.get(rootMargin);
  if (!observer) {
    const created: IntersectionObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            const cb = elementCallbackMap.get(entry.target);
            if (cb) {
              const unobserve = () => {
                created.unobserve(entry.target);
                elementCallbackMap.delete(entry.target);
                elementObserverMap.delete(entry.target);
              };
              cb(entry, unobserve);
            }
          }
        }
      },
      // The lazy-view margin also extends each scroll container the element
      // sits in (`scrollMargin`; ignored where unsupported), so a view a
      // carousel page away loads as one a screen away does on native clients.
      (rootMargin === LAZY_LOAD_VIEWPORT_MARGIN
        ? {rootMargin, scrollMargin: rootMargin}
        : {rootMargin}) as IntersectionObserverInit,
    );
    observer = created;
    viewportObservers.set(rootMargin, observer);
  }

  elementCallbackMap.set(el, callback);
  elementObserverMap.set(el, observer);
  observer.observe(el);
}

export function unobserveViewport(el: Element): void {
  const observer = elementObserverMap.get(el);
  if (observer) {
    observer.unobserve(el);
    elementObserverMap.delete(el);
  }
  elementCallbackMap.delete(el);
}

/**
 * Matches a route path against a route pattern (blocked-route policy):
 * - Exact matches: '/profile' === '/profile'
 * - Extension-less normalization: '/profile.html' matches '/profile'
 * - Prefix/wildcard matches: '/docs/*' (or '/docs*') matches '/docs/intro' or '/docs', never '/docsx'
 * Both sides go through `routeTrustKey`, so a path that cannot name a route
 * matches nothing.
 */
export function matchesRoutePattern(route: string, pattern: string): boolean {
  if (!route || !pattern) return false;
  const key = routeTrustKey(route);
  return key !== null && routePatternMatches(key, pattern);
}

/**
 * The current document's trust decision, as the server rendered it: the root
 * element's `ae-trusted` attribute, then the `__AE_SYSTEM__` tag. Nothing in
 * the runtime computes trust from a pattern list; the server decides.
 */
export function isRouteTrusted(): boolean {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const rootEl =
    typeof document !== 'undefined'
      ? document.getElementById(AE.ID_ROOT)
      : null;
  if (rootEl) {
    const aeTrusted =
      rootEl.getAttribute(AE.ATTR_TRUSTED) ??
      rootEl.getAttribute(`data-${AE.ATTR_TRUSTED}`);
    if (aeTrusted === 'true') return true;
    if (
      aeTrusted === 'false' ||
      rootEl.getAttribute(AE.ATTR_DATA_SANDBOXED) === 'true'
    )
      return false;
  }
  const winSys = win?.[AE.ID_SYSTEM];
  if (typeof winSys?.is_trusted === 'boolean') return winSys.is_trusted;
  if (winSys?.sandboxed === true) return false;

  const sysEl =
    typeof document !== 'undefined'
      ? document.getElementById(AE.ID_SYSTEM)
      : null;
  if (sysEl?.textContent) {
    try {
      const parsed = JSON.parse(sysEl.textContent);
      if (parsed?.is_trusted === true) return true;
      if (parsed?.sandboxed === true) return false;
    } catch (_) {}
  }
  return false;
}

/**
 * Whether a layout/fragment response may be consumed: it must be this
 * origin's own answer (a `basic` fetch response, or a `default` one built by
 * the runtime's offline replay; never `cors`, `opaque` or `opaqueredirect`),
 * its final URL -- when it has one -- must be same-origin, and unless it is a
 * 304 its media type must be one of `allowedTypes`. Anything else is dropped
 * before a byte of it is parsed.
 */
export function verifyRouteResponse(
  res: Response,
  allowedTypes: ReadonlyArray<string>,
): boolean {
  if (!res || typeof res !== 'object') return false;
  const kind = (res as any).type;
  if (kind !== undefined && kind !== 'basic' && kind !== 'default')
    return false;
  const url = typeof res.url === 'string' ? res.url : '';
  if (url) {
    const origin = effectiveOrigin();
    if (!origin) return false;
    try {
      if (new URL(url).origin !== origin) return false;
    } catch (_) {
      return false;
    }
  }
  if (res.status === 304) return true;
  const mediaType = (res.headers?.get('content-type') || '')
    .split(';')[0]
    .trim()
    .toLowerCase();
  return allowedTypes.some((t) => t.toLowerCase() === mediaType);
}

/**
 * The route's trust decision: `HEADER_TRUST: 1` when the response carries the
 * header (an explicit `'0'` or any other header value is untrusted); when the
 * header is absent (a verified same-origin static/CDN response), falls back to
 * `fallbackTrusted`.
 */
export function trustFromResponse(
  res: Response,
  fallbackTrusted = false,
): boolean {
  const header = res?.headers?.get(AE.HEADER_TRUST);
  if (header !== null && header !== undefined) {
    return header === '1';
  }
  return fallbackTrusted;
}

/**
 * Verifies if an internal route is blocked under sandbox.blocked_host_routes.
 * Defaults to ['/settings*', '/admin*', '/account*', '/debug*'] to protect sensitive host routes.
 */
export function isRouteBlocked(
  target: string,
  blockedPatterns?: string[],
): boolean {
  if (!target) return false;
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const list = blockedPatterns ||
    win?.Aether?.config?.sandbox?.blocked_host_routes ||
    win?.Aether?.config?.sandbox?.blocked_routes ||
    win?.[AE.ID_SYSTEM]?.blocked_host_routes || [
      '/settings*',
      '/admin*',
      '/account*',
      '/debug*',
    ];

  const clean = target.trim();
  if (routeTrustKey(clean) === null) return true;
  for (const pattern of list) {
    if (typeof pattern !== 'string') continue;
    if (matchesRoutePattern(clean, pattern)) {
      return true;
    }
  }
  return false;
}

/**
 * Checks whether `target` (raw, path-only, base-stripped, or locale-stripped)
 * is blocked on an untrusted route.
 */
export function isUntrustedRouteBlocked(target: string): boolean {
  const path = target.split(/[?#]/)[0];
  const stripped = stripAppBase(path);
  const [, rest] = splitLocalePrefix(stripped);
  return (
    isRouteBlocked(target) ||
    isRouteBlocked(path) ||
    isRouteBlocked(stripped) ||
    isRouteBlocked(rest)
  );
}

/**
 * Hands `delta` to the state plugin's `applyStateDelta` (plugins/state.ts),
 * or to the kernel's when the state plugin is not loaded.
 *
 * Plugins call this rather than `Aether.applyStateDelta`: that public entry
 * point is reassigned during boot, and a plugin forwarding to it while also
 * owning it (rpc used to) calls itself forever.
 */
export function applyStateDeltaViaStatePlugin(
  delta: unknown,
  options?: unknown,
): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || !delta || typeof delta !== 'object') return;
  const statePlugin = win.AetherPlugins?.state;
  if (typeof statePlugin?.applyStateDelta === 'function') {
    statePlugin.applyStateDelta(delta, options);
  } else if ('operations' in delta || 'stateDelta' in delta) {
    // Only the state plugin applies `StateDelta` operations; the kernel would
    // store them under a literal `operations` key.
    console.error(
      '[Aether] A StateDelta was dropped: enable `web.plugins.state` in aether_app_config.json.',
    );
  } else if (typeof win.Aether?.applyStateDelta === 'function') {
    win.Aether.applyStateDelta(delta, options);
  }
}

/** Whether the active runtime route is trusted, failing closed when unset. */
export function isRuntimeRouteTrusted(win?: any): boolean {
  const w =
    win === undefined
      ? typeof window !== 'undefined'
        ? (window as any)
        : null
      : win;
  if (typeof w?.Aether?.isCurrentRouteTrusted === 'function') {
    return w.Aether.isCurrentRouteTrusted() === true;
  }
  return w?.[AE.ID_SYSTEM]?.is_trusted === true;
}

/**
 * Whether the page holds transient user activation (a click, key press or tap
 * within the last few seconds). An untrusted route needs it to write the
 * clipboard or open the share sheet, the rule Android and iOS apply with their
 * own `UserActivation`; reading the clipboard is never allowed there. Where
 * `navigator.userActivation` is missing, the browser's own gate still applies:
 * `navigator.share` always requires activation, and Safari and Firefox require
 * it for `clipboard.writeText`.
 */
export function hasTransientUserActivation(): boolean {
  const nav =
    typeof navigator !== 'undefined'
      ? (navigator as {userActivation?: {isActive?: boolean}})
      : undefined;
  return nav?.userActivation ? Boolean(nav.userActivation.isActive) : true;
}

/**
 * Single authoritative navigation and security dispatcher for Aether.
 * - Relative routes ('/...') are passed to the internal SPA router.
 *   On untrusted routes, internal navigation to privileged routes is gated by isUntrustedRouteBlocked.
 * - Safe HTTP/HTTPS URLs ('https://...') are opened in a new tab with 'noopener,noreferrer'.
 *   On untrusted routes, window.location redirection is prohibited; external URLs always open in a new tab.
 * - Safe contact schemes ('mailto:', 'tel:') are handed to window.location.href on trusted routes (blocked on untrusted routes).
 * - Unsafe schemes ('javascript:', 'data:', 'vbscript:', 'blob:', 'file:', 'content:') are strictly rejected.
 */
export function navigateSafe(
  targetUrl: string | number,
  options?: {
    replace?: boolean;
    transition?: string;
    openExternalInTab?: boolean;
  },
  onInternalNavigate?: (route: string | number, opts?: any) => void,
  isTrusted?: boolean,
): boolean {
  if (typeof targetUrl === 'number') {
    onInternalNavigate?.(targetUrl, options);
    return true;
  }

  const clean = String(targetUrl || '').trim();
  if (!clean) return false;

  const win = typeof window !== 'undefined' ? (window as any) : null;
  const routeTrusted =
    isTrusted !== undefined
      ? isTrusted
      : typeof win?.Aether?.isCurrentRouteTrusted === 'function'
        ? win.Aether.isCurrentRouteTrusted()
        : (win?.[AE.ID_SYSTEM]?.is_trusted ?? false);

  // 1. Internal relative path (SPA router transition) or hash navigation.
  // Per RFC 3986, a ':' only delimits a URL scheme if it appears before the
  // first '/', '?' or '#', so '/items/id:123' and '/search?q=a:b' are valid
  // relative routes while 'javascript:...' and '//evil.example' are not.
  const firstDelim = clean.search(/[:/?#]/);
  const hasSchemeColon = firstDelim >= 0 && clean[firstDelim] === ':';
  if (clean.startsWith('#') || (!hasSchemeColon && !clean.startsWith('//'))) {
    if (!clean.startsWith('#')) {
      if (routeTrustKey(clean) === null) {
        return false;
      }
      if (
        !routeTrusted &&
        (isRouteBlocked(clean) ||
          // Stricter base/locale-aware checks; dropped from fully trusted builds.
          (!(typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) &&
            (isUntrustedRouteBlocked(clean) ||
              isUntrustedRouteBlocked(localizeHref(resolveBasePathTarget(clean))))))
      ) {
        console.debug(
          `🛡️ [Aether Security] Blocked untrusted navigation to privileged route: ${clean}`,
        );
        return false;
      }
    }
    onInternalNavigate?.(clean, options);
    return true;
  }

  // 2. Safe external HTTP/HTTPS URL
  if (/^https?:\/\//i.test(clean)) {
    if (typeof window !== 'undefined') {
      // Untrusted routes are never permitted to hijack the host window location
      if (!routeTrusted || options?.openExternalInTab !== false) {
        window.open(clean, '_blank', 'noopener,noreferrer');
      } else {
        window.location.href = clean;
      }
    }
    return true;
  }

  // 3. Safe contact protocols (mailto:, tel:) — trusted routes only
  if (/^(mailto:|tel:)/i.test(clean)) {
    if (
      !routeTrusted &&
      !(typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED)
    ) {
      return false;
    }
    if (typeof window !== 'undefined') {
      window.location.href = clean;
    }
    return true;
  }

  // 4. Strict security rejection for dangerous schemes
  console.debug(
    '❌ [Aether Security] Blocked unsafe navigation scheme:',
    clean,
  );
  return false;
}

/**
 * Request headers a typed server action never sends (STATE_SEMANTICS.md §6):
 * they carry ambient credentials or are owned by the transport. The same list
 * as Android and iOS; compared case-insensitively, `Sec-*` and `Proxy-*` as
 * prefixes.
 */
const FORBIDDEN_ACTION_REQUEST_HEADERS = new Set([
  'cookie',
  'authorization',
  'host',
  'origin',
  'referer',
  'set-cookie',
  'content-length',
  'connection',
  'transfer-encoding',
  'x-aether-rollback-id',
]);

/** Whether a server action may not set the request header `name`. */
export function isForbiddenActionRequestHeader(name: string): boolean {
  const lower = String(name).trim().toLowerCase();
  return (
    FORBIDDEN_ACTION_REQUEST_HEADERS.has(lower) ||
    lower.startsWith('sec-') ||
    lower.startsWith('proxy-')
  );
}

/**
 * `headers` (an evaluated `ServerActionParams.headers_expr`) without the
 * forbidden ones, every value a string; `undefined` for anything but a plain
 * object.
 */
export function filterActionRequestHeaders(
  headers: unknown,
): Record<string, string> | undefined {
  if (!headers || typeof headers !== 'object' || Array.isArray(headers)) {
    return undefined;
  }
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(headers as Record<string, unknown>)) {
    if (v === undefined || v === null || isForbiddenActionRequestHeader(k)) {
      continue;
    }
    out[k] = String(v);
  }
  return out;
}

/**
 * `url` with `params` appended as an `application/x-www-form-urlencoded`
 * query string (after any query it already has, before any fragment): how a
 * GET or HEAD server action sends its parameters. A non-string value is sent
 * as its JSON text; `null` / `undefined` entries are left out.
 */
export function appendQueryParams(url: string, params: unknown): string {
  if (!params || typeof params !== 'object' || Array.isArray(params)) {
    return url;
  }
  const qs = new URLSearchParams();
  for (const [k, v] of Object.entries(params as Record<string, unknown>)) {
    if (v === undefined || v === null) continue;
    qs.append(k, typeof v === 'string' ? v : JSON.stringify(v));
  }
  const query = qs.toString();
  if (!query) return url;
  const hashAt = url.indexOf('#');
  const base = hashAt >= 0 ? url.slice(0, hashAt) : url;
  const fragment = hashAt >= 0 ? url.slice(hashAt) : '';
  return `${base}${base.includes('?') ? '&' : '?'}${query}${fragment}`;
}

function globMatches(glob: string, text: string): boolean {
  if (!glob.includes('*')) return glob === text;
  const regexPattern =
    '^' +
    glob
      .split('*')
      .map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
      .join('.*') +
    '$';
  return new RegExp(regexPattern).test(text);
}

function percentDecodedLossy(text: string): string {
  if (!text.includes('%')) return text;
  return text.replace(/(?:%[0-9a-fA-F]{2})+/g, (m) => {
    try {
      return decodeURIComponent(m);
    } catch (_) {
      return m.replace(/%[0-9a-fA-F]{2}/g, (b) => {
        const code = parseInt(b.slice(1), 16);
        return code < 0x80 ? String.fromCharCode(code) : b;
      });
    }
  });
}

function canonicalRpcPath(rawPath: string): string {
  let decoded = rawPath;
  for (let i = 0; i < 3; i++) {
    if (!decoded.includes('%')) break;
    const next = percentDecodedLossy(decoded);
    if (next === decoded) break;
    decoded = next;
  }
  const segments: string[] = [];
  for (const seg of decoded.split(/[/\\]/)) {
    if (!seg || seg === '.') continue;
    if (seg === '..') {
      if (segments.length > 0) segments.pop();
      continue;
    }
    segments.push(seg);
  }
  return '/' + segments.join('/');
}

function defaultPortForScheme(scheme: string): number {
  return scheme === 'https:' ? 443 : 80;
}

/**
 * Verifies if an RPC endpoint is allowlisted under sandbox.allowed_rpc.
 * Supports exact paths (/resources/delta_append.json) and wildcards (/resources/*).
 * Relative paths and same-origin URLs match by path; a cross-origin URL only
 * matches an origin-qualified pattern. `*`, `/*`, and path-only patterns cover
 * this origin only and never match foreign origins.
 */
export function isRpcAllowed(
  endpoint: string,
  allowedList?: string[],
): boolean {
  if (!endpoint) return false;
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const list =
    allowedList ?? win?.Aether?.allowedRpc ?? win?.[AE.ID_SYSTEM]?.allowed_rpc;
  if (!Array.isArray(list) || list.length === 0) {
    return false;
  }

  const trimmed = endpoint.replace(ROUTE_TRIM_RE, '');
  if (!trimmed || ROUTE_CONTROL_RE.test(trimmed)) return false;

  const firstDelim = trimmed.search(/[:/?#]/);
  const hasSchemeColon = firstDelim >= 0 && trimmed[firstDelim] === ':';
  if (
    trimmed.startsWith('//') ||
    (hasSchemeColon && !SCHEME_PREFIX_RE.test(trimmed))
  ) {
    return false;
  }

  let isForeign = false;
  let parsedUrl: URL | null = null;
  let canonicalPath = '/';

  if (SCHEME_PREFIX_RE.test(trimmed)) {
    const scheme = trimmed.slice(0, firstDelim).toLowerCase();
    if (scheme !== 'http' && scheme !== 'https') return false;
    try {
      const url = new URL(trimmed);
      if (url.username || url.password || !url.hostname) return false;
      parsedUrl = url;
      canonicalPath = canonicalRpcPath(url.pathname);
      const effOrigin = effectiveOrigin();
      isForeign = !(effOrigin && url.origin === effOrigin);
    } catch (_) {
      return false;
    }
  } else {
    const qIdx = trimmed.indexOf('?');
    const hIdx = trimmed.indexOf('#');
    const cut =
      qIdx >= 0 && hIdx >= 0
        ? Math.min(qIdx, hIdx)
        : qIdx >= 0
          ? qIdx
          : hIdx;
    const rawPath = cut >= 0 ? trimmed.slice(0, cut) : trimmed;
    canonicalPath = canonicalRpcPath(rawPath);
  }

  for (const pattern of list) {
    if (typeof pattern !== 'string') continue;
    const p = pattern.trim();
    if (!p) continue;
    const sepIdx = p.indexOf('://');
    if (sepIdx >= 0) {
      if (!parsedUrl) continue;
      const pScheme = p.slice(0, sepIdx).toLowerCase();
      if (pScheme !== '*' && pScheme !== 'http' && pScheme !== 'https') {
        continue;
      }
      if (pScheme !== '*' && `${pScheme}:` !== parsedUrl.protocol) continue;
      const rest = p.slice(sepIdx + 3);
      const slashIdx = rest.indexOf('/');
      let hostPort = (
        slashIdx < 0 ? rest : rest.slice(0, slashIdx)
      ).toLowerCase();
      if (!hostPort || hostPort.includes('@')) continue;
      let expectedPort: number | null = null;
      let hostGlob = hostPort;
      let portStr: string | null = null;
      if (hostPort.startsWith('[')) {
        const closeBracket = hostPort.indexOf(']');
        if (closeBracket < 0) continue;
        hostGlob = hostPort.slice(1, closeBracket);
        const after = hostPort.slice(closeBracket + 1);
        if (after) {
          if (!after.startsWith(':')) continue;
          portStr = after.slice(1);
        }
      } else {
        const colonIdx = hostPort.lastIndexOf(':');
        if (colonIdx >= 0) {
          hostGlob = hostPort.slice(0, colonIdx);
          portStr = hostPort.slice(colonIdx + 1);
        }
      }
      if (!hostGlob || hostGlob.includes('[') || hostGlob.includes(']')) {
        continue;
      }
      if (portStr !== null) {
        if (!/^\d+$/.test(portStr)) continue;
        const parsedPort = Number(portStr);
        if (parsedPort < 1 || parsedPort > 65535) continue;
        expectedPort = parsedPort;
      }
      const actualHost = parsedUrl.hostname
        .toLowerCase()
        .replace(/^\[|\]$/g, '');
      if (!globMatches(hostGlob, actualHost)) continue;
      const actualPort = parsedUrl.port
        ? Number(parsedUrl.port)
        : defaultPortForScheme(parsedUrl.protocol);
      const wantPort = expectedPort ?? defaultPortForScheme(parsedUrl.protocol);
      if (actualPort !== wantPort) continue;
      const pathGlob = slashIdx < 0 ? '/*' : rest.slice(slashIdx) || '/*';
      if (globMatches(pathGlob, canonicalPath)) {
        return true;
      }
      continue;
    }

    // Path-only patterns match same-origin / relative endpoints only.
    if (isForeign) continue;
    if (p === '*' || p === '/*') return true;
    const normPattern = p.startsWith('/') || p.startsWith('*') ? p : '/' + p;
    if (globMatches(normPattern, canonicalPath)) {
      return true;
    }
  }
  return false;
}
export function now(): number {
  return Date.now();
}

export function slice(val: any, start: number, end?: number): any {
  if (val == null) return val;
  if (typeof val === 'string' || Array.isArray(val)) {
    return val.slice(start, end);
  }
  return val;
}

/**
 * Runtime `Aether.i18n` surface exposing the active negotiated locale, layout
 * direction, `t()` / `exists()` message lookup, and `changeLanguage()` action.
 */
export interface AetherI18nInstance {
  readonly language: string;
  readonly resolvedLanguage: string;
  dir(lng?: string): 'ltr' | 'rtl';
  t(key: string, options?: Record<string, unknown> | string | null): string;
  exists(key: string, options?: {ns?: string} | null): boolean;
  changeLanguage(lng?: string): Promise<void>;
}

const SVG_NS = 'http://www.w3.org/2000/svg';

interface IconBundleGlyphJson {
  vb?: string;
  rtl?: boolean;
  paths?: Array<{d: string; eo?: boolean; c?: string; o?: number}>;
}

interface IconBundleJson {
  hash?: string;
  glyphs?: Record<string, IconBundleGlyphJson>;
}

function sanitizeIconSlug(name: string): string {
  return name.replace(/[^A-Za-z0-9_-]/g, '_');
}

function setIconUseSvg(el: HTMLElement, symId: string): void {
  const first = el.firstElementChild;
  if (first && first.tagName.toLowerCase() === 'svg') {
    const useEl = first.firstElementChild;
    if (useEl && useEl.tagName.toLowerCase() === 'use') {
      useEl.setAttribute('href', `#${symId}`);
      return;
    }
  }
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('width', '1em');
  svg.setAttribute('height', '1em');
  svg.setAttribute('fill', 'currentColor');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  const useEl = document.createElementNS(SVG_NS, 'use');
  useEl.setAttribute('href', `#${symId}`);
  svg.appendChild(useEl);
  el.replaceChildren(svg);
}

function ensureSpriteRoot(): SVGSVGElement {
  const existing = document.getElementById(
    'ae-icon-sprite',
  ) as SVGSVGElement | null;
  if (existing) return existing;
  const sprite = document.createElementNS(SVG_NS, 'svg') as SVGSVGElement;
  sprite.setAttribute('id', 'ae-icon-sprite');
  sprite.setAttribute('style', 'display:none');
  sprite.setAttribute('aria-hidden', 'true');
  const host = document.getElementById(AE.ID_ROOT) || document.body;
  host.appendChild(sprite);
  return sprite;
}

function injectSymbolFromBundle(
  symId: string,
  entry: IconBundleGlyphJson,
): void {
  if (document.getElementById(symId)) return;
  const sprite = ensureSpriteRoot();
  const sym = document.createElementNS(SVG_NS, 'symbol');
  sym.setAttribute('id', symId);
  sym.setAttribute('viewBox', entry.vb || '0 0 24 24');
  for (const p of entry.paths || []) {
    if (!p.d) continue;
    const pathEl = document.createElementNS(SVG_NS, 'path');
    pathEl.setAttribute('d', p.d);
    if (p.eo) pathEl.setAttribute('fill-rule', 'evenodd');
    let alpha = typeof p.o === 'number' && p.o > 0 ? Math.min(1, p.o) : 1;
    if (p.c) {
      if (p.c.length === 9 && p.c.startsWith('#')) {
        pathEl.setAttribute('fill', p.c.slice(0, 7));
        const hexAlpha = Number(`0x${p.c.slice(7, 9)}`);
        if (Number.isFinite(hexAlpha)) alpha *= hexAlpha / 255;
      } else {
        pathEl.setAttribute('fill', p.c);
      }
    }
    if (alpha < 0.999) {
      pathEl.setAttribute(
        'fill-opacity',
        String(Math.round(alpha * 1000) / 1000),
      );
    }
    sym.appendChild(pathEl);
  }
  sprite.appendChild(sym);
}

interface IconBundleWindow {
  __aeIconBundleHash?: string;
  __aeIconBundlePromise?: Promise<IconBundleJson | null>;
  Aether?: {
    fetch?: (input: string) => Promise<Response>;
  };
}

function loadLazyIconBundleJson(): Promise<IconBundleJson | null> {
  if (typeof window === 'undefined' || typeof document === 'undefined') {
    return Promise.resolve(null);
  }
  const win = window as unknown as IconBundleWindow;
  const manifestEl = document.getElementById(AE.ID_MANIFEST);
  let hash = '';
  if (manifestEl?.textContent) {
    try {
      const parsed = JSON.parse(manifestEl.textContent);
      hash =
        typeof parsed?.icon_bundle_hash === 'string'
          ? parsed.icon_bundle_hash
          : '';
    } catch {}
  }
  if (!hash) return Promise.resolve(null);
  if (win.__aeIconBundleHash === hash && win.__aeIconBundlePromise) {
    return win.__aeIconBundlePromise;
  }
  win.__aeIconBundleHash = hash;
  const url = appAssetUrl(`_aether/icons/icons.${hash}.json`);
  const doFetch = win.Aether?.fetch || fetch;
  win.__aeIconBundlePromise = Promise.resolve(doFetch(url))
    .then((r: Response) => (r && r.ok ? r.json() : null))
    .catch(() => null);
  return win.__aeIconBundlePromise;
}

/**
 * Updates a state-bound `<Icon>` element (`data-icon` attribute handler) by
 * swapping `<use href="#ae-i-...">` when the symbol is present in `#ae-icon-sprite`
 * or lazily hydrating missing glyphs from `/_aether/icons/icons.<hash>.json`.
 */
export function updateBoundIcon(el: HTMLElement, rawVal: unknown): void {
  if (typeof document === 'undefined') return;
  const str = String(rawVal ?? '');
  const parts = str.includes('\t')
    ? str.split('\t')
    : ['', str.trim(), '', '', '0'];
  const symId = parts[0] || '';
  const rawName = (parts[1] ?? '').trim();
  const fillAttr = parts[2] || '';
  const rtlFlag = parts[3] || '';
  const snappedWeight = Math.trunc(Number(parts[4] || '0')) || 0;

  if (!rawName || rawName.startsWith('sf:')) {
    el.setAttribute('data-icon', '');
    el.removeAttribute('data-icon-fill');
    el.removeAttribute('data-rtl-mirror');
    el.textContent = '';
    return;
  }

  const isApp = rawName.startsWith('app:');
  const cleanName = isApp
    ? rawName.slice(4).trim()
    : rawName.startsWith('material:')
      ? rawName.slice(9).trim()
      : rawName;
  el.setAttribute('data-icon', cleanName);
  if (fillAttr) el.setAttribute('data-icon-fill', fillAttr);
  else el.removeAttribute('data-icon-fill');
  if (rtlFlag === '1') el.setAttribute('data-rtl-mirror', 'true');
  else el.removeAttribute('data-rtl-mirror');

  if (symId && document.getElementById(symId)) {
    setIconUseSvg(el, symId);
    return;
  }

  const outline = fillAttr === 'outline';
  const slug = sanitizeIconSlug(cleanName);
  const weightSfx =
    snappedWeight > 0 && snappedWeight !== 400 ? `-w${snappedWeight}` : '';
  const candidateIds = [
    `ae-i-${slug}-ov`,
    `ae-i-${slug}${outline ? '-o' : ''}${weightSfx}`,
    `ae-i-${slug}${outline ? '-o' : ''}`,
    `ae-i-${slug}`,
  ];
  for (const cid of candidateIds) {
    if (document.getElementById(cid)) {
      setIconUseSvg(el, cid);
      return;
    }
  }

  el.textContent = cleanName;
  void loadLazyIconBundleJson().then((bundle) => {
    if (!bundle?.glyphs || el.getAttribute('data-icon') !== cleanName) return;
    const fillTag = outline ? 'o' : 'f';
    const keys = isApp
      ? [cleanName]
      : [
          cleanName,
          ...(snappedWeight > 0
            ? [
                `${cleanName}|${fillTag}|${snappedWeight}`,
                `material:${cleanName}|${fillTag}|${snappedWeight}`,
              ]
            : []),
          `${cleanName}|${fillTag}`,
          `material:${cleanName}|${fillTag}`,
          `material:${cleanName}`,
        ];
    for (const k of keys) {
      const hit = bundle.glyphs[k];
      if (hit && Array.isArray(hit.paths) && hit.paths.length > 0) {
        const targetSym = isApp
          ? `ae-i-${slug}`
          : `ae-i-${slug}${outline ? '-o' : ''}${weightSfx}`;
        injectSymbolFromBundle(targetSym, hit);
        if (hit.rtl) el.setAttribute('data-rtl-mirror', 'true');
        setIconUseSvg(el, targetSym);
        return;
      }
    }
  });
}

export function initCommon(_ctx?: any): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  (win.Aether.attributeHandlers ??= {})['data-icon'] = updateBoundIcon;
  win.Aether.matchesRoutePattern = matchesRoutePattern;
  win.Aether.isRouteTrusted = isRouteTrusted;
  win.Aether.now = now;
  win.Aether.localizeHref = localizeHref;
  win.Aether.slice = slice;
  win.Aether.utils = win.Aether.utils ?? {};
  win.Aether.utils.findClosestAttr = findClosestAttr;
  win.Aether.utils.effectiveOrigin = effectiveOrigin;
  win.Aether.utils.normalizeRouteKey = normalizeRouteKey;
  win.Aether.utils.resolveBasePathTarget = resolveBasePathTarget;
  win.Aether.resolveBoundUrl = resolveBoundUrl;
  win.Aether.utils.appAssetUrl = appAssetUrl;
  // The URL a navigation loads (base path, URL style, locale prefix), for the
  // core runtime's navigation without the SPA plugin.
  win.Aether.resolveNavigationUrl = (target: string) =>
    localizeHref(resolveBasePathTarget(target));
  win.Aether.utils.routeTrustKey = routeTrustKey;
  win.Aether.utils.isRouteTrustedByPatterns = isRouteTrustedByPatterns;
  win.Aether.utils.verifyRouteResponse = verifyRouteResponse;
  win.Aether.utils.trustFromResponse = trustFromResponse;
  win.Aether.utils.observeViewport = observeViewport;
  win.Aether.utils.unobserveViewport = unobserveViewport;
  win.Aether.utils.navigateSafe = navigateSafe;
  // The web half of the native `Aether.openUrl`: a new tab for http(s), the
  // OS handler for `mailto:` / `tel:`. In-app routes go through the router.
  win.Aether.openUrl = (url: string) => {
    navigateSafe(String(url ?? ''), undefined, () =>
      console.warn('[Aether] openUrl needs an http(s), mailto or tel URL.'),
    );
  };
  win.Aether.utils.isRpcAllowed = isRpcAllowed;
  win.Aether.isRpcAllowed = isRpcAllowed;
  win.Aether.filterActionRequestHeaders = filterActionRequestHeaders;
  win.Aether.appendQueryParams = appendQueryParams;
  // Untrusted-route navigation guards; dropped from fully trusted builds.
  if (
    !(typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) &&
    !win.__ae_common_nav_bound
  ) {
    win.__ae_common_nav_bound = true;
    if (typeof win.Aether.navigate === 'function') {
      const origNavigate = win.Aether.navigate;
      win.Aether.navigate = (
        targetUrl: string | number,
        options?: {replace?: boolean; transition?: string},
      ) => {
        if (!isRuntimeRouteTrusted(win)) {
          navigateSafe(
            targetUrl,
            options,
            (r, opts) => origNavigate(r, opts),
            false,
          );
          return;
        }
        return origNavigate(targetUrl, options);
      };
      if (win.Aether.router) {
        win.Aether.router.push = (t: string, o?: any) =>
          win.Aether.navigate(t, o);
        win.Aether.router.replace = (t: string, o?: any) =>
          win.Aether.navigate(t, {...o, replace: true});
      }
    }
    win.addEventListener(
      'click',
      (e: MouseEvent) => {
        if (
          e.defaultPrevented ||
          isRuntimeRouteTrusted(win) ||
          (e.target as HTMLElement | null)?.closest?.(
            `[${AE.ATTR_SVG_HITS}="true"]`,
          )
        ) {
          return;
        }
        const raw = (e.target as HTMLElement | null)?.closest(
          `[${AE.ATTR_TO}], a[href]`,
        ) as HTMLElement | null;
        const navEl = (win.Aether._resolveClick?.(e.target, raw) ??
          raw) as HTMLElement | null;
        if (
          !navEl ||
          (navEl.tagName === 'INPUT' &&
            !/^(?:checkbox|radio)$/.test((navEl as HTMLInputElement).type)) ||
          navEl.tagName === 'TEXTAREA'
        ) {
          return;
        }
        const toAttr = navEl.getAttribute(AE.ATTR_TO)?.trim() ?? '';
        const hrefAttr = navEl.getAttribute('href')?.trim() ?? '';
        const navAttr = toAttr || hrefAttr;
        if (!navAttr) return;
        e.preventDefault();
        const go = () =>
          win.Aether.navigate?.(navAttr, {
            transition: navEl.getAttribute(AE.ATTR_TRANSITION) || undefined,
            replace: navEl.getAttribute(AE.ATTR_REPLACE) === 'true',
          });
        if (!win.Aether.runRateLimited?.(navEl, navAttr, 'click', go)) go();
      },
      true,
    );
  }
  win.AetherPlugins = win.AetherPlugins ?? {};
  if (!win.AetherPlugins.common) {
    win.AetherPlugins.common = {
      name: 'common',
      init: initCommon,
      now,
      slice,
      findClosestAttr,
      normalizeRouteKey,
      resolveBasePathTarget,
      routeTrustKey,
      isRouteTrustedByPatterns,
      verifyRouteResponse,
      trustFromResponse,
      observeViewport,
      unobserveViewport,
      navigateSafe,
      isRpcAllowed,
    };
  }
}
