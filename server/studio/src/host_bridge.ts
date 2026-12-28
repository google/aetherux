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

/**
 * Aether Studio Host Bridge Agent
 *
 * Embedded in guest viewport iframe during development mode to relay console
 * logs, telemetry metrics, navigation events, and receive workbench commands.
 */

// @ts-nocheck
(() => {
  const isEmbedded = Boolean(window.parent && window.parent !== window);

  function isSameOriginParent(): boolean {
    if (!isEmbedded) return false;
    const origin = window.location?.origin;
    if (!origin || origin === 'null') return false;
    try {
      return Boolean(window.frameElement);
    } catch (_) {
      return false;
    }
  }

  function isTrustedParentMessage(event: MessageEvent): boolean {
    if (!isEmbedded || event.source !== window.parent) return false;
    const origin = window.location?.origin;
    if (!origin || origin === 'null') return false;
    return event.origin === origin;
  }

  function postToStudioParent(message: any) {
    if (!isSameOriginParent()) return;
    try {
      window.parent.postMessage(message, window.location.origin);
    } catch (e) {}
  }

  // 1. Deduplication & Burst Debouncer (1-second fingerprint window)
  const recentFingerprints = new Map<string, {timer: any; count: number}>();

  function dispatchClientLog(entry: {
    level: string;
    tag: string;
    source?: string;
    message: string;
    stack?: string;
    file?: string;
    lineno?: number;
    colno?: number;
    route?: string;
    url?: string;
    metadata?: any;
  }) {
    if (!entry.source) {
      entry.source = isEmbedded ? 'web:studio_viewport' : 'web:browser';
    }
    if (!entry.route && typeof window !== 'undefined' && window.location) {
      entry.route = window.location.pathname || '/';
    }
    if (!entry.url && typeof window !== 'undefined' && window.location) {
      entry.url = window.location.href;
    }

    const fingerprint = `${entry.level}|${entry.tag}|${entry.message}|${entry.file || ''}|${entry.lineno || ''}`;
    const existing = recentFingerprints.get(fingerprint);
    if (existing) {
      existing.count++;
      return;
    }

    const tracker = {
      count: 1,
      timer: setTimeout(() => {
        recentFingerprints.delete(fingerprint);
      }, 1000),
    };
    recentFingerprints.set(fingerprint, tracker);

    // Forward structured entry to Studio UI if embedded
    if (isEmbedded) {
      postToStudioParent({
        type: 'AE_CLIENT_LOG_ENTRY',
        entry: {...entry, occurrences: 1},
      });
    }

    // Asynchronously send to aether_server telemetry ingestion endpoint
    try {
      const payload = JSON.stringify(entry);
      if (typeof navigator !== 'undefined' && navigator.sendBeacon) {
        const blob = new Blob([payload], {type: 'application/json'});
        navigator.sendBeacon('/_aether/api/dev/logs', blob);
      } else {
        fetch('/_aether/api/dev/logs', {
          method: 'POST',
          headers: {'Content-Type': 'application/json'},
          body: payload,
          keepalive: true,
        }).catch(() => {});
      }
    } catch (e) {}
  }

  // 2. Uncaught Exception & Resource 404 Interception (Capturing Phase)
  window.addEventListener(
    'error',
    (event: any) => {
      const target = event.target as HTMLElement | null;
      if (target && target !== (window as any)) {
        const tagName = (target.tagName || '').toUpperCase();
        if (
          tagName === 'IMG' ||
          tagName === 'SCRIPT' ||
          tagName === 'LINK' ||
          tagName === 'SOURCE'
        ) {
          const rel = (target.getAttribute('rel') || '').toLowerCase();
          if (tagName === 'LINK' && rel === 'compression-dictionary') {
            return;
          }
          const url = (target as any).src || (target as any).href || '';
          dispatchClientLog({
            level: 'ERROR',
            tag: 'Network',
            message: `Resource 404 / load failed on <${tagName.toLowerCase()}>: ${url}`,
            metadata: {tagName, url},
          });
          return;
        }
      }

      const errorObj = event.error;
      dispatchClientLog({
        level: 'ERROR',
        tag: 'WebRuntime',
        message: event.message || 'Uncaught JavaScript error',
        file: event.filename || '',
        lineno: event.lineno,
        colno: event.colno,
        stack: errorObj?.stack || '',
      });
    },
    true,
  );

  // 3. Unhandled Promise Rejections
  window.addEventListener('unhandledrejection', (event: any) => {
    const reason = event.reason;
    const msg =
      reason instanceof Error
        ? reason.message
        : String(reason || 'Unhandled Promise Rejection');
    const stack = reason instanceof Error ? reason.stack : '';
    dispatchClientLog({
      level: 'ERROR',
      tag: 'WebRuntime',
      message: `Unhandled Promise Rejection: ${msg}`,
      stack,
    });
  });

  // 4. HTTP Fetch Interceptor for 4xx/5xx network failures
  if (typeof window.fetch === 'function') {
    const origFetch = window.fetch;
    window.fetch = async function (...args) {
      try {
        const resp = await origFetch.apply(this, args);
        if (!resp.ok && resp.status >= 400) {
          const urlStr =
            typeof args[0] === 'string' ? args[0] : (args[0] as any)?.url || '';
          if (!urlStr.includes('/_aether/api/dev/logs')) {
            // Asynchronously clone response to extract error details without blocking
            (async () => {
              let detail = '';
              try {
                const clone = resp.clone();
                const text = await clone.text();
                if (text) {
                  try {
                    const parsed = JSON.parse(text);
                    if (
                      parsed.diagnostics &&
                      Array.isArray(parsed.diagnostics) &&
                      parsed.diagnostics.length > 0
                    ) {
                      const primaryDiag =
                        parsed.diagnostics.find(
                          (d: any) => d.severity === 'fatal',
                        ) ||
                        parsed.diagnostics.find(
                          (d: any) => d.severity === 'error',
                        ) ||
                        parsed.diagnostics.find(
                          (d: any) => d.severity === 'warning',
                        ) ||
                        parsed.diagnostics[0];
                      if (primaryDiag?.message) {
                        detail = `: ${primaryDiag.message}`;
                      }
                    } else if (parsed.message) {
                      detail = `: ${parsed.message}`;
                    } else if (parsed.error) {
                      detail = `: ${parsed.error}`;
                    } else if (
                      text.length < 200 &&
                      !text.startsWith('<!DOCTYPE')
                    ) {
                      detail = `: ${text.trim()}`;
                    }
                  } catch {
                    if (text.length < 200 && !text.startsWith('<!DOCTYPE')) {
                      detail = `: ${text.trim()}`;
                    }
                  }
                }
              } catch (_) {}

              const msg = `HTTP ${resp.status} ${resp.statusText || ''}${detail} on ${urlStr}`;
              dispatchClientLog({
                level: resp.status >= 500 ? 'ERROR' : 'WARN',
                tag: 'Network',
                message: msg,
                metadata: {status: resp.status, url: urlStr},
              });
            })();
          }
        }
        return resp;
      } catch (err) {
        const urlStr =
          typeof args[0] === 'string' ? args[0] : (args[0] as any)?.url || '';
        if (!urlStr.includes('/_aether/api/dev/logs')) {
          dispatchClientLog({
            level: 'ERROR',
            tag: 'Network',
            message: `Network fetch failed to reach ${urlStr}: ${err}`,
            metadata: {url: urlStr},
          });
        }
        throw err;
      }
    };
  }

  // 5. Console Interception
  const origDebug = console.debug;
  const origInfo = console.info;
  const origLog = console.log;
  const origWarn = console.warn;
  const origError = console.error;

  function cleanLogMessage(msg: string): string {
    return msg
      .replace(/\(Network Fetch\)/g, '(Server Request)')
      .replace(/\(Client Memory\)/g, '(Client Cache)')
      .replace(/\(Memory Cache\)/g, '(Client Cache)');
  }

  console.debug = (...args: any[]) => {
    if (origDebug) origDebug.apply(console, args);
    try {
      const raw = args.map(String).join(' ');
      dispatchClientLog({
        level: 'DEBUG',
        tag: '',
        message: cleanLogMessage(raw),
      });
    } catch (e) {}
  };

  console.info = (...args: any[]) => {
    if (origInfo) origInfo.apply(console, args);
    try {
      const raw = args.map(String).join(' ');
      dispatchClientLog({
        level: 'INFO',
        tag: '',
        message: cleanLogMessage(raw),
      });
    } catch (e) {}
  };

  console.log = (...args: any[]) => {
    if (origLog) origLog.apply(console, args);
    try {
      const raw = args.map(String).join(' ');
      dispatchClientLog({
        level: 'INFO',
        tag: '',
        message: cleanLogMessage(raw),
      });
    } catch (e) {}
  };

  console.warn = (...args: any[]) => {
    if (origWarn) origWarn.apply(console, args);
    try {
      const raw = args.map(String).join(' ');
      dispatchClientLog({
        level: 'WARN',
        tag: '',
        message: cleanLogMessage(raw),
      });
    } catch (e) {}
  };

  console.error = (...args: any[]) => {
    if (origError) origError.apply(console, args);
    try {
      const raw = args.map(String).join(' ');
      dispatchClientLog({
        level: 'ERROR',
        tag: '',
        message: cleanLogMessage(raw),
      });
    } catch (e) {}
  };

  (window as any).Aether = (window as any).Aether || {};
  (window as any).Aether.reportTelemetry = (telemetry: any) => {
    if (isEmbedded) {
      postToStudioParent({type: 'AE_TELEMETRY', telemetry});
    }
    dispatchClientLog({
      level: 'INFO',
      tag: 'Telemetry',
      message: 'Client Telemetry Snapshot',
      metadata: telemetry,
    });
  };

  // 2. Navigation State Tracking
  function stripHostLocalePrefix(rawPath: string): string {
    const locales = window.Aether?.sys?.localePrefix?.locales;
    if (!Array.isArray(locales) || locales.length === 0) {
      return rawPath;
    }
    const hasAetherPrefix = rawPath.startsWith('/_aether/');
    const inner = hasAetherPrefix ? rawPath.slice('/_aether'.length) : rawPath;
    const m = /^\/([A-Za-z0-9_-]+)(\/.*)?$/.exec(inner);
    if (!m) return rawPath;
    const seg = m[1].replace(/_/g, '-').toLowerCase();
    const matched = locales.some(
      (l: unknown) => typeof l === 'string' && l.toLowerCase() === seg,
    );
    if (!matched) return rawPath;
    const rest = m[2] || '/index';
    return hasAetherPrefix ? `/_aether${rest}` : rest;
  }

  const initialSsrPath =
    typeof window !== 'undefined' && window.location
      ? stripHostLocalePrefix(window.location.pathname)
      : '';
  let lastNotifiedStateKey = '';
  const notifyNav = (url?: string | URL | null, force: boolean = false) => {
    if (!url) url = window.location.pathname;
    let rawUrl = String(url);
    if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(rawUrl)) {
      try {
        rawUrl = new URL(rawUrl).pathname;
      } catch (_) {}
    }
    let clean = stripHostLocalePrefix(rawUrl.split(/[?#]/)[0]);
    if (clean.endsWith('.html')) clean = clean.slice(0, -5);
    else if (clean.endsWith('.json')) clean = clean.slice(0, -5);
    if (!clean) return;

    try {
      const isSubroute = Boolean(
        document.querySelector(`[ae-router] [ae-route="${clean}"]`),
      );
      const rootEl =
        document.getElementById('ae-root') ||
        document.querySelector('.ae-screen, [ae-route]');
      const rootRoute = rootEl?.getAttribute('ae-route') || clean;
      const errorEl =
        document.getElementById('ae_dev_error_root') ||
        document.getElementById('ae_dev_error_card') ||
        document.querySelector('.ae-dev-error-root');
      let aeState =
        clean === initialSsrPath ? (window as any).__AE_STATE__ : null;
      if (!aeState && clean === initialSsrPath) {
        const stateEl = document.getElementById('__AE_STATE__');
        if (stateEl && stateEl.textContent) {
          try {
            aeState = JSON.parse(stateEl.textContent);
            (window as any).__AE_STATE__ = aeState;
          } catch (_) {}
        }
      }

      // Extract diagnostics if available directly from state
      let diagnostics: any[] = [];
      try {
        if (
          Array.isArray(aeState?.diagnostics) &&
          aeState.diagnostics.length > 0
        ) {
          diagnostics = aeState.diagnostics;
        } else if (aeState?.rawDiagnosticsJson) {
          const parsed =
            typeof aeState.rawDiagnosticsJson === 'string'
              ? JSON.parse(aeState.rawDiagnosticsJson)
              : aeState.rawDiagnosticsJson;
          if (parsed && Array.isArray(parsed.diagnostics)) {
            diagnostics = parsed.diagnostics;
          }
        }
      } catch (_) {}

      if (diagnostics.length === 0 && errorEl) {
        try {
          const diagAttr = errorEl.getAttribute('data-diagnostics');
          if (diagAttr) {
            const parsed = JSON.parse(diagAttr);
            if (Array.isArray(parsed)) diagnostics = parsed;
            else if (parsed && Array.isArray(parsed.diagnostics))
              diagnostics = parsed.diagnostics;
          }
        } catch (_) {}
      }

      const hasFatalOrErrorDiag = diagnostics.some((d: any) => {
        const sev = String(d?.severity || '').toLowerCase();
        return sev === 'fatal' || sev === 'error';
      });
      const hasFatalError =
        Boolean(errorEl) ||
        Boolean(aeState?.isCompilerError) ||
        hasFatalOrErrorDiag;
      const hasActualWarnings = diagnostics.some((d: any) => {
        const sev = String(d?.severity || '').toLowerCase();
        return sev === 'warning' || sev === 'warn';
      });
      const hasWarnings = !hasFatalError && hasActualWarnings;

      const stateKey = `${clean}:${hasFatalError}:${hasWarnings}:${diagnostics.length}`;
      if (stateKey === lastNotifiedStateKey && !force) {
        return;
      }
      lastNotifiedStateKey = stateKey;

      const rawCacheTier = rootEl?.getAttribute('ae-cache-tier');
      const cacheTier =
        rawCacheTier && rawCacheTier !== 'Server' ? rawCacheTier : undefined;
      postToStudioParent({
        type: 'AE_NAVIGATE',
        file: isSubroute ? rootRoute : clean,
        route: clean,
        isSubroute,
        has_error: hasFatalError,
        has_warnings: hasWarnings,
        hasError: hasFatalError,
        hasWarnings: hasWarnings,
        diagnostics: diagnostics.length > 0 ? diagnostics : undefined,
        cacheTier,
      });
    } catch (e) {}
  };

  const origPush = window.history.pushState;
  window.history.pushState = function (...args: any[]) {
    const res = origPush.apply(this, args);
    notifyNav(args[2] || window.location.pathname, false);
    return res;
  };

  const origReplace = window.history.replaceState;
  window.history.replaceState = function (...args: any[]) {
    const res = origReplace.apply(this, args);
    notifyNav(args[2] || window.location.pathname, false);
    return res;
  };

  window.addEventListener('popstate', () =>
    notifyNav(window.location.pathname, false),
  );
  if (
    document.readyState === 'complete' ||
    document.readyState === 'interactive'
  ) {
    notifyNav(window.location.pathname, false);
  } else {
    document.addEventListener('DOMContentLoaded', () =>
      notifyNav(window.location.pathname, false),
    );
  }
  window.addEventListener('load', () =>
    notifyNav(window.location.pathname, false),
  );

  // 3. Header Parsing Helpers
  function parseServerTimingHeader(
    headerStr?: string | null,
  ): Record<string, {dur: number; desc: string}> {
    const result: Record<string, {dur: number; desc: string}> = {};
    if (!headerStr) return result;
    const entries = headerStr.split(',');
    for (const entry of entries) {
      const parts = entry.trim().split(';');
      const name = parts[0]?.trim();
      let dur = 0;
      let desc = '';
      for (let i = 1; i < parts.length; i++) {
        const p = parts[i].trim();
        if (p.startsWith('dur=')) {
          dur = parseFloat(p.slice(4)) || 0;
        } else if (p.startsWith('desc=')) {
          desc = p.slice(5).replace(/^\"(.*)\"$/, '$1');
        }
      }
      if (name) {
        result[name] = {dur, desc};
      }
    }
    return result;
  }

  function parseCacheStatusHeader(
    headerStr?: string | null,
    timings?: Record<string, {dur: number; desc: string}>,
  ): {tier: string; detail: string} {
    // 1. If timings contain an explicit "cache" entry from Server-Timing
    if (timings && timings.cache && timings.cache.desc) {
      const desc = timings.cache.desc;
      let tier = 'Server Memory';
      if (desc.includes('Client')) {
        tier = 'Client Memory';
      } else if (
        desc.includes('JIT') ||
        desc.includes('Compiler') ||
        desc.includes('Compile')
      ) {
        tier = 'JIT Compiled';
      } else if (desc.includes('Disk')) {
        tier = 'Server Disk';
      } else if (desc.includes('Static') || desc.includes('CDN')) {
        tier = 'Static CDN';
      } else if (desc.includes('Memory')) {
        tier = 'Server Memory';
      }
      return {tier, detail: desc};
    }

    // 2. If JIT compile timing is present and > 0, it is JIT Compiled
    if (timings && timings.compile && timings.compile.dur > 0) {
      return {tier: 'JIT Compiled', detail: 'JIT Compiler'};
    }

    // 3. If any other server timings are present (resolve, ssr, io), it was served by Server Memory
    if (
      timings &&
      ((timings.resolve && timings.resolve.dur >= 0) ||
        (timings.ssr && timings.ssr.dur > 0) ||
        (timings.io && timings.io.dur > 0))
    ) {
      return {tier: 'Server Memory', detail: 'Server Memory'};
    }

    // 4. Parse RFC 9211 Cache-Status header if available
    if (headerStr) {
      let detail = 'Server Memory';
      const detailMatch = headerStr.match(/detail=\"([^\"]+)\"/);
      if (detailMatch) {
        detail = detailMatch[1];
      }
      let tier = 'Server Memory';
      if (headerStr.includes('Client') || detail.includes('Client')) {
        tier = 'Client Memory';
      } else if (headerStr.includes('fwd=uri-miss') || detail.includes('JIT')) {
        tier = 'JIT Compiled';
      } else if (detail.includes('Disk')) {
        tier = 'Server Disk';
      } else if (detail.includes('Memory')) {
        tier = 'Server Memory';
      } else if (detail.includes('Static')) {
        tier = 'Static CDN';
      }
      return {tier, detail};
    }

    // 5. Default fallback when no network/server activity occurred
    return {tier: 'Client Memory', detail: 'Client Memory'};
  }

  const nodeMetricsCache = new Map<
    string,
    Promise<{nodeCount: number; treeDepth: number}>
  >();

  function getCurrentManifestLfh(): string {
    try {
      const el = document.getElementById('__AE_MANIFEST__');
      if (el && el.textContent) {
        const parsed = JSON.parse(el.textContent);
        if (parsed && typeof parsed.lfh === 'string') {
          return parsed.lfh;
        }
      }
    } catch (_) {}
    return '';
  }

  function fetchServerNodeMetrics(
    route: string,
    etagOrLfh?: string,
  ): Promise<{nodeCount: number; treeDepth: number}> {
    const cleanRoute =
      stripHostLocalePrefix(
        String(route || window.location.pathname || '/')
          .split(/[?#]/)[0]
          .replace(/\.(html|json)$/, ''),
      ) || '/';
    const versionKey = etagOrLfh || getCurrentManifestLfh();
    const cacheKey = `${cleanRoute}|${versionKey}`;
    const cached = nodeMetricsCache.get(cacheKey);
    if (cached) {
      return cached;
    }
    const promise = fetch(
      `/_aether/api/dev/node_metrics?route=${encodeURIComponent(cleanRoute)}`,
      {headers: {Accept: 'application/json'}},
    )
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (data && typeof data.node_count === 'number') {
          return {
            nodeCount: Number(data.node_count) || 0,
            treeDepth: Number(data.tree_depth) || 0,
          };
        }
        nodeMetricsCache.delete(cacheKey);
        return {nodeCount: 0, treeDepth: 0};
      })
      .catch(() => {
        nodeMetricsCache.delete(cacheKey);
        return {nodeCount: 0, treeDepth: 0};
      });
    nodeMetricsCache.set(cacheKey, promise);
    return promise;
  }

  function utf8ByteLength(str: string): number {
    try {
      return new TextEncoder().encode(str).length;
    } catch (e) {
      return str.length;
    }
  }

  let lastCompressionRatio = 1;
  let lastGlobalCssBytes = 0;
  let lastGlobalJsBytes = 0;
  try {
    lastGlobalCssBytes =
      Number(sessionStorage.getItem('__ae_global_css_bytes__')) || 0;
    lastGlobalJsBytes =
      Number(sessionStorage.getItem('__ae_global_js_bytes__')) || 0;
  } catch (_) {}

  function recordGlobalBundleBytes(cssBytes: number, jsBytes: number) {
    if (cssBytes > 0) {
      lastGlobalCssBytes = cssBytes;
      try {
        sessionStorage.setItem('__ae_global_css_bytes__', String(cssBytes));
      } catch (_) {}
    }
    if (jsBytes > 0) {
      lastGlobalJsBytes = jsBytes;
      try {
        sessionStorage.setItem('__ae_global_js_bytes__', String(jsBytes));
      } catch (_) {}
    }
  }

  function resolveGlobalBundleBytesFromResources() {
    let resourceGlobalCssBytes = 0;
    let resourceGlobalJsBytes = 0;
    try {
      const resources = performance.getEntriesByType(
        'resource',
      ) as PerformanceResourceTiming[];
      for (let i = 0; i < resources.length; i++) {
        const r = resources[i];
        const size =
          r.encodedBodySize || r.decodedBodySize || r.transferSize || 0;
        if (size > 0) {
          if (r.name.includes('/_aether/styles/aether.')) {
            resourceGlobalCssBytes = size;
          } else if (r.name.includes('/_aether/scripts/aether.')) {
            resourceGlobalJsBytes = size;
          }
        }
      }
    } catch (_) {}
    return {resourceGlobalCssBytes, resourceGlobalJsBytes};
  }

  const routePayloadCache = new Map<
    string,
    {
      routeBytes: number;
      routeHtmlBytes: number;
      routeCssBytes: number;
      routeJsBytes: number;
      inlinedCssBytes: number;
      inlinedJsBytes: number;
    }
  >();

  function normalizeRouteKeyForCache(routeKey: string): string {
    const clean =
      routeKey
        .split(/[?#]/)[0]
        .replace(/\.(tsx|ts|jsx|js|kt|kts|md|html|json)$/, '') || '/index';
    return clean.startsWith('/') ? clean : `/${clean}`;
  }

  function cacheRoutePayload(
    routeKey: string,
    entry: {
      routeBytes: number;
      routeHtmlBytes: number;
      routeCssBytes: number;
      routeJsBytes: number;
      inlinedCssBytes: number;
      inlinedJsBytes: number;
    },
  ) {
    if (!routeKey) return;
    const clean = normalizeRouteKeyForCache(routeKey);
    routePayloadCache.set(clean, entry);
    if (clean === '/index') routePayloadCache.set('/', entry);
    if (clean === '/') routePayloadCache.set('/index', entry);
  }

  function getCachedRoutePayload(routeKey: string) {
    if (!routeKey) return undefined;
    const clean = normalizeRouteKeyForCache(routeKey);
    return routePayloadCache.get(clean);
  }

  function calculatePayloadBreakdown(
    nav?: PerformanceNavigationTiming | null,
    fallbackRatio = 1,
  ) {
    try {
      let rawGlobalCssBytes = 0;
      let rawRouteCssBytes = 0;
      const styleEls = document.querySelectorAll('style');
      for (let i = 0; i < styleEls.length; i++) {
        const el = styleEls[i];
        if (el.hasAttribute('ae-styles')) {
          rawGlobalCssBytes += utf8ByteLength(el.outerHTML);
        } else {
          rawRouteCssBytes += utf8ByteLength(el.outerHTML);
        }
      }

      let rawGlobalJsBytes = 0;
      let rawFrameworkInlineJsBytes = 0;
      let rawInlinedRouteJsBytes = 0;
      const scriptEls = document.querySelectorAll('script');
      for (let i = 0; i < scriptEls.length; i++) {
        const el = scriptEls[i];
        if (el.hasAttribute('src')) continue;
        if (el.id === '__AE_BRIDGE__') continue;
        if (el.getAttribute('type') === 'application/json') continue;
        if (el.hasAttribute('ae-route-script')) {
          rawInlinedRouteJsBytes += utf8ByteLength(el.outerHTML);
        } else if (el.id === '__AE_RUNTIME__') {
          rawGlobalJsBytes += utf8ByteLength(el.outerHTML);
        } else {
          rawFrameworkInlineJsBytes += utf8ByteLength(el.outerHTML);
        }
      }

      let sysRouteJsBytes = 0;
      const sysEl = document.getElementById('__AE_SYSTEM__');
      if (sysEl && sysEl.textContent) {
        try {
          const parsedSys = JSON.parse(sysEl.textContent);
          sysRouteJsBytes = Number(parsedSys?.route_js_bytes) || 0;
        } catch (_) {}
      }
      const routeScriptEl = document.querySelector('script[ae-route-script]');
      const attrRouteBytes =
        Number(routeScriptEl?.getAttribute('ae-route-bytes')) || 0;
      const rawRouteJsBytes =
        sysRouteJsBytes || attrRouteBytes || rawInlinedRouteJsBytes;

      const bridgeScriptEl = document.getElementById('__AE_BRIDGE__');
      const devPillEl = document.getElementById('__ae_dev_pill__');
      const devPillScriptEl = document.querySelector(
        'script[src*="dev_pill.js"]',
      );
      let diagBytes = 0;
      const stateEl = document.getElementById('__AE_STATE__');
      if (stateEl && stateEl.textContent) {
        try {
          const parsedState = JSON.parse(stateEl.textContent);
          if (Array.isArray(parsedState?.diagnostics)) {
            diagBytes = utf8ByteLength(
              ',"diagnostics":' + JSON.stringify(parsedState.diagnostics),
            );
          }
        } catch (err) {}
      }

      const rawDevOnlyBytes =
        (bridgeScriptEl ? utf8ByteLength(bridgeScriptEl.outerHTML) : 0) +
        (devPillEl ? utf8ByteLength(devPillEl.outerHTML) : 0) +
        (devPillScriptEl ? utf8ByteLength(devPillScriptEl.outerHTML) : 0) +
        diagBytes;

      const decodedTotal =
        nav && nav.decodedBodySize > 0
          ? nav.decodedBodySize
          : utf8ByteLength(document.documentElement.outerHTML);
      const encodedTotal =
        nav && (nav.encodedBodySize || nav.transferSize)
          ? nav.encodedBodySize || nav.transferSize
          : 0;

      const rawRouteHtmlBytes = Math.max(
        0,
        decodedTotal -
          rawGlobalCssBytes -
          rawGlobalJsBytes -
          rawFrameworkInlineJsBytes -
          rawRouteCssBytes -
          rawInlinedRouteJsBytes -
          rawDevOnlyBytes,
      );
      const rawRouteBytes =
        rawRouteHtmlBytes + rawRouteCssBytes + rawRouteJsBytes;

      const ratio =
        decodedTotal > 0 && encodedTotal > 0
          ? encodedTotal / decodedTotal
          : fallbackRatio;

      const {resourceGlobalCssBytes, resourceGlobalJsBytes} =
        rawGlobalCssBytes === 0 || rawGlobalJsBytes === 0
          ? resolveGlobalBundleBytesFromResources()
          : {resourceGlobalCssBytes: 0, resourceGlobalJsBytes: 0};

      const inlinedCssBytes =
        rawGlobalCssBytes > 0
          ? Math.round(rawGlobalCssBytes * ratio)
          : resourceGlobalCssBytes;
      const inlinedJsBytes =
        rawGlobalJsBytes > 0
          ? Math.round(rawGlobalJsBytes * ratio)
          : resourceGlobalJsBytes;
      recordGlobalBundleBytes(inlinedCssBytes, inlinedJsBytes);

      return {
        routeBytes: Math.round(rawRouteBytes * ratio),
        routeHtmlBytes: Math.round(rawRouteHtmlBytes * ratio),
        routeCssBytes: Math.round(rawRouteCssBytes * ratio),
        routeJsBytes: Math.round(rawRouteJsBytes * ratio),
        inlinedCssBytes: inlinedCssBytes || lastGlobalCssBytes,
        inlinedJsBytes: inlinedJsBytes || lastGlobalJsBytes,
        ratio,
      };
    } catch (e) {
      const fallback = (nav && (nav.encodedBodySize || nav.transferSize)) || 0;
      return {
        routeBytes: fallback,
        routeHtmlBytes: fallback,
        routeCssBytes: 0,
        routeJsBytes: 0,
        inlinedCssBytes: lastGlobalCssBytes,
        inlinedJsBytes: lastGlobalJsBytes,
        ratio: fallbackRatio,
      };
    }
  }

  // 4. Initial Navigation Timing Reporter
  function reportInitialNavigationTiming() {
    try {
      const navEntries = performance.getEntriesByType(
        'navigation',
      ) as PerformanceNavigationTiming[];
      const nav = navEntries && navEntries[0];
      const serverTimingList = (nav && (nav as any).serverTiming) || [];
      const timings: Record<string, {dur: number; desc: string}> = {};
      for (const st of serverTimingList) {
        timings[st.name] = {dur: st.duration, desc: st.description};
      }
      const route = window.location.pathname;

      const cacheStatus = parseCacheStatusHeader(null, timings);
      const payload = calculatePayloadBreakdown(nav, lastCompressionRatio);
      if (payload.ratio > 0) {
        lastCompressionRatio = payload.ratio;
      }
      cacheRoutePayload(route, {
        routeBytes: payload.routeBytes,
        routeHtmlBytes: payload.routeHtmlBytes,
        routeCssBytes: payload.routeCssBytes,
        routeJsBytes: payload.routeJsBytes,
        inlinedCssBytes: payload.inlinedCssBytes,
        inlinedJsBytes: payload.inlinedJsBytes,
      });

      fetchServerNodeMetrics(route).then((treeStats) => {
        postToStudioParent({
          type: 'AE_TELEMETRY',
          source: 'aether_viewport_iframe',
          payload: {
            eventType: 'INITIAL_PAGE_LOAD',
            timestamp: Date.now(),
            route: route,
            timings: timings,
            cacheStatus: cacheStatus,
            egressBytes: payload.routeBytes,
            routeHtmlBytes: payload.routeHtmlBytes,
            routeCssBytes: payload.routeCssBytes,
            routeJsBytes: payload.routeJsBytes,
            inlinedCssBytes: payload.inlinedCssBytes,
            inlinedJsBytes: payload.inlinedJsBytes,
            nodeCount: treeStats.nodeCount,
            treeDepth: treeStats.treeDepth,
          },
        });
      });
    } catch (e) {}
  }

  if (document.readyState === 'complete') {
    reportInitialNavigationTiming();
  } else {
    window.addEventListener('load', () => reportInitialNavigationTiming());
  }

  // 5. Lifecycle Event Listeners
  window.addEventListener('aether:init-complete', (e: any) => {
    const d = (e && e.detail) || {};
    const renderMs =
      typeof d.renderDurationMs === 'number' ? d.renderDurationMs : 0;
    const actMs =
      typeof d.activationDurationMs === 'number' ? d.activationDurationMs : 0;
    const route = d.route || window.location.pathname;
    fetchServerNodeMetrics(route).then((treeStats) => {
      postToStudioParent({
        type: 'AE_TELEMETRY',
        source: 'aether_viewport_iframe',
        payload: {
          eventType: 'RENDER_COMPLETE',
          timestamp: Date.now(),
          route: route,
          nodeCount: treeStats.nodeCount,
          treeDepth: treeStats.treeDepth,
          metrics: {
            renderDurationMs: renderMs,
            activationDurationMs: actMs,
          },
        },
      });
    });
  });

  window.addEventListener('aether:navigation-complete', (e: any) => {
    const d = (e && e.detail) || {};
    const route = d.route || window.location.pathname;
    const headers = d.headers;
    let timingStr = '';
    let cacheStatusStr = '';
    let wireTotal = 0;
    let etag = '';

    if (headers) {
      if (typeof headers.get === 'function') {
        timingStr =
          headers.get('server-timing') || headers.get('Server-Timing') || '';
        cacheStatusStr =
          headers.get('cache-status') || headers.get('Cache-Status') || '';
        const hdrLen = parseInt(
          headers.get('content-length') || headers.get('Content-Length') || '0',
          10,
        );
        if (hdrLen > 0) wireTotal = hdrLen;
        etag = headers.get('etag') || headers.get('ETag') || '';
      } else if (typeof headers === 'object') {
        timingStr = headers['server-timing'] || headers['Server-Timing'] || '';
        cacheStatusStr =
          headers['cache-status'] || headers['Cache-Status'] || '';
        const hdrLen = parseInt(
          headers['content-length'] || headers['Content-Length'] || '0',
          10,
        );
        if (hdrLen > 0) wireTotal = hdrLen;
        etag = headers['etag'] || headers['ETag'] || '';
      }
    }

    let latestResource: any = null;
    try {
      const cleanStem = route.replace(/\.(html|json)$/, '') || '/index';
      const entries = performance
        .getEntriesByType('resource')
        .filter((r) => r.name.includes(cleanStem));
      latestResource = entries[entries.length - 1] as any;
    } catch (err) {}

    let timings = parseServerTimingHeader(timingStr);
    if (Object.keys(timings).length === 0 && latestResource) {
      if (
        latestResource.serverTiming &&
        latestResource.serverTiming.length > 0
      ) {
        for (const st of latestResource.serverTiming) {
          timings[st.name] = {dur: st.duration, desc: st.description};
        }
      }
    }
    if (!wireTotal && latestResource) {
      wireTotal =
        latestResource.encodedBodySize || latestResource.transferSize || 0;
    }

    let cacheStatus = parseCacheStatusHeader(cacheStatusStr, timings);
    const rootEl =
      document.getElementById('ae-root') ||
      document.querySelector('.ae-screen, [ae-route]');
    const domCacheTier = rootEl?.getAttribute('ae-cache-tier');
    const activeCacheTier = d.cacheTier || domCacheTier;

    if (d.isCacheHit || (activeCacheTier && activeCacheTier !== 'Server')) {
      const tierName = activeCacheTier || 'Client Memory';
      cacheStatus = {
        tier: tierName,
        detail: `${tierName} Cache HIT`,
      };
    }

    if (rootEl && cacheStatus.tier) {
      rootEl.setAttribute('ae-cache-tier', cacheStatus.tier);
    }

    let egressBytes = 0;
    let routeHtmlBytes = 0;
    let routeCssBytes = 0;
    let routeJsBytes = 0;
    let inlinedCssBytes = lastGlobalCssBytes;
    let inlinedJsBytes = lastGlobalJsBytes;

    const rawRouteBytes =
      typeof d.egressBytes === 'number' && d.egressBytes > 0
        ? d.egressBytes
        : 0;
    const rawRouteHtml =
      typeof d.routeHtmlBytes === 'number' && d.routeHtmlBytes > 0
        ? d.routeHtmlBytes
        : rawRouteBytes;
    const rawRouteCss =
      typeof d.routeCssBytes === 'number' && d.routeCssBytes > 0
        ? d.routeCssBytes
        : 0;
    const rawRouteJs =
      typeof d.routeJsBytes === 'number' && d.routeJsBytes > 0
        ? d.routeJsBytes
        : 0;
    const rawGlobalCss =
      typeof d.inlinedCssBytes === 'number' && d.inlinedCssBytes > 0
        ? d.inlinedCssBytes
        : 0;
    const rawGlobalJs =
      typeof d.inlinedJsBytes === 'number' && d.inlinedJsBytes > 0
        ? d.inlinedJsBytes
        : 0;
    const rawTotalBytes =
      (typeof d.rawTotalBytes === 'number' && d.rawTotalBytes > 0
        ? d.rawTotalBytes
        : 0) ||
      (latestResource && latestResource.decodedBodySize > 0
        ? latestResource.decodedBodySize
        : 0);

    if (rawRouteBytes > 0) {
      const ratio =
        wireTotal > 0 && rawTotalBytes > 0
          ? wireTotal / rawTotalBytes
          : lastCompressionRatio;
      if (wireTotal > 0 && rawTotalBytes > 0) {
        lastCompressionRatio = ratio;
      }
      egressBytes = Math.round(rawRouteBytes * ratio);
      routeHtmlBytes = Math.round(rawRouteHtml * ratio);
      routeCssBytes = Math.round(rawRouteCss * ratio);
      routeJsBytes = Math.round(rawRouteJs * ratio);
      if (rawGlobalCss > 0) {
        inlinedCssBytes = Math.round(rawGlobalCss * ratio);
      }
      if (rawGlobalJs > 0) {
        inlinedJsBytes = Math.round(rawGlobalJs * ratio);
      }
      if (inlinedCssBytes === 0 || inlinedJsBytes === 0) {
        const {resourceGlobalCssBytes, resourceGlobalJsBytes} =
          resolveGlobalBundleBytesFromResources();
        if (inlinedCssBytes === 0 && resourceGlobalCssBytes > 0) {
          inlinedCssBytes = resourceGlobalCssBytes;
        }
        if (inlinedJsBytes === 0 && resourceGlobalJsBytes > 0) {
          inlinedJsBytes = resourceGlobalJsBytes;
        }
      }
      recordGlobalBundleBytes(inlinedCssBytes, inlinedJsBytes);
      cacheRoutePayload(route, {
        routeBytes: egressBytes,
        routeHtmlBytes,
        routeCssBytes,
        routeJsBytes,
        inlinedCssBytes,
        inlinedJsBytes,
      });
    } else {
      const cached = getCachedRoutePayload(route);
      if (cached) {
        egressBytes = cached.routeBytes;
        routeHtmlBytes = cached.routeHtmlBytes;
        routeCssBytes = cached.routeCssBytes;
        routeJsBytes = cached.routeJsBytes;
        inlinedCssBytes = cached.inlinedCssBytes || lastGlobalCssBytes;
        inlinedJsBytes = cached.inlinedJsBytes || lastGlobalJsBytes;
      } else {
        const fallback = calculatePayloadBreakdown(null, lastCompressionRatio);
        egressBytes = fallback.routeBytes;
        routeHtmlBytes = fallback.routeHtmlBytes;
        routeCssBytes = fallback.routeCssBytes;
        routeJsBytes = fallback.routeJsBytes;
        inlinedCssBytes = fallback.inlinedCssBytes;
        inlinedJsBytes = fallback.inlinedJsBytes;
        cacheRoutePayload(route, {
          routeBytes: egressBytes,
          routeHtmlBytes,
          routeCssBytes,
          routeJsBytes,
          inlinedCssBytes,
          inlinedJsBytes,
        });
      }
    }

    fetchServerNodeMetrics(route, etag).then((treeStats) => {
      postToStudioParent({
        type: 'AE_TELEMETRY',
        source: 'aether_viewport_iframe',
        payload: {
          eventType: 'NAVIGATION_COMPLETE',
          timestamp: Date.now(),
          route,
          timings,
          cacheStatus,
          etag,
          egressBytes,
          routeHtmlBytes,
          routeCssBytes,
          routeJsBytes,
          inlinedCssBytes,
          inlinedJsBytes,
          nodeCount: treeStats.nodeCount,
          treeDepth: treeStats.treeDepth,
        },
      });
    });
  });

  let isApplyingHostTheme = false;
  let sysThemeWatcherAttached = false;

  function applyTheme(theme: string) {
    if (!theme) return;
    const isDark =
      theme === 'dark' ||
      (theme === 'system' &&
        window.matchMedia('(prefers-color-scheme: dark)').matches);
    const resolvedTheme = isDark ? 'dark' : 'light';
    document.documentElement.classList.toggle('theme-dark', isDark);
    document.documentElement.classList.toggle('theme-light', !isDark);
    document.documentElement.setAttribute('data-theme', resolvedTheme);
    try {
      document.documentElement.style.setProperty('color-scheme', resolvedTheme);
    } catch (e) {}
    if ((window as any).Aether?.sys) {
      (window as any).Aether.sys.theme = resolvedTheme;
    }
    isApplyingHostTheme = true;
    try {
      (window as any).Aether?.applyStateUpdate?.({'sys.theme': resolvedTheme});
    } finally {
      isApplyingHostTheme = false;
    }
  }

  function applyPlatform(platform: string) {
    if (!platform) return;
    [
      'platform-android',
      'platform-ios',
      'platform-mweb',
      'platform-dweb',
    ].forEach((cls) => {
      document.documentElement.classList.remove(cls);
      if (document.body) document.body.classList.remove(cls);
    });
    const targetCls = 'platform-' + platform;
    document.documentElement.classList.add(targetCls);
    if (document.body) document.body.classList.add(targetCls);
    const sysPlatform =
      platform === 'mweb' || platform === 'dweb' ? 'web' : platform;
    const aetherWin = window as unknown as {
      Aether?: {
        sys?: {platform?: string};
        applyStateUpdate?: (u: Record<string, string>) => void;
      };
    };
    if (aetherWin.Aether?.sys) {
      aetherWin.Aether.sys.platform = sysPlatform;
    }
    aetherWin.Aether?.applyStateUpdate?.({'sys.platform': sysPlatform});
  }

  function applyTextScale(scale: any) {
    const s = String(scale || '1.0');
    const num = parseFloat(s) || 1.0;
    const px = num * 16;
    document.documentElement.style.fontSize = `${px}px`;
    document.documentElement.style.setProperty('--sys-font-scale', s);
    document.documentElement.style.setProperty('--aether-font-scale', s);
    if (document.body) {
      document.body.style.fontSize = `${px}px`;
      document.body.style.setProperty('--sys-font-scale', s);
    }
    if ((window as any).Aether?.sys) {
      (window as any).Aether.sys.fontScale = num;
    }
    (window as any).Aether?.applyStateUpdate?.({'sys.fontScale': num});
  }

  // 6. Workbench Command Message Listener
  const currentParams: Record<string, any> = {};
  let lastSyncedFrameTheme: string | undefined;

  try {
    const initUrl = new URL(window.location.href);
    const urlForce = initUrl.searchParams.get('force_recompile');
    if (urlForce === 'true' || urlForce === '1' || urlForce === 'on') {
      (window as any).forceRecompileEnabled = true;
      (window as any).prefetchEnabled = false;
    }
    const urlProfile = initUrl.searchParams.get('profile');
    if (urlProfile) {
      (window as any).compilerProfile = urlProfile;
    }
  } catch (_) {}

  window.addEventListener('message', (event) => {
    if (!isTrustedParentMessage(event)) return;
    const data = event.data;
    if (!data || typeof data !== 'object') return;
    if (
      data.type === 'aether:params' &&
      data.params &&
      typeof data.params === 'object'
    ) {
      const changedKeys = new Set<string>();
      const hadTheme = 'theme' in currentParams;
      for (const [key, val] of Object.entries(data.params)) {
        if (val === undefined) continue;
        if (key in currentParams && currentParams[key] !== val) {
          changedKeys.add(key);
        }
        currentParams[key] = val;
      }

      if (
        'theme' in data.params &&
        currentParams.theme != null &&
        (!hadTheme || changedKeys.has('theme'))
      ) {
        lastSyncedFrameTheme = String(currentParams.theme);
        applyTheme(lastSyncedFrameTheme);
      }
      if ('platform' in data.params && currentParams.platform != null) {
        applyPlatform(String(currentParams.platform));
      }
      if ('scale' in data.params || 'fontScale' in data.params) {
        applyTextScale(currentParams.scale ?? currentParams.fontScale);
      }
      if ('forceRecompile' in data.params) {
        const isForce = Boolean(currentParams.forceRecompile);
        (window as any).forceRecompileEnabled = isForce;
        (window as any).prefetchEnabled = !isForce;
      }
      if ('profile' in data.params && currentParams.profile != null) {
        (window as any).compilerProfile = String(currentParams.profile);
      }

      const profileChanged = changedKeys.has('profile');
      const epochChanged = changedKeys.has('cacheEpoch');
      const storageResetChanged = changedKeys.has('storageResetEpoch');
      const forceTurnedOn =
        changedKeys.has('forceRecompile') &&
        Boolean(currentParams.forceRecompile);

      if (storageResetChanged) {
        try {
          const aether = (
            window as Window & {
              Aether?: {clearStorage?: () => void; clearSession?: () => void};
            }
          ).Aether;
          if (typeof aether?.clearStorage === 'function') {
            aether.clearStorage();
          }
          if (typeof aether?.clearSession === 'function') {
            aether.clearSession();
          }
          const prefix = '__ae_storage__:';
          if (typeof window.name === 'string' && window.name.startsWith(prefix)) {
            const parsed = JSON.parse(window.name.slice(prefix.length));
            if (parsed && typeof parsed === 'object') {
              for (const bucket of ['local', 'session']) {
                const store = parsed[bucket];
                if (!store || typeof store !== 'object') continue;
                const keyPrefix = bucket === 'local' ? 'storage.' : 'session.';
                for (const k of Object.keys(store)) {
                  if (k.startsWith(keyPrefix)) delete store[k];
                }
              }
              window.name = prefix + JSON.stringify(parsed);
            }
          }
        } catch (_) {}
      }

      if (
        profileChanged ||
        epochChanged ||
        storageResetChanged ||
        forceTurnedOn
      ) {
        try {
          if (
            epochChanged ||
            storageResetChanged ||
            forceTurnedOn ||
            Boolean(currentParams.forceRecompile)
          ) {
            document.cookie = 'ae_cache=; Path=/; SameSite=Lax; Max-Age=0';
          }
          const u = new URL(window.location.href);
          if (currentParams.theme != null) {
            u.searchParams.set('theme', String(currentParams.theme));
          }
          if (currentParams.platform != null) {
            u.searchParams.set('platform', String(currentParams.platform));
          }
          if (currentParams.scale != null || currentParams.fontScale != null) {
            u.searchParams.set(
              'scale',
              String(currentParams.scale ?? currentParams.fontScale),
            );
          }
          if (currentParams.profile != null) {
            u.searchParams.set('profile', String(currentParams.profile));
          }
          if (
            epochChanged ||
            storageResetChanged ||
            Boolean(currentParams.forceRecompile) ||
            forceTurnedOn
          ) {
            u.searchParams.set('force_recompile', 'true');
          } else {
            u.searchParams.delete('force_recompile');
          }
          u.searchParams.set('_t', String(Date.now()));
          window.location.replace(u.toString());
        } catch (_) {}
      }
    }
  });

  function attachSysThemeWatcher() {
    if (!isEmbedded || sysThemeWatcherAttached) return;
    const aether = (window as any).Aether;
    if (!aether || typeof aether.watch !== 'function') return;
    sysThemeWatcherAttached = true;
    aether.watch('sys.theme', (nextTheme: unknown) => {
      if (isApplyingHostTheme || aether.__ae_initializing) return;
      if (nextTheme !== 'light' && nextTheme !== 'dark') return;
      lastSyncedFrameTheme = nextTheme;
      currentParams.theme = nextTheme;
      try {
        if (window.frameElement?.id === 'simulator_viewport_iframe') {
          const parentAether = (window.parent as any)?.Aether;
          if (
            parentAether?.storage &&
            parentAether.storage.viewportTheme !== nextTheme
          ) {
            parentAether.storage.viewportTheme = nextTheme;
          }
        }
      } catch (_) {}
    });
  }

  function syncFrameElementParams() {
    if (!isEmbedded) return;
    attachSysThemeWatcher();
    try {
      const frameEl = window.frameElement;
      if (!frameEl) return;
      const raw = frameEl.getAttribute('ae-params');
      const parsed: Record<string, any> = raw ? JSON.parse(raw) : {};
      if (frameEl.id === 'simulator_viewport_iframe') {
        try {
          const storedTheme = localStorage.getItem('storage.viewportTheme');
          if (storedTheme !== null) {
            const parsedTheme = JSON.parse(storedTheme);
            if (
              parsedTheme === 'light' ||
              parsedTheme === 'dark' ||
              parsedTheme === 'system'
            ) {
              parsed.theme = parsedTheme;
            }
          }
        } catch (_) {}
      }
      if (parsed.theme != null) {
        const nextFrameTheme = String(parsed.theme);
        if (lastSyncedFrameTheme !== nextFrameTheme) {
          lastSyncedFrameTheme = nextFrameTheme;
          currentParams.theme = parsed.theme;
          applyTheme(nextFrameTheme);
        }
      }
      if (parsed.platform != null) {
        currentParams.platform = parsed.platform;
        applyPlatform(String(parsed.platform));
      }
      if (parsed.scale != null || parsed.fontScale != null) {
        const sc = parsed.scale ?? parsed.fontScale;
        currentParams.scale = sc;
        applyTextScale(sc);
      }
    } catch (_) {}
  }

  // Signal ready to host if embedded and sync initial frame parameters
  if (isEmbedded) {
    syncFrameElementParams();
    window.addEventListener('DOMContentLoaded', syncFrameElementParams);
    window.addEventListener('load', syncFrameElementParams);
    window.addEventListener('aether:init-complete', syncFrameElementParams);
    try {
      if (window.frameElement && typeof MutationObserver !== 'undefined') {
        const frameObserver = new MutationObserver(() => {
          syncFrameElementParams();
        });
        frameObserver.observe(window.frameElement, {
          attributes: true,
          attributeFilter: ['ae-params'],
        });
      }
    } catch (_) {}
    postToStudioParent({type: 'aether:ready'});
  }
})();
