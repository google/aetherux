import {AE} from '../constants';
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

import {installAetherFetch} from '../fetch';
import type {AetherLayoutPayload, CacheEntry} from './common';
import {
  activeAppLocale,
  isBackgroundActivityPermitted,
  isRuntimeRouteTrusted,
  isUntrustedRouteBlocked,
  normalizeRouteKey,
  observeViewport,
  resolveBasePathTarget,
  splitLocalePrefix,
  stripAppBase,
  trustFromResponse,
  verifyRouteResponse,
} from './common';
import {
  ATTR_ROUTE_SCRIPT,
  ROUTE_DOCUMENT_ACCEPT,
  ROUTE_DOCUMENT_MEDIA_TYPES,
  computeDocumentByteMetrics,
  fetchRouteDocument,
  isRouteScriptUrl,
  markRouteScriptExecuted,
  readRouteDocument,
  routeDocumentUrl,
} from './route_document';

// The client-header `Aether.fetch` this plugin's requests go through.
installAetherFetch();

export interface RouteCachePluginOptions {
  maxEntries?: number;
  ttlSeconds?: number;
  staleTimeSeconds?: number;
}

export type PrefetchMode = 'viewport' | 'hover' | 'none';

const prefetchedUrlSet = new Set<string>();

const HOVER_DEBOUNCE_MS = 65;
const MAX_CONCURRENT_PREFETCH = 2;

export function getEffectivePrefetchMode(
  el?: HTMLElement | null,
): 'hover' | 'viewport' | 'none' {
  if (el) {
    const explicit = el.getAttribute(AE.ATTR_PREFETCH);
    if (
      explicit === 'hover' ||
      explicit === 'viewport' ||
      explicit === 'none'
    ) {
      return explicit;
    }
  }

  const win = typeof window !== 'undefined' ? (window as any) : null;
  const sysPrefetch =
    win?.Aether?.state?.sys?.prefetch ||
    win?.Aether?.state?.['sys.prefetch'] ||
    win?.Aether?.sys?.prefetch ||
    win?.sys?.prefetch;
  if (
    sysPrefetch === 'hover' ||
    sysPrefetch === 'viewport' ||
    sysPrefetch === 'none'
  ) {
    return sysPrefetch;
  }

  return 'hover';
}

function isPrefetchPermitted(): boolean {
  if (typeof window !== 'undefined') {
    if (
      window.origin === 'null' ||
      (window.location && window.location.origin === 'null')
    ) {
      return false;
    }
    if (getEffectivePrefetchMode() === 'none') {
      return false;
    }
  }
  return isBackgroundActivityPermitted();
}

export function prefetchAsset(url: string, asType?: 'style' | 'script'): void {
  if (!url || typeof document === 'undefined') return;
  const cleanUrl = url.trim();
  if (!cleanUrl || prefetchedUrlSet.has(cleanUrl)) return;
  prefetchedUrlSet.add(cleanUrl);

  if (document.querySelector(`link[href="${CSS.escape(cleanUrl)}"]`)) return;

  const link = document.createElement('link');
  link.rel = 'prefetch';
  if (asType) link.as = asType;
  link.href = cleanUrl;
  document.head.appendChild(link);
}

/**
 * Warms a route script as a module (`modulepreload`), so the import a later
 * navigation makes finds it fetched and compiled.
 */
export function prefetchRouteScript(url: string): void {
  if (
    !isRouteScriptUrl(url) ||
    typeof document === 'undefined' ||
    prefetchedUrlSet.has(url)
  )
    return;
  prefetchedUrlSet.add(url);
  if (document.querySelector(`link[href="${CSS.escape(url)}"]`)) return;
  const link = document.createElement('link');
  link.rel = 'modulepreload';
  link.href = url;
  document.head.appendChild(link);
}

export function createRouteCachePlugin(
  options?: RouteCachePluginOptions | boolean,
) {
  const opts = typeof options === 'object' && options !== null ? options : {};
  const maxEntries = opts.maxEntries || 50;
  const ttlMs = (opts.ttlSeconds || 300) * 1000;
  const staleTimeMs = (opts.staleTimeSeconds ?? 15) * 1000;
  const store = new Map<string, CacheEntry>();
  const prefetchedRoutes = new Set<string>();
  const inFlightPrefetches = new Map<string, AbortController>();
  let activeStyleHash = '';
  const toCacheKey = (route: string): string =>
    normalizeRouteKey(resolveBasePathTarget(splitLocalePrefix(route)[1]));

  function prefetch(routeStr: string, mode: PrefetchMode = 'hover'): void {
    if (
      !routeStr ||
      (window as any).prefetchEnabled === false ||
      !isPrefetchPermitted()
    )
      return;

    const rawTrim = String(routeStr).trim();
    if (
      !rawTrim ||
      rawTrim === '/' ||
      /^(\/?(router:|#)|https?:|mailto:|tel:|javascript:)/i.test(rawTrim)
    ) {
      return;
    }

    const cleanRoute = toCacheKey(routeStr);
    if (
      !cleanRoute ||
      cleanRoute === '/' ||
      /^(\/?(router:|#)|https?:|mailto:|tel:|javascript:)/i.test(cleanRoute)
    ) {
      return;
    }

    const isTrusted = isRuntimeRouteTrusted();
    if (
      !isTrusted &&
      (isUntrustedRouteBlocked(rawTrim) || isUntrustedRouteBlocked(cleanRoute))
    ) {
      return;
    }

    const currentPath =
      typeof window !== 'undefined' ? toCacheKey(window.location.pathname) : '';
    const rootEl =
      typeof document !== 'undefined'
        ? document.getElementById(AE.ID_ROOT) ||
          document.querySelector(`.${AE.CLASS_SCREEN}, [${AE.ATTR_ROUTE}]`)
        : null;
    const currentDomRoute = rootEl
      ? toCacheKey(rootEl.getAttribute(AE.ATTR_ROUTE) || '')
      : '';
    if (
      cleanRoute === currentPath ||
      (currentDomRoute && cleanRoute === currentDomRoute)
    ) {
      return;
    }

    if (
      typeof document !== 'undefined' &&
      (document.querySelector(
        `[${AE.ATTR_ROUTER}] [${AE.ATTR_ROUTE}="${CSS.escape(cleanRoute)}"]`,
      ) ||
        document.querySelector(
          `[${AE.ATTR_ROUTER}] [${AE.ATTR_ROUTE}="${CSS.escape(rawTrim)}"]`,
        ))
    ) {
      return;
    }

    if (has(cleanRoute) || inFlightPrefetches.has(cleanRoute)) return;

    // Cap maximum concurrent in-flight prefetches
    if (inFlightPrefetches.size >= MAX_CONCURRENT_PREFETCH) {
      const oldestRoute = inFlightPrefetches.keys().next().value;
      if (oldestRoute) {
        try {
          inFlightPrefetches.get(oldestRoute)?.abort();
        } catch (_) {}
        inFlightPrefetches.delete(oldestRoute);
      }
    }

    const controller =
      typeof AbortController !== 'undefined' ? new AbortController() : null;
    if (controller) inFlightPrefetches.set(cleanRoute, controller);
    prefetchedRoutes.add(cleanRoute);

    console.debug(
      `📦 [Aether Cache] Prefetching route (${mode}): "${cleanRoute}"`,
    );

    const compilerProfile = (window as any).compilerProfile;
    const activeLocale = activeAppLocale(routeStr);
    const docUrl = routeDocumentUrl(cleanRoute);
    const queryParts = ['format=spa'];
    if (compilerProfile) {
      queryParts.push(`profile=${encodeURIComponent(String(compilerProfile))}`);
    }
    if (activeLocale) {
      queryParts.push(`lang=${encodeURIComponent(activeLocale)}`);
    }
    const docFetchUrl = `${docUrl}?${queryParts.join('&')}`;
    const fetchFn: typeof fetch = (window as any).Aether?.fetch || fetch;

    fetchRouteDocument(fetchFn, docFetchUrl, {
      headers: {Accept: ROUTE_DOCUMENT_ACCEPT},
      signal: controller?.signal,
      // The user's credentials where the page's policy allows (§22).
      aetherAuth: {kind: 'route', trusted: isTrusted},
    } as RequestInit)
      .then(async (res) => {
        inFlightPrefetches.delete(cleanRoute);
        if (!verifyRouteResponse(res, ROUTE_DOCUMENT_MEDIA_TYPES)) {
          console.debug(
            `[Aether Cache] Prefetch response for "${cleanRoute}" rejected (origin, type or media type).`,
          );
          return;
        }
        if (res.status === 304) {
          if (get(cleanRoute)) {
            const entry = store.get(cleanRoute);
            if (entry) {
              entry.isComplete = true;
              entry.payload.is_trusted = trustFromResponse(
                res,
                entry.payload.is_trusted === true,
              );
            }
            return;
          }
          const offlinePlugin = (window as any).AetherPlugins?.offline;
          if (typeof offlinePlugin?.getOfflineLayout === 'function') {
            const offlinePayload =
              await offlinePlugin.getOfflineLayout(cleanRoute);
            if (
              offlinePayload &&
              (offlinePayload.html_content ||
                typeof offlinePayload === 'string')
            ) {
              const data =
                typeof offlinePayload === 'string'
                  ? {
                      route: cleanRoute,
                      html_content: offlinePayload,
                      page_title: document.title,
                    }
                  : offlinePayload;
              set(cleanRoute, data);
              const entry = store.get(cleanRoute);
              if (entry) entry.isComplete = true;
            }
          }
          return;
        }
        if (!res.ok) return;

        const headerVal = res.headers.get('X-Aether-Telemetry');
        let headerTelemetry: any = null;
        try {
          headerTelemetry = headerVal ? JSON.parse(headerVal) : null;
        } catch (_) {}
        const data: any = await readRouteDocument(res, cleanRoute);
        if (data && typeof data === 'object') {
          if (!data.telemetry && headerTelemetry) {
            data.telemetry = headerTelemetry;
          }
          if (!data.html_content) {
            const offlinePlugin = (window as any).AetherPlugins?.offline;
            if (typeof offlinePlugin?.getOfflineLayout === 'function') {
              const offlinePayload =
                await offlinePlugin.getOfflineLayout(cleanRoute);
              if (offlinePayload) {
                const cachedHtml =
                  typeof offlinePayload === 'string'
                    ? offlinePayload
                    : offlinePayload.html_content;
                if (cachedHtml) {
                  data.html_content = cachedHtml;
                }
                if (
                  !data.route_script_url &&
                  typeof offlinePayload === 'object' &&
                  offlinePayload.route_script_url
                ) {
                  data.route_script_url = offlinePayload.route_script_url;
                }
              }
            }
          }
          set(cleanRoute, data);
          const entry = store.get(cleanRoute);
          if (entry) entry.isComplete = true;

          // Proactively pre-warm all stylesheets & scripts declared by this route
          [
            data.tokens_url,
            data.style_url,
            data.route_style_url,
            ...(data.route_style_urls || []),
          ].forEach((u) => u && prefetchAsset(u, 'style'));
          if (data.is_trusted === true) {
            (data.script_urls || []).forEach((u: string) =>
              prefetchAsset(u, 'script'),
            );
          }
          if (data.route_script_url) prefetchRouteScript(data.route_script_url);
        }
      })
      .catch((err) => {
        inFlightPrefetches.delete(cleanRoute);
        if (err && err.name !== 'AbortError') {
          console.debug(
            `⚠️ [Aether Cache] Failed to prefetch route "${cleanRoute}":`,
            err,
          );
        }
      });
  }

  function get(route: string): AetherLayoutPayload | null {
    if (!route) return null;
    const cleanKey = toCacheKey(route);
    const entry = store.get(cleanKey);
    if (!entry) return null;

    if (Date.now() - entry.timestamp > ttlMs) {
      store.delete(cleanKey);
      return null;
    }

    // LRU refresh (re-insert)
    store.delete(cleanKey);
    store.set(cleanKey, entry);
    return entry.payload;
  }

  function set(route: string, payload: AetherLayoutPayload): void {
    if (!route || !payload) return;
    const cleanKey = toCacheKey(route);
    if (!cleanKey) return;

    if (payload.telemetry) {
      payload.telemetry.tier = 0;
      payload.telemetry.sub_tier = 'Client Memory';
    }

    const old = store.get(cleanKey)?.payload;
    if (old) {
      payload.html_content = payload.html_content?.trim() || old.html_content;
      payload.lfh = payload.lfh || old.lfh;
      payload.style_hash = payload.style_hash || old.style_hash;
      payload.route_script_url =
        payload.route_script_url || old.route_script_url;
      payload.sandbox_script = payload.sandbox_script || old.sandbox_script;
      payload.egressBytes = payload.egressBytes || old.egressBytes;
      payload.routeHtmlBytes = payload.routeHtmlBytes ?? old.routeHtmlBytes;
      payload.routeCssBytes = payload.routeCssBytes ?? old.routeCssBytes;
      payload.routeJsBytes = payload.routeJsBytes ?? old.routeJsBytes;
      payload.inlinedCssBytes = payload.inlinedCssBytes ?? old.inlinedCssBytes;
      payload.inlinedJsBytes = payload.inlinedJsBytes ?? old.inlinedJsBytes;
      payload.rawTotalBytes = payload.rawTotalBytes || old.rawTotalBytes;
    }

    if (payload.style_hash) {
      activeStyleHash = payload.style_hash;
    }

    // LRU Eviction
    if (store.size >= maxEntries && !store.has(cleanKey)) {
      const oldestKey = store.keys().next().value;
      if (oldestKey) {
        store.delete(oldestKey);
        prefetchedRoutes.delete(oldestKey);
      }
    }

    store.set(cleanKey, {
      route: cleanKey,
      payload,
      timestamp: Date.now(),
      lfh: payload.lfh || '',
      styleHash: payload.style_hash || activeStyleHash,
    });
  }

  function has(route: string): boolean {
    if (!route) return false;
    const entry = store.get(toCacheKey(route));
    return Boolean(entry && Date.now() - entry.timestamp <= ttlMs);
  }

  function clear(): void {
    inFlightPrefetches.forEach((c) => {
      try {
        c.abort();
      } catch (_) {}
    });
    inFlightPrefetches.clear();
    store.clear();
    prefetchedRoutes.clear();
  }

  /**
   * Warms navigation targets that asked to be warmed without a pointer
   * gesture (`viewport` strategy).
   *
   * Targets are observed and prefetched when they scroll into the viewport.
   */
  function scanPrefetchTargets(root: Element | Document = document) {
    const globalMode = getEffectivePrefetchMode();
    const scanAll = globalMode === 'viewport';
    const selector = scanAll
      ? `[${AE.ATTR_TO}], a[href], [${AE.ATTR_PREFETCH}]`
      : `[${AE.ATTR_PREFETCH}="viewport"]`;
    const els = root.querySelectorAll(selector);
    els.forEach((el) => {
      const htmlEl = el as HTMLElement;
      const mode = getEffectivePrefetchMode(htmlEl);
      if (mode !== 'viewport') return;

      observeViewport(htmlEl, (entry, unobserve) => {
        if (entry.isIntersecting) {
          // Read the target late: the href may have been rebound between the
          // scan and the intersection.
          const target =
            htmlEl.getAttribute(AE.ATTR_TO) || htmlEl.getAttribute('href');
          if (target) prefetch(target, 'viewport');
          unobserve();
        }
      });
    });
  }

  function init(ctx?: any): void {
    if (typeof document === 'undefined') return;

    if (typeof window !== 'undefined') {
      const win = window as any;
      win.Aether = win.Aether || {};
      // The raw store, not `Aether.state`: through the state plugin's proxy,
      // `state.sys` reads back a proxy, and storing that as `sys` would make
      // later `sys.*` updates skip the nested object.
      const live =
        win.Aether._liveState ?? (win.Aether.state = win.Aether.state || {});
      const sys =
        live.sys && typeof live.sys === 'object' ? live.sys : (live.sys = {});
      if (!sys.prefetch) {
        sys.prefetch =
          win?.Aether?.sys?.prefetch || win?.sys?.prefetch || 'hover';
      }

      // Check Data Saver or 2G connection
      if (
        navigator &&
        ((navigator as any).connection?.saveData === true ||
          (navigator as any).connection?.effectiveType === '2g')
      ) {
        sys.prefetch = 'none';
      }
    }

    // Read initial server-rendered style hash from DOM
    const initialStyleEl = document.querySelector(`style[${AE.ATTR_STYLES}]`);
    if (initialStyleEl) {
      const initialHash = initialStyleEl.getAttribute(AE.ATTR_STYLES);
      if (initialHash) {
        activeStyleHash = initialHash;
        (window as any).activeStylesHash = initialHash;
      }
    }

    // Refresh versioned cookie with dynamic runtime version hash for warm load detection
    const runtimeEl = document.getElementById(AE.ID_RUNTIME);
    const liveHash =
      runtimeEl?.getAttribute(AE.ATTR_HASH) ||
      runtimeEl
        ?.getAttribute('src')
        ?.match(/(?:aether[.-]|ae_)([a-zA-Z0-9_]+)\.js/)?.[1] ||
      runtimeEl?.getAttribute('src')?.match(/[?&]v=([^&]+)/)?.[1] ||
      'ae_v1';
    try {
      document.cookie = `aether_cached=${liveHash}; Path=/; Max-Age=31536000; SameSite=Lax`;
    } catch (_) {}

    // Seed initial SSR route into Tier 0A In-Memory Cache
    const rootEl =
      document.getElementById(AE.ID_ROOT) ||
      document.querySelector(`.${AE.CLASS_SCREEN}, [${AE.ATTR_ROUTE}]`);
    const rawRoute =
      rootEl?.getAttribute(AE.ATTR_ROUTE) ||
      (typeof window !== 'undefined' ? window.location.pathname : '');
    const initRoute = toCacheKey(rawRoute);
    if (rootEl && initRoute) {
      let lfh = '';
      let revalidate_seconds = 0;
      const manifestEl = document.getElementById(AE.ID_MANIFEST);
      if (manifestEl?.textContent) {
        try {
          const parsed = JSON.parse(manifestEl.textContent);
          lfh = parsed.lfh ?? '';
          revalidate_seconds = parsed.revalidate_seconds ?? 0;
        } catch (e) {}
      }

      let initDiagnostics: any[] | undefined = undefined;
      const win = typeof window !== 'undefined' ? (window as any) : null;
      if (
        Array.isArray(win?.[AE.ID_STATE]?.diagnostics) &&
        win[AE.ID_STATE].diagnostics.length > 0
      ) {
        initDiagnostics = win[AE.ID_STATE].diagnostics;
      } else {
        const stateEl = document.getElementById(AE.ID_STATE);
        if (stateEl?.textContent) {
          try {
            const parsed = JSON.parse(stateEl.textContent);
            if (
              Array.isArray(parsed.diagnostics) &&
              parsed.diagnostics.length > 0
            ) {
              initDiagnostics = parsed.diagnostics;
            }
          } catch (_) {}
        }
      }

      // The landing page ran its route script inline; a replay of this
      // payload imports the same script by the URL the inline copy names.
      const routeScriptEl = document.querySelector(
        `script[${ATTR_ROUTE_SCRIPT}]`,
      );
      const inlineRouteScript = routeScriptEl?.getAttribute(ATTR_ROUTE_SCRIPT);
      const routeScriptUrl = isRouteScriptUrl(inlineRouteScript)
        ? inlineRouteScript
        : undefined;
      if (routeScriptUrl) {
        markRouteScriptExecuted(routeScriptUrl);
      }
      let sandboxScript: string | undefined;
      let sysRouteJsBytes = 0;
      try {
        const sys =
          win?.[AE.ID_SYSTEM] ??
          JSON.parse(
            document.getElementById(AE.ID_SYSTEM)?.textContent || '{}',
          );
        if (isRouteScriptUrl(sys?.sandbox_script))
          sandboxScript = sys.sandbox_script;
        sysRouteJsBytes = Number(sys?.route_js_bytes) || 0;
      } catch (_) {}

      const byteMetrics = computeDocumentByteMetrics(
        document,
        document.documentElement?.outerHTML || '',
        sysRouteJsBytes,
        initDiagnostics,
      );

      // The initial route's trust is the server's decision rendered into the
      // document (root attribute, then `__AE_SYSTEM__`), read once here; a
      // later render of this payload never re-reads its markup for it. The
      // document carries no ETag, so the landing route's first revalidation
      // is a full fetch that stores one.
      const initTrusted =
        typeof win?.Aether?.isCurrentRouteTrusted === 'function'
          ? win.Aether.isCurrentRouteTrusted() === true
          : rootEl.getAttribute(AE.ATTR_TRUSTED) === 'true';
      let offlineMode: string | undefined;
      try {
        const modeEl = document.getElementById(AE.ID_OFFLINE_MODE);
        if (modeEl?.textContent) {
          const parsed = JSON.parse(modeEl.textContent);
          if (typeof parsed === 'string' && parsed) offlineMode = parsed;
        }
      } catch (_) {}

      const initialPayload: AetherLayoutPayload = {
        route: initRoute,
        page_title: document.title,
        lfh,
        revalidate_seconds,
        html_content: rootEl.outerHTML,
        dynamic_state: (window as any).Aether?.state ?? {},
        diagnostics: initDiagnostics,
        route_script_url: routeScriptUrl,
        sandbox_script: sandboxScript,
        style_hash: activeStyleHash,
        is_trusted: initTrusted,
        offline_mode: offlineMode,
        ...byteMetrics,
      };
      set(initRoute, initialPayload);
      if (stripAppBase(initRoute) === '/index') {
        set('/', initialPayload);
      }
      console.debug(
        `📦 [Aether Cache] Seeded initial SSR route: "${initRoute}"`,
      );
      (window as any).AetherPlugins?.offline?.saveRouteToOfflineCache?.(
        initRoute,
        initialPayload,
        offlineMode,
      );
    }

    if (
      !(window as unknown as {__ae_initializing?: boolean}).__ae_initializing
    ) {
      scanPrefetchTargets(document);
    }

    // Re-scan prefetch targets whenever dynamic layouts or SPA screens mount
    const handleReScan = (e: any) => {
      const target = e.detail?.target;
      if (
        !target ||
        target === document ||
        target === document.body ||
        (target.nodeType === Node.ELEMENT_NODE &&
          ((target as Element).id === AE.ID_ROOT ||
            (target as Element).classList?.contains(AE.CLASS_SCREEN) ||
            (target as Element).hasAttribute?.(AE.ATTR_ROUTE)))
      ) {
        scanPrefetchTargets(target ?? document);
      }
    };
    window.addEventListener('aether:init-complete', handleReScan);

    // Debounced mouse hover & mobile touch intent prefetching listeners
    let hoverTimer: any = null;
    let activeHoverEl: HTMLElement | null = null;

    function getNavTarget(
      e: Event,
      requiredMode = 'hover',
    ): {el: HTMLElement; target: string} | null {
      const target = e.target as HTMLElement | null;
      if (!target) return null;
      const el = target.closest(
        `[${AE.ATTR_TO}], a[href], [${AE.ATTR_PREFETCH}]`,
      ) as HTMLElement | null;
      if (!el) return null;
      const mode = getEffectivePrefetchMode(el);
      if (mode !== requiredMode || mode === 'none') return null;
      const navTarget = el.getAttribute(AE.ATTR_TO) || el.getAttribute('href');
      return navTarget ? {el, target: navTarget} : null;
    }

    document.addEventListener(
      'mouseover',
      (e: MouseEvent) => {
        const item = getNavTarget(e, 'hover');
        if (!item || item.el === activeHoverEl) return;
        clearTimeout(hoverTimer);
        activeHoverEl = item.el;
        hoverTimer = setTimeout(() => {
          prefetch(item.target, 'hover');
          activeHoverEl = null;
        }, HOVER_DEBOUNCE_MS);
      },
      {capture: true, passive: true},
    );

    // Cancel prefetch intent immediately when mouse exits the link element
    document.addEventListener(
      'mouseout',
      (e: MouseEvent) => {
        if (!activeHoverEl) return;
        const related = e.relatedTarget as Node | null;
        if (!related || !activeHoverEl.contains(related)) {
          clearTimeout(hoverTimer);
          hoverTimer = null;
          activeHoverEl = null;
        }
      },
      {capture: true, passive: true},
    );

    // Fast touch-down intent for mobile touch screens with trajectory and scroll cancellation filter
    let activeTouchNav: {
      target: string;
      startX: number;
      startY: number;
    } | null = null;

    document.addEventListener(
      'touchstart',
      (e: TouchEvent) => {
        const touch = e.touches[0];
        if (!touch) return;
        const item = getNavTarget(e, 'hover');
        if (item) {
          activeTouchNav = {
            target: item.target,
            startX: touch.clientX,
            startY: touch.clientY,
          };
          prefetch(item.target, 'hover');
        }
      },
      {capture: true, passive: true},
    );

    document.addEventListener(
      'touchmove',
      (e: TouchEvent) => {
        if (!activeTouchNav) return;
        const touch = e.touches[0];
        if (!touch) return;
        const deltaX = Math.abs(touch.clientX - activeTouchNav.startX);
        const deltaY = Math.abs(touch.clientY - activeTouchNav.startY);

        // If finger moved > 10px vertically or > 15px horizontally, this is a scroll/fling gesture: abort prefetch!
        if (deltaY > 10 || deltaX > 15) {
          const cleanRoute = toCacheKey(activeTouchNav.target);
          if (inFlightPrefetches.has(cleanRoute)) {
            console.debug(
              `🚫 [Aether Cache] Aborted touch prefetch on scroll gesture: "${cleanRoute}" (deltaY=${deltaY}px, deltaX=${deltaX}px)`,
            );
            try {
              inFlightPrefetches.get(cleanRoute)?.abort();
            } catch (_) {}
            inFlightPrefetches.delete(cleanRoute);
          }
          activeTouchNav = null;
        }
      },
      {capture: true, passive: true},
    );

    document.addEventListener(
      'touchend',
      () => {
        activeTouchNav = null;
      },
      {capture: true, passive: true},
    );

    document.addEventListener(
      'touchcancel',
      () => {
        if (activeTouchNav) {
          const cleanRoute = toCacheKey(activeTouchNav.target);
          if (inFlightPrefetches.has(cleanRoute)) {
            try {
              inFlightPrefetches.get(cleanRoute)?.abort();
            } catch (_) {}
            inFlightPrefetches.delete(cleanRoute);
          }
          activeTouchNav = null;
        }
      },
      {capture: true, passive: true},
    );

    // Keyboard navigation focus listener for accessibility (0ms immediate intent)
    document.addEventListener(
      'focusin',
      (e: FocusEvent) => {
        const item = getNavTarget(e, 'hover');
        if (item) prefetch(item.target, 'hover');
      },
      {capture: true, passive: true},
    );
  }

  function getEntry(route: string): CacheEntry | null {
    if (!route) return null;
    const cleanKey = toCacheKey(route);
    const entry = store.get(cleanKey);
    if (!entry) return null;
    if (Date.now() - entry.timestamp > ttlMs) {
      if (entry.reader) {
        try {
          entry.reader.cancel('ttl_expired');
        } catch (e) {}
      }
      store.delete(cleanKey);
      prefetchedRoutes.delete(cleanKey);
      return null;
    }
    return entry;
  }

  function invalidate(route: string): void {
    if (!route) return;
    const cleanKey = toCacheKey(route);
    const entry = store.get(cleanKey);
    if (entry) {
      if (entry.reader) {
        try {
          entry.reader.cancel('invalidated');
        } catch (e) {}
      }
      store.delete(cleanKey);
      prefetchedRoutes.delete(cleanKey);
    }
  }

  const getLfhForRoute = (route: string): string | null =>
    route ? store.get(toCacheKey(route))?.lfh || null : null;

  const getEtagForRoute = (route: string): string | null =>
    route ? store.get(toCacheKey(route))?.payload?.etag || null : null;

  /**
   * The conditional-request header for a route the cache holds: the ETag the
   * server sent with the cached payload, replayed as `If-None-Match`. The
   * server salts it with its build, so a payload from an older server is
   * never confirmed as fresh. The bare content hash (`lfh`) is not sent.
   */
  const getHeaders = (targetRoute?: string): Record<string, string> => {
    const etag = targetRoute ? getEtagForRoute(targetRoute) : null;
    return etag ? {'If-None-Match': etag} : {};
  };

  function isFresh(route: string, customStaleSeconds?: number): boolean {
    if (!route) return false;
    const cleanKey = toCacheKey(route);
    const entry = store.get(cleanKey);
    if (!entry) return false;

    const seconds =
      typeof customStaleSeconds === 'number'
        ? customStaleSeconds
        : (entry.payload.revalidate_seconds ?? 0);

    if (seconds === 0) return true; // 0 = never auto-revalidate in RAM for active session
    if (seconds === -1) return false; // -1 = always stale

    return Date.now() - entry.timestamp <= seconds * 1000;
  }

  function touch(route: string): void {
    if (!route) return;
    const cleanKey = toCacheKey(route);
    const entry = store.get(cleanKey);
    if (entry) {
      entry.timestamp = Date.now();
    }
  }

  return {
    name: 'route_cache',
    init,
    get,
    getEntry,
    getLfhForRoute,
    invalidate,
    set,
    prefetch,
    has,
    isFresh,
    touch,
    staleTimeMs,
    clear,
    getHeaders,
    getEffectivePrefetchMode,
  };
}

const plugin = createRouteCachePlugin();

const win = typeof window !== 'undefined' ? (window as any) : null;
if (win) {
  win.AetherPlugins = win.AetherPlugins || {};
  win.AetherPlugins['route_cache'] = plugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('route_cache', plugin);
  }
}

export default plugin;
