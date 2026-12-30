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

import {AE, isForbiddenStateKey} from '../constants';
import {installAetherFetch} from '../fetch';
import {mountSuspenseContent} from '../suspense';
import {
  AetherLayoutPayload,
  SlotFragment,
  activeAppLocale,
  appAssetUrl,
  applyStateDeltaViaStatePlugin,
  isBackgroundActivityPermitted,
  isLocaleSwitchPending,
  isRuntimeRouteTrusted,
  isUntrustedRouteBlocked,
  localizeHref,
  normalizeRouteKey,
  resolveBasePathTarget,
  splitLocalePrefix,
  stripAppBase,
  trustFromResponse,
  verifyRouteResponse,
} from './common';
import {
  ROUTE_DOCUMENT_ACCEPT,
  ROUTE_DOCUMENT_MEDIA_TYPES,
  adoptLandingDerive,
  ensureScriptLoaded,
  fetchRouteDocument,
  isForeignRuntime,
  parseInertFragment,
  preloadRouteScript,
  readRouteDocument,
  routeDocumentUrl,
  routeScriptFromLink,
  runRouteScripts,
} from './route_document';

// The client-header `Aether.fetch` this plugin's requests go through.
installAetherFetch();

declare const ALL_ROUTES_TRUSTED: boolean;

function sandboxUntrustedDynamicState(raw: unknown): unknown {
  try {
    const parsed = typeof raw === 'string' ? JSON.parse(raw) : raw;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return raw;
    }
    const out: Record<string, unknown> = Object.create(null);
    for (const [k, v] of Object.entries(parsed)) {
      const bare = k.startsWith('state.') ? k.slice(6) : k;
      if (isForbiddenStateKey(k) || isForbiddenStateKey(bare)) continue;
      const dest =
        bare.startsWith('storage.') || bare.startsWith('session.')
          ? AE.SECURITY_SANDBOX_PREFIX + bare
          : k;
      out[dest] = v;
    }
    return out;
  } catch (_) {
    return raw;
  }
}

export interface NavInfo {
  target: string;
  prefetch: 'viewport' | 'hover' | 'none';
}

const getElById = (id: string): HTMLElement | null =>
  document.getElementById(id) ||
  document.querySelector<HTMLElement>(`[id="${CSS.escape(id)}"]`);

const getRootEl = (): HTMLElement =>
  document.getElementById(AE.ID_ROOT) ||
  document.querySelector<HTMLElement>(
    `.${AE.CLASS_SCREEN}, [${AE.ATTR_ROUTE}]`,
  ) ||
  document.body;

const cleanPathStr = (p: string): string =>
  p.split(/[?#]/)[0].replace(/^\/+|\/+$/g, '');

/**
 * Whether a navigation target is one the SPA router may take: a path on this
 * origin. Rejects any URL scheme (`https:`, `javascript:`, ...), a
 * protocol-relative URL (`//host`), a hash, a JSON/expression payload, a
 * backslash and control bytes.
 */
const isInternalNavTarget = (target: string): boolean =>
  !/^(?:[a-zA-Z][a-zA-Z0-9+.-]*:|\/\/|[#{[])/.test(target) &&
  !/[\\\x00-\x1f\x7f]/.test(target);

export function parseNavAction(
  expr: string,
  inlinePrefetch?: 'viewport' | 'hover' | null,
): NavInfo | null {
  if (!expr) return null;
  const target = resolveBasePathTarget(expr.trim());
  return target && isInternalNavTarget(target)
    ? {target, prefetch: inlinePrefetch || 'none'}
    : null;
}

export function extractNavInfoFromElement(el: HTMLElement): NavInfo | null {
  const rawTarget = el.getAttribute(AE.ATTR_TO) || el.getAttribute('href');
  const target = rawTarget ? resolveBasePathTarget(rawTarget.trim()) : null;
  return target && isInternalNavTarget(target)
    ? {
        target,
        prefetch:
          (el.getAttribute(AE.ATTR_PREFETCH) as 'viewport' | 'hover') || 'none',
      }
    : null;
}

/**
 * Deletes the live route keys `routeState` (a page's full state) does not
 * carry, so `Aether.init` writing that state leaves nothing over from the
 * previous route or visit. Client-owned keys (`storage.*`, `session.*`, `sys.*`
 * but `sys.experiments.*`, `sandbox.*`, `_aether*`) stay. A payload with no
 * state removes nothing.
 */
function dropStaleRouteState(routeState: unknown): void {
  if (routeState === undefined || routeState === null) return;
  const statePlugin = (window as any).AetherPlugins?.state;
  const stale: string[] = statePlugin?.staleRouteStateKeys?.(routeState) ?? [];
  if (stale.length === 0) return;
  const removals: Record<string, unknown> = {};
  for (const k of stale) removals[k] = undefined;
  statePlugin.applyStateUpdateImmediate(removals, {allowExperiments: true});
}

/** The id prefix of a SUSPENSE's slot (`client/web/ssr` `visitor/containers.rs`). */
const SUSPENSE_SLOT_PREFIX = 'ae_suspense_slot_';

export function applySlotFragments(
  fragments: SlotFragment[],
  root: Element | Document = document,
): void {
  for (const frag of fragments) {
    if (!frag.slot_id || !frag.html_content) continue;
    console.debug(
      `📦 [Aether SPA] Fast-mounting slot fragment "${frag.slot_id}" (timing=${frag.timing || 'immediate'}, ${frag.html_content.length} bytes)`,
    );

    if (frag.expressions?.trim()) {
      // A fragment's expressions ship in its route script; text is never run.
      console.warn(
        `[Aether SPA] Slot fragment "${frag.slot_id}" carried expression text; it was not run.`,
      );
    }

    const domFrag = parseInertFragment(frag.html_content);
    const slotEl =
      (root as HTMLElement).querySelector?.(
        `#${CSS.escape(frag.slot_id)}, [${AE.ATTR_SLOT}="${CSS.escape(frag.slot_id)}"]`,
      ) || document.getElementById(frag.slot_id);

    if (slotEl) {
      if (
        frag.timing === 'deferred' &&
        frag.slot_id.startsWith(SUSPENSE_SLOT_PREFIX)
      ) {
        // A SUSPENSE's streamed content: its FALLBACK stays up while
        // client-side suspension sources under it load (README §7 rule 4d).
        mountSuspenseContent(slotEl, domFrag, frag.slot_id);
      } else if (
        frag.timing === 'deferred' ||
        slotEl.hasAttribute(AE.ATTR_PLACEHOLDER)
      ) {
        slotEl.replaceWith(domFrag);
      } else {
        slotEl.replaceChildren(domFrag);
      }
      continue;
    }

    const tplEl =
      (root as HTMLElement).querySelector?.(
        `template#${AE.ID_TPL_PREFIX.replace(':', '\\:')}${CSS.escape(frag.slot_id)}`,
      ) || document.getElementById(`${AE.ID_TPL_PREFIX}${frag.slot_id}`);

    if (tplEl?.parentNode) {
      let startComment: Node | null = null;
      let endComment: Node | null = null;
      let curr = tplEl.nextSibling;
      while (curr) {
        if (curr.nodeType === Node.COMMENT_NODE) {
          const txt = curr.textContent?.trim();
          if (txt === `${AE.ATTR_R}:${frag.slot_id}`) startComment = curr;
          else if (startComment && txt === `/${AE.ATTR_R}:${frag.slot_id}`) {
            endComment = curr;
            break;
          }
        }
        curr = curr.nextSibling;
      }

      // Both comments are siblings (found walking nextSibling), so this is the
      // same parent as startComment's; checking the one we dereference below.
      if (startComment && endComment && endComment.parentNode) {
        const range = document.createRange();
        range.setStartAfter(startComment);
        range.setEndBefore(endComment);
        range.deleteContents();
        endComment.parentNode.insertBefore(domFrag, endComment);
      }
    }
  }
}

export {ensureScriptLoaded};

export function inferDefaultTransition(
  fromRoute: string,
  toRoute: string,
  isPopState?: boolean,
): string {
  if (isPopState) return 'slide-right';
  const cleanFrom = cleanPathStr(fromRoute);
  const cleanTo = cleanPathStr(toRoute);
  if (!cleanFrom || !cleanTo) return 'fade';
  if (cleanFrom === cleanTo) return 'none';

  const fromSegs = cleanFrom.split('/').filter(Boolean);
  const toSegs = cleanTo.split('/').filter(Boolean);

  if (fromSegs[0] !== toSegs[0]) return 'fade';
  if (
    toSegs.length > fromSegs.length &&
    fromSegs.every((s, i) => toSegs[i] === s)
  )
    return 'slide-left';
  if (
    toSegs.length < fromSegs.length &&
    toSegs.every((s, i) => fromSegs[i] === s)
  )
    return 'slide-right';
  return 'slide-left';
}

export function ensureStylesheetLoaded(linkEl: HTMLLinkElement): Promise<void> {
  if (!linkEl?.href) return Promise.resolve();
  try {
    if (linkEl.sheet && linkEl.sheet.cssRules.length >= 0)
      return Promise.resolve();
  } catch (_) {}

  return new Promise((resolve) => {
    let done = false;
    const finish = () => {
      if (!done) {
        done = true;
        resolve();
      }
    };
    linkEl.addEventListener('load', finish, {once: true});
    linkEl.addEventListener('error', finish, {once: true});
    setTimeout(finish, 150);
  });
}

function syncStylesheet(
  id: string,
  href?: string,
  attrName?: string,
  hashVal?: string,
): Promise<void> | null {
  if (!href && !hashVal) return null;
  let link = document.getElementById(id) as HTMLLinkElement | null;
  if (!link || link.tagName !== 'LINK') {
    link = document.createElement('link');
    link.id = id;
    link.rel = 'stylesheet';
    document.head.appendChild(link);
  } else if (link.rel === 'preload') {
    // A cold page's preloaded sheet not yet promoted at boot.
    link.rel = 'stylesheet';
    link.removeAttribute('as');
  }
  if (attrName && hashVal && link.getAttribute(attrName) === hashVal)
    return null;
  if (link.getAttribute('href') === href) return null;
  link.href = href || '';
  if (attrName && hashVal) link.setAttribute(attrName, hashVal);
  return ensureStylesheetLoaded(link);
}

export async function applyStylesheetAndLayout(
  data: AetherLayoutPayload,
  startMs?: number,
  transition?: string,
  isPopState?: boolean,
  targetHash?: string,
  cacheTier?: string,
): Promise<void> {
  const currentPath =
    getRootEl().getAttribute(AE.ATTR_ROUTE) ||
    (typeof window !== 'undefined' ? window.location.pathname : '');
  const effectiveTransition =
    transition ||
    data.transition ||
    inferDefaultTransition(currentPath, data.route || '', isPopState);

  // The one trust decision for this payload: the server's, carried as
  // `is_trusted` from the response header (or the initial document). Nothing
  // inside the payload -- markup attributes included -- can raise it.
  const payloadTrusted = data.is_trusted === true;

  const scriptUrls: string[] = [...((data as any).script_urls || [])];
  if (scriptUrls.length > 0) {
    if (payloadTrusted) {
      await Promise.all(scriptUrls.map(ensureScriptLoaded));
    } else {
      console.debug(
        `[Aether Security] Companion scripts not loaded for untrusted route "${data.route || currentPath}": ${scriptUrls.join(', ')}`,
      );
    }
  }

  if (data?.lfh) {
    (window as any).AetherPlugins?.component_cache?.registerLfh?.(
      data.lfh,
      data.html_content,
    );
  }

  const styleEl =
    document.getElementById(AE.ID_STYLES) ??
    document.querySelector(`style[${AE.ATTR_STYLES}], link[${AE.ATTR_STYLES}]`);
  const currentCssHash = styleEl?.getAttribute(AE.ATTR_STYLES);
  const isCssDifferent = Boolean(
    data.style_hash && data.style_hash !== currentCssHash,
  );

  const runtimeEl = document.getElementById(AE.ID_RUNTIME);
  const isJsDifferent = Boolean(
    data.js_hash && data.js_hash !== runtimeEl?.getAttribute(AE.ATTR_HASH),
  );

  const performDomAndStyleUpdate = async () => {
    try {
      if (data.page_title) document.title = data.page_title;

      const hostWin =
        typeof window !== 'undefined'
          ? (window as unknown as {
              Aether?: {
                _appDir?: string;
                sys?: Record<string, unknown>;
              };
            })
          : null;
      const dynSys =
        data.dynamic_state &&
        typeof data.dynamic_state === 'object' &&
        'sys' in data.dynamic_state &&
        typeof (data.dynamic_state as Record<string, unknown>)['sys'] ===
          'object'
          ? ((data.dynamic_state as Record<string, unknown>)['sys'] as Record<
              string,
              unknown
            >)
          : undefined;
      // The server's negotiated values are authoritative. `<html lang dir>`
      // is written from them and never read back.
      const incomingLocale =
        data.locale ||
        (typeof dynSys?.['locale'] === 'string' ? dynSys['locale'] : '') ||
        (typeof hostWin?.Aether?.sys?.['locale'] === 'string'
          ? hostWin.Aether.sys['locale']
          : '');
      const incomingHtmlLang = data.html_lang || incomingLocale;
      if (
        incomingLocale &&
        (!data.html_lang || data.html_lang === incomingLocale) &&
        data.html_dir
      ) {
        if (hostWin?.Aether) {
          hostWin.Aether._appDir = data.html_dir;
        }
      }
      const incomingHtmlDir =
        data.html_dir ||
        (typeof dynSys?.['dir'] === 'string' ? dynSys['dir'] : '') ||
        hostWin?.Aether?._appDir ||
        (typeof hostWin?.Aether?.sys?.['dir'] === 'string'
          ? hostWin.Aether.sys['dir']
          : '') ||
        'ltr';
      const applyIncomingLocaleAndDir = () => {
        if (incomingHtmlLang) {
          document.documentElement.setAttribute('lang', incomingHtmlLang);
        }
        document.documentElement.setAttribute('dir', incomingHtmlDir);
        const sysDelta: Record<string, unknown> = {
          [AE.KEY_SYS_DIR]: incomingHtmlDir,
        };
        if (incomingLocale) sysDelta[AE.KEY_SYS_LOCALE] = incomingLocale;
        if (data.messages && typeof data.messages === 'object') {
          if (hostWin?.Aether) {
            (hostWin.Aether as Record<string, unknown>)['_messages'] =
              data.messages;
          }
          if (hostWin?.Aether?.sys) {
            hostWin.Aether.sys['messages'] = data.messages;
          }
        }
        if (hostWin?.Aether?.sys) {
          // The kernel-only fallback of the delta below does not mirror sys.
          Object.assign(hostWin.Aether.sys, {
            dir: incomingHtmlDir,
            ...(incomingLocale ? {locale: incomingLocale} : {}),
          });
        }
        applyStateDeltaViaStatePlugin(sysDelta, {allowSys: true});
      };

      const liveJsHash =
        data.js_hash || runtimeEl?.getAttribute(AE.ATTR_HASH) || 'ae_v1';
      const liveCssHash = data.style_hash || currentCssHash;
      if (isJsDifferent && runtimeEl && data.js_hash) {
        runtimeEl.setAttribute(AE.ATTR_HASH, data.js_hash);
      }
      if (isJsDifferent || isCssDifferent) {
        const cssPart = liveCssHash ? `|css:${liveCssHash}` : '';
        try {
          document.cookie = `ae_cache=js:${liveJsHash}${cssPart}; Path=/; Max-Age=31536000; SameSite=Lax`;
        } catch (_) {}
      }

      const incomingRouteStyles: string[] = Array.isArray(data.route_style_urls)
        ? data.route_style_urls
        : [];

      const routeStylePromises: Promise<void>[] = [];
      const currentRouteStyleLinks = Array.from(
        document.querySelectorAll<HTMLLinkElement>(
          `link[${AE.ATTR_ROUTE_STYLE}]`,
        ),
      );

      // Remove any route stylesheets no longer needed
      currentRouteStyleLinks.forEach((link) => {
        const href = link.getAttribute('href') || '';
        if (!incomingRouteStyles.includes(href)) {
          link.remove();
        }
      });

      // Ensure every incoming route stylesheet is mounted and loaded
      incomingRouteStyles.forEach((url) => {
        let existing = document.querySelector<HTMLLinkElement>(
          `link[${AE.ATTR_ROUTE_STYLE}][href="${url}"], link[href="${url}"]`,
        );
        if (!existing) {
          existing = document.createElement('link');
          existing.rel = 'stylesheet';
          existing.href = url;
          existing.setAttribute(AE.ATTR_ROUTE_STYLE, 'true');
          if (url.includes('aether-camera')) existing.id = AE.ID_CAMERA_STYLES;
          else if (url.includes('aether-lightbox'))
            existing.id = AE.ID_LIGHTBOX_STYLES;
          document.head.appendChild(existing);
        } else if (!existing.hasAttribute(AE.ATTR_ROUTE_STYLE)) {
          existing.setAttribute(AE.ATTR_ROUTE_STYLE, 'true');
        }
        const loadPromise = ensureStylesheetLoaded(existing);
        if (loadPromise) routeStylePromises.push(loadPromise);
      });

      const pendingStylePromises = [
        syncStylesheet(
          AE.ID_STYLES,
          data.style_url ||
            data.css_url ||
            (data.style_hash
              ? appAssetUrl(`/_aether/styles/aether.${data.style_hash}.css`)
              : undefined),
          AE.ATTR_STYLES,
          data.style_hash,
        ),
        ...routeStylePromises,
      ].filter(Boolean) as Promise<void>[];

      if (isCssDifferent && data.style_hash && data.style_content) {
        let inlineStyle =
          document.getElementById(AE.ID_INLINE_STYLES) ??
          document.querySelector(`style[${AE.ATTR_STYLES}]`);
        if (!inlineStyle) {
          inlineStyle = document.createElement('style');
          inlineStyle.id = AE.ID_INLINE_STYLES;
          document.head.appendChild(inlineStyle);
        }
        inlineStyle.textContent = data.style_content;
        inlineStyle.setAttribute(AE.ATTR_STYLES, data.style_hash);
      }

      if (pendingStylePromises.length > 0) {
        await Promise.all(pendingStylePromises);
      }
      if (document.fonts?.ready) {
        await Promise.race([
          document.fonts.ready,
          new Promise((resolve) => setTimeout(resolve, 50)),
        ]);
      }

      function loadScriptElement(oldScript: HTMLScriptElement): Promise<void> {
        const type = oldScript.getAttribute('type');
        if (
          type &&
          type !== 'text/javascript' &&
          type !== 'application/javascript' &&
          type !== 'module'
        ) {
          return Promise.resolve();
        }
        const id = oldScript.getAttribute('id');
        if (id === AE.ID_MANIFEST || id === AE.ID_STATE || id === AE.ID_SLOTS) {
          return Promise.resolve();
        }

        const isTrusted = payloadTrusted;

        const src = oldScript.getAttribute('src');
        if (!src) {
          // Inline text in a fetched page never runs: a route's code arrives
          // as its route script (see `runRouteScripts`).
          return Promise.resolve();
        }

        if (!isTrusted) {
          console.debug(
            `❌ [Aether Security] Untrusted external script loading blocked: ${src}`,
          );
          return Promise.resolve();
        }
        return ensureScriptLoaded(src);
      }

      const win = typeof window !== 'undefined' ? (window as any) : null;
      if (win) {
        win[AE.ID_STATE] = win[AE.ID_STATE] || {};
        const incomingDiags =
          Array.isArray(data.diagnostics) && data.diagnostics.length > 0
            ? data.diagnostics
            : data.dynamic_state &&
                typeof data.dynamic_state === 'object' &&
                Array.isArray((data.dynamic_state as any).diagnostics) &&
                (data.dynamic_state as any).diagnostics.length > 0
              ? (data.dynamic_state as any).diagnostics
              : undefined;

        if (incomingDiags) {
          win[AE.ID_STATE].diagnostics = incomingDiags;
        } else if (win[AE.ID_STATE].diagnostics) {
          delete win[AE.ID_STATE].diagnostics;
        }
      }

      const root = getRootEl();
      applyIncomingLocaleAndDir();

      if (root && data.html_content?.trim()) {
        // Before the landing page's markup (and its inline route script's
        // URL) is replaced: credit the derive function it left (route_document).
        adoptLandingDerive(window);
        const domRenderStart = performance.now();
        const fragment = parseInertFragment(data.html_content);

        const resourcesJson =
          fragment.querySelector(`script#${AE.ID_RESOURCES}`)?.textContent ||
          data.resources;
        const pendingScripts: HTMLScriptElement[] = [];

        // Purge ephemeral sandbox state unconditionally on navigation, and purge
        // stale host storage/session entries when entering an untrusted route so
        // `_liveState` never carries them across trust transitions (and restore
        // persisted host keys when returning to a trusted route).
        const win = typeof window !== 'undefined' ? (window as any) : null;
        const wasTrusted =
          (win?.Aether?.isCurrentRouteTrusted?.() ?? true) !== false;
        const purgeFn =
          win?.AetherPlugins?.state?.purgeSandboxState ??
          win?.Aether?.purgeSandboxState;
        if (typeof purgeFn === 'function') {
          purgeFn(undefined, !wasTrusted || !payloadTrusted);
        }
        // Command-table entries a delta installed (`command_key`) belong to the
        // screen that received them, as the core replaces its table per screen
        // (`set_command_table`); they must not shadow the next screen's table.
        (
          win?.AetherPlugins?.actions?.clearCommandTableOverrides ??
          win?.Aether?.clearCommandTableOverrides
        )?.();

        const incomingRoot =
          fragment.querySelector<HTMLElement>(`#${AE.ID_ROOT}`) ||
          fragment.querySelector<HTMLElement>(
            `.${AE.CLASS_SCREEN}, [${AE.ATTR_ROUTE}]`,
          ) ||
          (fragment.firstElementChild as HTMLElement | null);

        // The root's trust attribute is what every later `isCurrentRouteTrusted()`
        // reads. It is written explicitly in both directions: an untrusted
        // route after a trusted one must not fall through to the initial
        // document's `__AE_SYSTEM__` decision, so that object follows too.
        const markRootTrust = () => {
          root.setAttribute(AE.ATTR_TRUSTED, payloadTrusted ? 'true' : 'false');
          if (
            win &&
            win[AE.ID_SYSTEM] &&
            typeof win[AE.ID_SYSTEM] === 'object'
          ) {
            win[AE.ID_SYSTEM].is_trusted = payloadTrusted;
          }
          if (payloadTrusted) {
            win?.Aether?.applyStorageState?.();
          }
        };

        if (incomingRoot) {
          root.replaceChildren(...Array.from(incomingRoot.childNodes));
          root.className = incomingRoot.className;
          const newRoute =
            incomingRoot.getAttribute(AE.ATTR_ROUTE) ||
            data.route ||
            (typeof window !== 'undefined' ? window.location.pathname : '');
          if (newRoute) root.setAttribute(AE.ATTR_ROUTE, newRoute);
          if (cacheTier) {
            root.setAttribute(AE.ATTR_CACHE_TIER, cacheTier);
          } else {
            root.setAttribute(AE.ATTR_CACHE_TIER, 'Server');
          }
          markRootTrust();
          Array.from(fragment.childNodes).forEach((node) => {
            if (node !== incomingRoot) {
              if (node.nodeName === 'STYLE') document.head.appendChild(node);
              else if (node.nodeName === 'SCRIPT')
                pendingScripts.push(node as HTMLScriptElement);
            }
          });
        } else {
          root.replaceChildren(fragment);
          const newRoute =
            data.route ||
            (typeof window !== 'undefined' ? window.location.pathname : '');
          if (newRoute) root.setAttribute(AE.ATTR_ROUTE, newRoute);
          if (cacheTier) {
            root.setAttribute(AE.ATTR_CACHE_TIER, cacheTier);
          } else {
            root.setAttribute(AE.ATTR_CACHE_TIER, 'Server');
          }
          markRootTrust();
        }

        if (!isPopState) {
          if (targetHash && targetHash.length > 1) {
            const targetEl = getElById(targetHash.substring(1));
            if (targetEl)
              scrollElementIntoContainer(targetEl, 'instant' as ScrollBehavior);
            else resetAllScrollContainers();
          } else {
            resetAllScrollContainers();
          }
        } else {
          restoreOrResetScroll(data.route || currentPath, true, targetHash);
        }

        if (document.body) void document.body.offsetHeight;

        const renderDurationMs = startMs
          ? Math.max(0, performance.now() - domRenderStart)
          : 0;

        // The route's code: its route script, imported (and, on an untrusted
        // route, its sandbox script, loaded by the frame). Nothing is run from
        // text.
        (window as any).__ae_entity_bindings = [];
        (window as any).Aether?.registerEntityBindings?.([]);
        await runRouteScripts(data);

        if (resourcesJson) {
          try {
            const specs =
              typeof resourcesJson === 'string'
                ? JSON.parse(resourcesJson)
                : resourcesJson;
            if (Array.isArray(specs)) {
              const win = window as any;
              win[AE.EXPANDO_RESOURCES] = win[AE.EXPANDO_RESOURCES] || {};
              for (const s of specs) {
                win[AE.EXPANDO_RESOURCES][s.id] = s;
                win.AetherPlugins?.rpc?.tagRegistry?.register(s);
                if (
                  s.enabled !== false &&
                  typeof win.Aether?.fetchResource === 'function'
                ) {
                  win.Aether.fetchResource(s).catch((err: any) => {
                    console.debug(
                      `❌ [Aether Resources] Auto-fetch failed for "${s.id}":`,
                      err,
                    );
                  });
                }
              }
            }
          } catch (e) {
            console.debug('⚠️ [Aether SPA] Failed to parse resources:', e);
          }
        }

        // Companion scripts were already loaded above for a trusted payload
        // (before the DOM swap) and are never loaded for an untrusted one.
        if (pendingScripts.length > 0) {
          await Promise.all(pendingScripts.map(loadScriptElement));
        }

        try {
          (window as any).AetherPlugins?.rpc?.init?.();
        } catch (e) {
          console.debug('❌ [Aether SPA] RPC plugin init failed:', e);
        }

        if (Array.isArray(data?.fragments)) {
          applySlotFragments(data.fragments, root ?? document.body);
        }

        const routeState =
          !(typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) &&
          !payloadTrusted &&
          data.dynamic_state
            ? sandboxUntrustedDynamicState(data.dynamic_state)
            : data.dynamic_state;

        const initFn = (window as any).Aether?.init;
        if (initFn) {
          // The page's state replaces the live state: `init` writes every key
          // it carries, so drop the route keys it does not carry first.
          dropStaleRouteState(routeState);
          initFn(
            root ?? document.body,
            routeState,
            renderDurationMs,
            false,
          );
        }
      } else if (data.dynamic_state) {
        try {
          const replace = (window as any).Aether?.replaceRouteState;
          if (replace) {
            if (typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED)
              replace(data.dynamic_state);
            else replace(data.dynamic_state, {isTrusted: payloadTrusted});
          } else {
            const parsedState =
              typeof data.dynamic_state === 'string'
                ? JSON.parse(data.dynamic_state)
                : data.dynamic_state;
            const initFn = (window as any).Aether?.init;
            if (initFn) {
              const routeState =
                !(
                  typeof ALL_ROUTES_TRUSTED !== 'undefined' &&
                  ALL_ROUTES_TRUSTED
                ) && !payloadTrusted
                  ? sandboxUntrustedDynamicState(parsedState)
                  : parsedState;
              dropStaleRouteState(routeState);
              initFn(root ?? document.body, routeState, undefined, false);
            } else if ((window as any).Aether?.applyStateDelta) {
              dropStaleRouteState(parsedState);
              (window as any).Aether.applyStateDelta(
                parsedState,
                typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED
                  ? {allowExperiments: true}
                  : {allowExperiments: true, isTrusted: payloadTrusted},
              );
            }
          }
        } catch (e) {
          console.debug('❌ [Aether SPA] Dynamic state parse failed:', e);
        }
      }
    } catch (domErr) {
      console.debug(
        '❌ [Aether SPA] performDomAndStyleUpdate threw error:',
        domErr,
      );
      throw domErr;
    }
  };

  const sharedTagElements = Array.from(
    document.querySelectorAll<HTMLElement>(`[${AE.ATTR_SHARED_TAG}]`),
  );
  sharedTagElements.forEach((el) => {
    const tag = el.getAttribute(AE.ATTR_SHARED_TAG);
    if (tag) el.style.viewTransitionName = tag;
  });

  if (effectiveTransition) {
    document.documentElement.setAttribute(
      'data-transition',
      effectiveTransition,
    );
  }

  const cleanupTransition = () => {
    (window as any)[AE.EXPANDO_VIEW_TRANSITION_ACTIVE] = false;
    if (effectiveTransition)
      document.documentElement.removeAttribute('data-transition');
    sharedTagElements.forEach((el) => (el.style.viewTransitionName = ''));
    document
      .querySelectorAll<HTMLElement>(`[${AE.ATTR_SHARED_TAG}]`)
      .forEach((el) => (el.style.viewTransitionName = ''));
  };

  // Skip View Transitions inside embedded iframes (e.g. Aether Studio preview):
  // Chromium 159+ hits a Blink CHECK/SIGTRAP crash ("Aw, Snap! Error code 5")
  // when startViewTransition runs in a subframe during an active CSS transition.
  if (
    window.parent === window &&
    (document as Document & {startViewTransition?: unknown}).startViewTransition
  ) {
    try {
      (window as any)[AE.EXPANDO_VIEW_TRANSITION_ACTIVE] = true;
      const vt = (document as any).startViewTransition(async () => {
        await performDomAndStyleUpdate();
      });
      if (vt) {
        vt.ready?.catch(() => {});
        vt.finished?.catch(() => {}).finally(cleanupTransition);
        if (vt.updateCallbackDone) {
          try {
            await vt.updateCallbackDone;
          } catch (_) {
            await performDomAndStyleUpdate();
          }
        }
      }
    } catch (e) {
      console.debug(
        '❌ [Aether SPA] startViewTransition threw synchronously:',
        e,
      );
      cleanupTransition();
      await performDomAndStyleUpdate();
    }
  } else {
    cleanupTransition();
    await performDomAndStyleUpdate();
  }
}

export function switchInPageRoute(
  targetPath: string,
  replace: boolean = false,
  isPopState: boolean = false,
): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(
      new CustomEvent('aether:navigation', {detail: {target: targetPath}}),
    );
  }
  const routerEl = document.querySelector<HTMLElement>(`[${AE.ATTR_ROUTER}]`);
  if (!routerEl) return;

  routerEl
    .querySelectorAll<HTMLElement>(`[${AE.ATTR_ROUTE}]`)
    .forEach((routeEl) => {
      const isTarget = routeEl.getAttribute(AE.ATTR_ROUTE) === targetPath;
      routeEl.toggleAttribute('hidden', !isTarget);
      routeEl.style.display = isTarget ? 'flex' : 'none';
    });

  routerEl.setAttribute(AE.ATTR_ROUTE_ACTIVE, targetPath);
  routerEl.setAttribute(AE.ATTR_ACTIVE, targetPath);

  const isBrowser = routerEl.getAttribute(AE.ATTR_HISTORY) === 'browser';
  if (
    isBrowser &&
    typeof window !== 'undefined' &&
    window.history &&
    !isPopState
  ) {
    const currentPath =
      window.location.pathname + window.location.search + window.location.hash;
    try {
      if (!window.history.state?.inPageRoute) {
        const initPath = routerEl.getAttribute(AE.ATTR_INITIAL) || '/home';
        window.history.replaceState(
          {inPageRoute: true, subroute: initPath, route: currentPath},
          '',
          currentPath,
        );
      }
      const state = {
        inPageRoute: true,
        subroute: targetPath,
        route: currentPath,
      };
      if (replace) {
        window.history.replaceState(state, '', currentPath);
      } else {
        window.history.pushState(state, '', currentPath);
      }
    } catch (_) {}
  }

  const historyStack: string[] =
    (window as any)[AE.EXPANDO_ROUTER_HISTORY] ||
    ((window as any)[AE.EXPANDO_ROUTER_HISTORY] = ['/home']);
  if (isPopState) {
    const idx = historyStack.lastIndexOf(targetPath);
    if (idx !== -1) {
      historyStack.splice(idx + 1);
    } else {
      historyStack[historyStack.length - 1] = targetPath;
    }
  } else if (replace) {
    if (historyStack.length > 0)
      historyStack[historyStack.length - 1] = targetPath;
    else historyStack.push(targetPath);
  } else if (historyStack[historyStack.length - 1] !== targetPath) {
    historyStack.push(targetPath);
  }
}

const routeScrollPositions = new Map<
  string,
  {x: number; y: number; containerY?: number}
>();

function resetAllScrollContainers(): void {
  if (typeof document === 'undefined') return;

  const containers = document.querySelectorAll<HTMLElement>(
    `.${AE.CLASS_SCROLL}, .${AE.CLASS_SCREEN}, #${AE.ID_ROOT}, .${AE.CLASS_SCROLL_ROOT}`,
  );
  containers.forEach((el) => {
    el.scrollTop = 0;
    el.scrollLeft = 0;
  });

  if (typeof window !== 'undefined' && window.parent === window) {
    window.scrollTo({left: 0, top: 0, behavior: 'instant' as ScrollBehavior});
  }
}

/**
 * The nearest ancestor of `el` that scrolls: overflow-y `auto`/`scroll` with
 * more content than fits. A layout's scrolling region isn't always one of the
 * runtime's scroll classes (the docs shell scrolls its `<main>`), and the
 * screen root around it doesn't scroll at all.
 */
function scrollContainerOf(el: HTMLElement): HTMLElement | null {
  const doc = el.ownerDocument;
  for (
    let p = el.parentElement;
    p && p !== doc.body && p !== doc.documentElement;
    p = p.parentElement
  ) {
    if (p.scrollHeight <= p.clientHeight) continue;
    const overflowY = doc.defaultView?.getComputedStyle(p).overflowY ?? '';
    if (/^(auto|scroll|overlay)$/.test(overflowY)) return p;
  }
  return null;
}

export function scrollElementIntoContainer(
  el: HTMLElement,
  behavior: ScrollBehavior = 'smooth',
): void {
  if (
    el.matches(
      `.${AE.CLASS_SCROLL}, #${AE.ID_ROOT}, .${AE.CLASS_SCREEN}, .${AE.CLASS_SCROLL_ROOT}`,
    )
  ) {
    el.scrollTo({top: 0, behavior});
    return;
  }
  const container = scrollContainerOf(el);
  if (container) {
    const containerRect = container.getBoundingClientRect();
    const elRect = el.getBoundingClientRect();
    const scrollMarginTop =
      typeof window !== 'undefined' &&
      typeof window.getComputedStyle === 'function'
        ? parseFloat(window.getComputedStyle(el).scrollMarginTop) || 0
        : 0;
    container.scrollTo({
      top: Math.max(
        0,
        container.scrollTop +
          (elRect.top - containerRect.top) -
          scrollMarginTop,
      ),
      behavior,
    });
  } else if (typeof window !== 'undefined' && window.parent === window) {
    el.scrollIntoView({behavior, block: 'start'});
  }
}

function saveCurrentScrollPosition(): void {
  if (typeof window === 'undefined') return;
  const currentKey = window.location.pathname + window.location.search;
  const scrollX = window.scrollX || document.documentElement.scrollLeft || 0;
  const scrollY = window.scrollY || document.documentElement.scrollTop || 0;
  const scrollContainer = document.querySelector(
    `.${AE.CLASS_SCROLL}, .${AE.CLASS_SCREEN}`,
  ) as HTMLElement | null;
  const containerY = scrollContainer ? scrollContainer.scrollTop : 0;
  routeScrollPositions.set(currentKey, {x: scrollX, y: scrollY, containerY});
  const currentState = window.history.state || {};
  try {
    window.history.replaceState(
      {...currentState, scrollX, scrollY, containerY},
      '',
    );
  } catch (_) {}
}

function restoreOrResetScroll(
  targetPath: string,
  isPopState?: boolean,
  targetHash?: string,
): void {
  if (typeof window === 'undefined') return;

  const hash =
    targetHash ||
    (targetPath.includes('#')
      ? targetPath.substring(targetPath.indexOf('#'))
      : window.location.hash);
  if (hash && hash.length > 1) {
    const targetEl = getElById(hash.substring(1));
    if (targetEl) {
      scrollElementIntoContainer(targetEl, 'smooth');
      return;
    }
  }

  if (isPopState) {
    const state = window.history.state;
    const cleanPath = targetPath.split('#')[0];
    const saved =
      state && typeof state.scrollY === 'number'
        ? {
            x: state.scrollX || 0,
            y: state.scrollY,
            containerY: state.containerY,
          }
        : routeScrollPositions.get(cleanPath);

    if (saved) {
      if (typeof window !== 'undefined' && window.parent === window) {
        window.scrollTo({
          left: saved.x,
          top: saved.y,
          behavior: 'instant' as ScrollBehavior,
        });
      }
      if (typeof saved.containerY === 'number') {
        const scrollContainer = document.querySelector(
          `.${AE.CLASS_SCROLL}, .${AE.CLASS_SCREEN}, #${AE.ID_ROOT}, .${AE.CLASS_SCROLL_ROOT}`,
        ) as HTMLElement | null;
        if (scrollContainer) scrollContainer.scrollTop = saved.containerY;
      }
      return;
    }
  }

  resetAllScrollContainers();
}

export async function navigate(
  targetUrl: string | number,
  options?: {
    replace?: boolean;
    isPopState?: boolean;
    transition?: string;
    // Refetch even when the target is the page already shown (revalidation,
    // locale switches) instead of treating it as a scroll-to-top.
    force?: boolean;
  },
): Promise<void> {
  return navigateInternal(
    targetUrl,
    options ? {...options, isPopState: false} : options,
  );
}

async function navigateInternal(
  targetUrl: string | number,
  options?: {
    replace?: boolean;
    isPopState?: boolean;
    transition?: string;
    force?: boolean;
  },
): Promise<void> {
  if (targetUrl === undefined || targetUrl === null) return;
  if (typeof targetUrl === 'number') {
    if (targetUrl === -1) {
      const routerEl =
        typeof document !== 'undefined'
          ? document.querySelector<HTMLElement>(`[${AE.ATTR_ROUTER}]`)
          : null;
      const isMemory =
        routerEl && routerEl.getAttribute(AE.ATTR_HISTORY) !== 'browser';
      const win = typeof window !== 'undefined' ? (window as any) : null;
      const stack = win?.[AE.EXPANDO_ROUTER_HISTORY];
      if (isMemory && Array.isArray(stack) && stack.length > 1) {
        stack.pop();
        const prev = stack[stack.length - 1];
        switchInPageRoute(prev, true, true);
        return;
      }
      if (typeof window !== 'undefined' && window.history) {
        window.history.back();
      }
      return;
    }
    if (typeof window !== 'undefined' && window.history) {
      window.history.go(targetUrl);
    }
    return;
  }
  // A route of the page's in-page `<Router>` (`router.push('/details')`)
  // switches the sub-route in place. It is matched as written, before the base
  // path and locale prefix rewrites, so it never becomes a page URL
  // (`/site/es/details.html`) that the app does not have.
  const rawTarget = String(targetUrl).trim();
  const trustedRoute = isRuntimeRouteTrusted();
  const isPop = Boolean(options?.isPopState);
  const cleanPath = localizeHref(resolveBasePathTarget(rawTarget));
  if (!cleanPath) return;

  if (/^(https?:\/\/|mailto:|tel:)/i.test(cleanPath)) {
    if (typeof window !== 'undefined') {
      if (!trustedRoute && !isPop) {
        if (/^https?:\/\//i.test(cleanPath)) {
          window.open(cleanPath, '_blank', 'noopener,noreferrer');
        }
        return;
      }
      window.location.href = cleanPath;
    }
    return;
  }

  if (
    (!cleanPath.startsWith('#') &&
      /^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(cleanPath)) ||
    (!isPop &&
      !trustedRoute &&
      (isUntrustedRouteBlocked(rawTarget) ||
        isUntrustedRouteBlocked(cleanPath)))
  ) {
    console.debug(
      `🛡️ [Aether SPA] Blocked unsafe or restricted navigation: "${rawTarget}"`,
    );
    return;
  }

  const rawRoute = rawTarget.split(/[?#]/)[0];
  if (
    rawRoute &&
    document.querySelector(
      `[${AE.ATTR_ROUTER}] [${AE.ATTR_ROUTE}="${CSS.escape(rawRoute)}"]`,
    )
  ) {
    switchInPageRoute(rawRoute, options?.replace, options?.isPopState);
    return;
  }

  const hashIdx = cleanPath.indexOf('#');
  const targetHash = hashIdx !== -1 ? cleanPath.substring(hashIdx) : '';
  const pathOnly = hashIdx !== -1 ? cleanPath.substring(0, hashIdx) : cleanPath;
  if (typeof window !== 'undefined') {
    window.dispatchEvent(
      new CustomEvent('aether:navigation', {detail: {target: cleanPath}}),
    );
  }

  if (
    cleanPath.startsWith('#') ||
    (typeof window !== 'undefined' &&
      pathOnly &&
      cleanPathStr(window.location.pathname) === cleanPathStr(pathOnly) &&
      targetHash)
  ) {
    console.debug(
      `🎯 [Aether SPA] Hash target navigation. Scrolling to: "${targetHash || cleanPath}"`,
    );
    const targetId = (targetHash || cleanPath).substring(1);
    if (!targetId) {
      const scroller = document.querySelector<HTMLElement>(
        `.${AE.CLASS_SCROLL}, #${AE.ID_ROOT}, .${AE.CLASS_SCREEN}, .${AE.CLASS_SCROLL_ROOT}`,
      );
      scroller?.scrollTo({top: 0, behavior: 'smooth'});
      if (typeof window !== 'undefined' && window.parent === window) {
        window.scrollTo({top: 0, behavior: 'smooth'});
      }
      return;
    }
    const el = getElById(targetId);
    if (el) {
      scrollElementIntoContainer(el, 'smooth');
      if (!options?.isPopState) {
        const currentPath = window.location.pathname + window.location.search;
        try {
          window.history.pushState(
            {
              route: currentPath,
              scrollX: window.scrollX,
              scrollY: window.scrollY,
            },
            '',
            `${currentPath}${targetHash || cleanPath}`,
          );
        } catch (_) {}
      }
    }
    return;
  }

  // Same-page re-navigation without hash: smoothly scroll to top ONLY if DOM is already mounted on target
  if (typeof window !== 'undefined' && !targetHash && !options?.force) {
    const currentClean = cleanPathStr(window.location.pathname);
    const targetClean = cleanPathStr(pathOnly);
    const currentQuery = window.location.search;
    const targetQuery = cleanPath.includes('?')
      ? cleanPath.substring(cleanPath.indexOf('?')).split('#')[0]
      : '';
    const root = document.querySelector(
      `#${AE.ID_ROOT}, .${AE.CLASS_SCREEN}, [${AE.ATTR_ROUTE}]`,
    );
    const currentDomRoute = root?.getAttribute(AE.ATTR_ROUTE);
    const isDomOnTarget = currentDomRoute
      ? cleanPathStr(currentDomRoute) === targetClean
      : true;

    if (
      currentClean === targetClean &&
      currentQuery === targetQuery &&
      isDomOnTarget
    ) {
      console.debug(
        `🔝 [Aether SPA] Re-navigating to same page "${cleanPath}". Smoothly scrolling to top.`,
      );
      window.scrollTo({top: 0, left: 0, behavior: 'smooth'});
      if (root && (root as HTMLElement).scrollTop > 0) {
        (root as HTMLElement).scrollTo({top: 0, left: 0, behavior: 'smooth'});
      }
      return;
    }
  }

  const isOpaque =
    typeof window !== 'undefined' &&
    (window.origin === 'null' ||
      (window.location && window.location.origin === 'null'));

  if (!options?.isPopState) {
    saveCurrentScrollPosition();
  }

  const canonicalRoute = normalizeRouteKey(pathOnly || cleanPath);
  if (!canonicalRoute) {
    console.debug(
      `[Aether SPA] Ignoring navigation target that is not a route on this origin: "${cleanPath}"`,
    );
    return;
  }
  const isForceRecompile = Boolean((window as any).forceRecompileEnabled);
  const cachePlugin = isForceRecompile
    ? null
    : (window as any).AetherPlugins?.route_cache;
  const offlinePlugin = (window as any).AetherPlugins?.offline;

  // Tier 0A: In-Memory Route Cache (RAM)
  const activeLocale = activeAppLocale(cleanPath);
  const cachedEntry =
    cachePlugin?.getEntry?.(pathOnly || cleanPath) ??
    cachePlugin?.getEntry?.(canonicalRoute);
  let cachedData = cachedEntry
    ? cachedEntry.payload
    : (cachePlugin?.get?.(pathOnly || cleanPath) ??
      cachePlugin?.get?.(canonicalRoute));
  if (
    cachedData?.locale &&
    activeLocale &&
    cachedData.locale !== activeLocale
  ) {
    cachedData = null;
  }
  let isFromOfflineCache = false;

  // Tier 0B: Offline Persistent Cache (Cache API / Bundle Manifest). Bundle
  // entries do not record the locale they were rendered in, so this tier sits
  // out while a locale switch is in flight.
  if (
    !cachedData &&
    !isForceRecompile &&
    !isLocaleSwitchPending() &&
    typeof offlinePlugin?.getOfflineLayout === 'function'
  ) {
    try {
      const offlineLayout = await offlinePlugin.getOfflineLayout(
        pathOnly || cleanPath,
      );
      const offlineLocale =
        offlineLayout && typeof offlineLayout === 'object'
          ? offlineLayout.locale
          : undefined;
      if (
        offlineLayout &&
        (offlineLayout.html_content || typeof offlineLayout === 'string') &&
        !(offlineLocale && activeLocale && offlineLocale !== activeLocale)
      ) {
        cachedData =
          typeof offlineLayout === 'string'
            ? {
                route: canonicalRoute,
                html_content: offlineLayout,
                page_title: document.title,
              }
            : offlineLayout;
        if (cachePlugin) {
          cachePlugin.set(canonicalRoute, cachedData);
          cachePlugin.set(pathOnly || cleanPath, cachedData);
        }
        isFromOfflineCache = true;
      }
    } catch (_) {}
  }

  if (isOpaque && !cachedData && !options?.isPopState) {
    const dest = `${pathOnly || cleanPath}${targetHash}`;
    if (options?.replace) {
      window.location.replace(dest);
    } else {
      window.location.assign(dest);
    }
    return;
  }

  function finishNav(
    route: string,
    data: AetherLayoutPayload,
    startMs: number,
    replace?: boolean,
    displayUrl?: string,
    cacheTier?: string,
    isCacheHit?: boolean,
  ): void {
    if (typeof window !== 'undefined') {
      window.dispatchEvent(
        new CustomEvent('aether:navigation-complete', {
          detail: {
            route,
            headers: data?.headers || null,
            egressBytes: (data as any)?.egressBytes || 0,
            routeHtmlBytes: (data as any)?.routeHtmlBytes || 0,
            routeCssBytes: (data as any)?.routeCssBytes || 0,
            routeJsBytes: (data as any)?.routeJsBytes || 0,
            inlinedCssBytes: (data as any)?.inlinedCssBytes || 0,
            inlinedJsBytes: (data as any)?.inlinedJsBytes || 0,
            rawTotalBytes: (data as any)?.rawTotalBytes || 0,
            cacheTier: cacheTier || (isCacheHit ? 'Client Memory' : undefined),
            isCacheHit: Boolean(isCacheHit),
            isPopState: Boolean(options?.isPopState),
          },
        }),
      );
    }
    const finalUrl = `${displayUrl ?? route}${targetHash}`;
    if (!options?.isPopState) {
      const stateObj = {route, scrollX: 0, scrollY: 0};
      try {
        if (replace) window.history.replaceState(stateObj, '', finalUrl);
        else window.history.pushState(stateObj, '', finalUrl);
      } catch (_) {}
      (window as any).__ae_loc_sync?.();
    }
  }

  if (cachedData) {
    const tierLabel =
      cachedEntry?.isComplete === false
        ? 'In-Flight Stream HIT'
        : isFromOfflineCache
          ? 'Offline Storage HIT'
          : 'Memory Cache HIT';
    const activeCacheTier = isFromOfflineCache
      ? 'Client Disk'
      : cachedEntry?.isComplete === false
        ? 'In-Flight Stream'
        : 'Client Memory';
    console.debug(
      `🧭 [Aether SPA] Navigating to: "${pathOnly || cleanPath}" (${tierLabel})`,
    );
    const renderStart = performance.now();
    await applyStylesheetAndLayout(
      cachedData,
      renderStart,
      options?.transition,
      options?.isPopState,
      targetHash,
      activeCacheTier,
    );
    if (cachedData.fragments?.length > 0) {
      applySlotFragments(cachedData.fragments, document.body);
    }
    if (cachedEntry && cachedEntry.isComplete === false) {
      const handleLiveFragment = (evt: Event) => {
        const detail = (evt as CustomEvent).detail;
        if (
          detail &&
          detail.route === (pathOnly || cleanPath) &&
          detail.fragment
        ) {
          applySlotFragments([detail.fragment], document.body);
        }
      };
      window.addEventListener('aether:slot-fragment', handleLiveFragment);
      window.addEventListener(
        'aether:navigation',
        () =>
          window.removeEventListener(
            'aether:slot-fragment',
            handleLiveFragment,
          ),
        {once: true},
      );
    }
    finishNav(
      cachedData.route || pathOnly || cleanPath,
      cachedData,
      renderStart,
      options?.replace,
      pathOnly || cleanPath,
      activeCacheTier,
      true,
    );

    // Stale-While-Revalidate: Declarative screen revalidation policy & device-aware radio gating
    if (!isForceRecompile && isBackgroundActivityPermitted()) {
      const revalSec = cachedData.revalidate_seconds ?? 0;
      const isOfflineFirstSync =
        isFromOfflineCache && !cachedEntry?.offlineSynced;
      const isTimedExpired =
        revalSec > 0 && !cachePlugin?.isFresh(canonicalRoute, revalSec);
      const isAlways = revalSec === -1;

      if (isOfflineFirstSync || isTimedExpired || isAlways) {
        revalidateRouteInBackground(
          canonicalRoute,
          pathOnly || cleanPath,
          cachedData,
          targetHash,
        );
        if (cachedEntry) {
          cachedEntry.offlineSynced = true;
        }
      }
    }
    return;
  }

  const routeDocUrl = routeDocumentUrl(canonicalRoute);
  const compilerProfile = (window as any).compilerProfile;
  const queryParts: string[] = ['format=spa'];
  if (isForceRecompile) {
    queryParts.push('force_recompile=true');
  }
  if (compilerProfile) {
    queryParts.push(`profile=${encodeURIComponent(String(compilerProfile))}`);
  }
  if (activeLocale) {
    queryParts.push(`lang=${encodeURIComponent(activeLocale)}`);
  }
  const docFetchUrl =
    routeDocUrl + (queryParts.length > 0 ? `?${queryParts.join('&')}` : '');
  const displayUrl = pathOnly || canonicalRoute;

  const routeCachePlugin =
    cachePlugin || (window as any).AetherPlugins?.route_cache;
  const cacheHeaders =
    typeof routeCachePlugin?.getHeaders === 'function'
      ? routeCachePlugin.getHeaders(canonicalRoute)
      : {};
  const extraHeaders = {
    ...cacheHeaders,
    ...(typeof offlinePlugin?.getHeaders === 'function'
      ? offlinePlugin.getHeaders(canonicalRoute)
      : {}),
  };

  console.debug(
    `🧭 [Aether SPA] Navigating to: "${pathOnly || cleanPath}" (Network Fetch)`,
  );
  const fetchFn = (window as any).Aether?.fetch || fetch;

  return fetchRouteDocument(fetchFn, docFetchUrl, {
    headers: {
      Accept: ROUTE_DOCUMENT_ACCEPT,
      ...extraHeaders,
    },
    // The user's credentials where the page's policy allows (§22).
    aetherAuth: {kind: 'route', trusted: true},
  })
    .then(async (res: Response) => {
      // §22 Rule 3: an unrecoverable 401 signs the user out and shows
      // `errors.401` (the server renders it with status 401 when it can).
      const isUnauthenticated = res.status === 401;
      if (isUnauthenticated) {
        win.Aether?.auth?.markSignedOut?.();
      }
      if (!verifyRouteResponse(res, ROUTE_DOCUMENT_MEDIA_TYPES)) {
        if (isUnauthenticated && cachePlugin) {
          // `errors.401`, else the login route (the page policy carries the
          // resolved one), else `errors.default`.
          const errRoute: string | undefined =
            win.Aether?.errorRoutes?.['401'] ??
            win.Aether?.auth?.loginRoute?.() ??
            win.Aether?.errorRoutes?.['default'];
          const errKey = errRoute ? normalizeRouteKey(errRoute) : '';
          const cachedErr =
            errKey && errKey !== canonicalRoute
              ? cachePlugin.get(errKey)
              : null;
          if (cachedErr) return cachedErr;
        }
        return Promise.reject(
          new Error(
            `layout response for "${canonicalRoute}" rejected (origin, type or media type)`,
          ),
        );
      }
      // Preload (fetch + compile without evaluating) the route module as soon
      // as headers name it so `runRouteScripts` after the swap finds it warm
      // without prematurely executing top-level effects or derive state.
      preloadRouteScript(routeScriptFromLink(res));
      const headerVal = res.headers.get('X-Aether-Telemetry');
      let headerTelemetry: any = null;
      try {
        headerTelemetry = headerVal ? JSON.parse(headerVal) : null;
      } catch (_) {}

      const responseEtag = res.headers.get('ETag') || undefined;
      const serverRouteHeader = res.headers.get(AE.HEADER_ROUTE);
      const serverRoute = serverRouteHeader
        ? normalizeRouteKey(serverRouteHeader)
        : '';

      if (res.status === 304) {
        const respRoute = serverRoute || canonicalRoute;
        let cached = cachePlugin
          ? cachePlugin.get(respRoute) ||
            cachePlugin.get(canonicalRoute) ||
            cachePlugin.get(pathOnly || cleanPath)
          : null;
        if (!cached && typeof offlinePlugin?.getOfflineLayout === 'function') {
          cached =
            (await offlinePlugin.getOfflineLayout(respRoute)) ||
            (await offlinePlugin.getOfflineLayout(canonicalRoute));
        }
        if (cached) {
          // A 304 re-asserts the cached payload; its trust is whatever the
          // server says now, or the cached payload's when the static CDN
          // omits `X-Aether-Trust`.
          if (!(cached as any).egressBytes && cached.headers) {
            const prevLen =
              typeof cached.headers.get === 'function'
                ? parseInt(
                    cached.headers.get('content-length') ||
                      cached.headers.get('Content-Length') ||
                      '0',
                    10,
                  )
                : parseInt(
                    cached.headers['content-length'] ||
                      cached.headers['Content-Length'] ||
                      '0',
                    10,
                  );
            if (prevLen > 0) (cached as any).egressBytes = prevLen;
          }
          cached.headers = res.headers;
          cached.is_trusted = trustFromResponse(
            res,
            cached.is_trusted === true,
          );
          if (responseEtag) cached.etag = responseEtag;
          return cached;
        }
        console.debug(
          `⚠️ [Aether SPA] 304 received without cached payload for "${respRoute}". Re-fetching...`,
        );
        const fallbackRes = await fetchRouteDocument(fetchFn, docFetchUrl, {
          headers: {Accept: ROUTE_DOCUMENT_ACCEPT},
          cache: 'no-store',
          aetherAuth: {kind: 'route', trusted: true},
        });
        if (
          !fallbackRes.ok ||
          !verifyRouteResponse(fallbackRes, ROUTE_DOCUMENT_MEDIA_TYPES)
        ) {
          return {route: respRoute, is_304_unchanged: true};
        }
        return readRouteDocument(fallbackRes, respRoute);
      }

      if (
        res.ok ||
        isUnauthenticated ||
        res.headers.get('x-aether-error') === '1'
      ) {
        let activeRes = res;
        let payloadData = await readRouteDocument(activeRes, canonicalRoute);
        const payloadLocale = (payloadData as {locale?: string} | null)?.locale;
        if (
          res.ok &&
          activeLocale &&
          res.headers?.get(AE.HEADER_TRUST) == null &&
          typeof payloadLocale === 'string' &&
          payloadLocale.toLowerCase() !== activeLocale.toLowerCase() &&
          !routeDocUrl.startsWith(`/${activeLocale}/`) &&
          routeDocUrl !== `/${activeLocale}`
        ) {
          const staticLocalePath =
            routeDocUrl === '/' || routeDocUrl === ''
              ? `/${activeLocale}/index`
              : `/${activeLocale}${routeDocUrl}`;
          try {
            const locRes = await fetchRouteDocument(fetchFn, staticLocalePath, {
              headers: {
                Accept: ROUTE_DOCUMENT_ACCEPT,
                ...extraHeaders,
              },
              aetherAuth: {kind: 'route', trusted: true},
            });
            if (
              locRes &&
              locRes.ok &&
              verifyRouteResponse(locRes, ROUTE_DOCUMENT_MEDIA_TYPES)
            ) {
              activeRes = locRes;
              payloadData = await readRouteDocument(locRes, canonicalRoute);
            }
          } catch (_) {}
        }
        if (payloadData && typeof payloadData === 'object') {
          const responseTrusted = trustFromResponse(
            activeRes,
            payloadData.is_trusted === true,
          );
          payloadData.headers = activeRes.headers;
          payloadData.is_trusted = responseTrusted;
          // A 401 page is rendered for a signed-out request: never revalidate it.
          payloadData.etag = isUnauthenticated ? undefined : responseEtag;
          if (!payloadData.telemetry && headerTelemetry) {
            payloadData.telemetry = headerTelemetry;
          }
          if (serverRoute) {
            payloadData.route = serverRoute;
          }
          // A page that carries only the route's state (no root): the server
          // knew this client holds the layout. Show the held layout with the
          // new state; without one, it is a page with nothing to show.
          if (!payloadData.html_content?.trim()) {
            const respRoute = payloadData.route || canonicalRoute;
            const held = cachePlugin
              ? cachePlugin.get(respRoute) ||
                cachePlugin.get(canonicalRoute) ||
                cachePlugin.get(pathOnly || cleanPath)
              : null;
            if (
              held?.html_content &&
              (!payloadData.lfh || !held.lfh || held.lfh === payloadData.lfh)
            ) {
              return {
                ...held,
                dynamic_state: payloadData.dynamic_state,
                headers: res.headers,
                is_trusted: trustFromResponse(res, held.is_trusted === true),
                etag: responseEtag ?? held.etag,
              };
            }
          }
        }
        return payloadData;
      }
      return Promise.reject(res.statusText);
    })
    .then(async (data: any) => {
      if (data?.is_304_unchanged) {
        finishNav(
          canonicalRoute,
          data,
          performance.now(),
          options?.replace,
          displayUrl,
          'Client Memory',
          true,
        );
        return;
      }

      const targetRouteKey = normalizeRouteKey(data?.route || canonicalRoute);
      if (cachePlugin) {
        cachePlugin.set(targetRouteKey, data);
        cachePlugin.set(canonicalRoute, data);
        cachePlugin.set(pathOnly || cleanPath, data);
      }
      if (typeof offlinePlugin?.saveRouteToOfflineCache === 'function') {
        offlinePlugin.saveRouteToOfflineCache(
          targetRouteKey,
          data,
          data?.offline_mode,
        );
        if (canonicalRoute !== targetRouteKey) {
          offlinePlugin.saveRouteToOfflineCache(
            canonicalRoute,
            data,
            data?.offline_mode,
          );
        }
      }

      if (isForeignRuntime(data)) {
        console.debug(
          `✨ [Aether SPA] "${canonicalRoute}" was rendered for another runtime; loading it as a page.`,
        );
        window.location.assign(displayUrl || canonicalRoute);
        return;
      }

      const currentDomRoute = getRootEl()?.getAttribute(AE.ATTR_ROUTE);
      const isRouteMatch =
        currentDomRoute === canonicalRoute ||
        normalizeRouteKey(currentDomRoute || '') === canonicalRoute;

      if (!data?.html_content?.trim() && !isRouteMatch) {
        console.debug(
          '✨ [Aether SPA]',
          `Empty HTML content for new route "${canonicalRoute}". Falling back to full page navigation.`,
        );
        window.location.assign(displayUrl || canonicalRoute);
        return;
      }

      const renderStart = performance.now();
      await applyStylesheetAndLayout(
        data,
        renderStart,
        options?.transition,
        options?.isPopState,
        targetHash,
        'Server',
      );
      finishNav(
        canonicalRoute,
        data,
        renderStart,
        options?.replace,
        displayUrl,
        'Server',
        false,
      );
    })
    .catch((err: any) => {
      console.debug(
        '✨ [Aether SPA]',
        `⚠️ Network/Server error fetching route "${pathOnly || cleanPath}":`,
        err,
      );
      if (!options?.isPopState && typeof window !== 'undefined') {
        const dest = `${displayUrl || pathOnly || cleanPath}${targetHash}`;
        if (options?.replace) {
          window.location.replace(dest);
        } else {
          window.location.assign(dest);
        }
      }
    });
}

async function revalidateRouteInBackground(
  canonicalRoute: string,
  displayUrl: string,
  staleData: AetherLayoutPayload,
  targetHash?: string,
): Promise<void> {
  try {
    const cachePlugin = (window as any).AetherPlugins?.route_cache;
    const offlinePlugin = (window as any).AetherPlugins?.offline;
    const extraHeaders: Record<string, string> = {
      'Accept': ROUTE_DOCUMENT_ACCEPT,
      ...(typeof cachePlugin?.getHeaders === 'function'
        ? cachePlugin.getHeaders(canonicalRoute)
        : {}),
      ...(typeof offlinePlugin?.getHeaders === 'function'
        ? offlinePlugin.getHeaders(canonicalRoute)
        : {}),
    };
    // The validator is the ETag the server sent with the stale payload,
    // replayed verbatim. It is salted with the server build, so a payload
    // rendered by an older server never revalidates as fresh.
    if (staleData?.etag) {
      extraHeaders['If-None-Match'] = staleData.etag;
    }

    const fetchFn = (window as any).Aether?.fetch || fetch;
    const activeLocale = activeAppLocale(displayUrl);
    const revalQuery = activeLocale
      ? `?format=spa&lang=${encodeURIComponent(activeLocale)}`
      : '?format=spa';
    const res = await fetchRouteDocument(
      fetchFn,
      `${routeDocumentUrl(canonicalRoute)}${revalQuery}`,
      {
        headers: extraHeaders,
        enableOfflineFallback: false,
        // The user's credentials only where the page asking is trusted (§22), as
        // for a prefetch.
        aetherAuth: {
          kind: 'route',
          trusted:
            (typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) ||
            isRuntimeRouteTrusted(),
        },
      },
    );
    if (!verifyRouteResponse(res, ROUTE_DOCUMENT_MEDIA_TYPES)) {
      console.debug(
        `[Aether SPA] Revalidation response for "${canonicalRoute}" rejected (origin, type or media type).`,
      );
      return;
    }

    if (res.status === 304) {
      console.debug(
        `🧭 ✨ [Aether SPA] Verified "${canonicalRoute}": layout is fresh (304 Not Modified).`,
      );
      staleData.is_trusted = trustFromResponse(
        res,
        staleData.is_trusted === true,
      );
      cachePlugin?.touch?.(canonicalRoute);
      cachePlugin?.touch?.(displayUrl);
      return;
    }

    if (res.ok) {
      const freshData: AetherLayoutPayload = await readRouteDocument(
        res,
        canonicalRoute,
      );
      const isHtmlChanged = Boolean(
        freshData.html_content &&
        freshData.html_content.trim() !== '' &&
        freshData.html_content !== staleData.html_content,
      );

      // The page may show another route by now (or `Aether.revalidate(route)`
      // named one it never showed): that route's state and layout only refresh
      // its cache entry.
      const isCurrentRoute =
        normalizeRouteKey(
          getRootEl()?.getAttribute(AE.ATTR_ROUTE) || window.location.pathname,
        ) === canonicalRoute;

      let isStateChanged = false;
      if (freshData.dynamic_state) {
        try {
          const newState =
            typeof freshData.dynamic_state === 'string'
              ? JSON.parse(freshData.dynamic_state)
              : freshData.dynamic_state;
          const oldState =
            typeof staleData.dynamic_state === 'string'
              ? JSON.parse(staleData.dynamic_state)
              : staleData.dynamic_state || {};
          if (JSON.stringify(newState) !== JSON.stringify(oldState)) {
            isStateChanged = true;
          }
          // The fresh state replaces the stale one: keys it no longer carries
          // are deleted, not left at their old values.
          const Aether = (window as any).Aether;
          if (!isCurrentRoute) {
            // Cached below.
          } else {
            const stateOpts =
              typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED
                ? undefined
                : {isTrusted: freshData.is_trusted === true};
            if (Aether?.replaceRouteState) {
              if (stateOpts) Aether.replaceRouteState(newState, stateOpts);
              else Aether.replaceRouteState(newState);
            } else if (Aether?.applyStateDelta) {
              dropStaleRouteState(newState);
              Aether.applyStateDelta(
                newState,
                stateOpts
                  ? {allowExperiments: true, isTrusted: stateOpts.isTrusted}
                  : {allowExperiments: true},
              );
            }
          }
        } catch (_) {}
      }

      if (isHtmlChanged) {
        if (isCurrentRoute) {
          console.debug(
            `🧭 🔄 [Aether SPA] Server layout updated. Live-patching route "${canonicalRoute}"`,
          );
          await applyStylesheetAndLayout(
            freshData,
            performance.now(),
            'none',
            true,
            targetHash,
            'Server',
          );
        }
        if (cachePlugin) {
          cachePlugin.set(canonicalRoute, freshData);
        }
        if (typeof offlinePlugin?.saveRouteToOfflineCache === 'function') {
          offlinePlugin.saveRouteToOfflineCache(
            canonicalRoute,
            freshData,
            freshData.offline_mode,
          );
        }
      } else if (isStateChanged) {
        console.debug(
          `🧭 🔄 [Aether SPA] Synced dynamic state updates for "${canonicalRoute}"`,
        );
        const mergedData = {
          ...staleData,
          ...freshData,
          html_content: staleData.html_content,
        };
        if (cachePlugin) {
          cachePlugin.set(canonicalRoute, mergedData);
        }
      } else {
        console.debug(
          `🧭 ✨ [Aether SPA] Verified "${canonicalRoute}": layout and state are fresh.`,
        );
        const mergedData = {
          ...staleData,
          ...freshData,
          html_content: staleData.html_content,
        };
        if (cachePlugin) {
          cachePlugin.set(canonicalRoute, mergedData);
        }
      }
      cachePlugin?.touch?.(canonicalRoute);
      cachePlugin?.touch?.(displayUrl);
    }
  } catch (err) {
    console.debug('🧭 ⚠️ [Aether SPA] Background revalidation failed:', err);
  }
}

const plugin = {
  name: 'spa',
  navigate,
  applyStylesheetAndLayout,
  applySlotFragments,
  switchInPageRoute,
  parseNavAction,
  extractNavInfoFromElement,
};

const win = typeof window !== 'undefined' ? (window as any) : null;
if (win) {
  win.AetherPlugins = win.AetherPlugins || {};
  win.AetherPlugins['spa'] = plugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('spa', plugin);
  }
}

export default plugin;

if (typeof window !== 'undefined') {
  (window as any).Aether = (window as any).Aether || {};
  (window as any).Aether.applySlotFragments = applySlotFragments;
  (window as any).Aether.switchInPageRoute = switchInPageRoute;
  (window as any).Aether.revalidate = async (targetRoute?: string) => {
    if (
      targetRoute &&
      !isRuntimeRouteTrusted() &&
      isUntrustedRouteBlocked(targetRoute)
    ) {
      return;
    }
    const routeToRefresh = normalizeRouteKey(
      targetRoute ||
        document.getElementById(AE.ID_ROOT)?.getAttribute(AE.ATTR_ROUTE) ||
        window.location.pathname,
    );
    const cache = (window as any).AetherPlugins?.route_cache;
    const cached = cache?.get?.(routeToRefresh);
    if (cached) {
      await revalidateRouteInBackground(routeToRefresh, routeToRefresh, cached);
    } else {
      // Nothing cached to revalidate against, so refetch the route. Keep the
      // address bar's own path and query when it names this route, and force
      // the fetch past the same-page shortcut.
      const here = window.location.pathname + window.location.search;
      const [, unlocalizedPath] = splitLocalePrefix(window.location.pathname);
      const unmountedPath = stripAppBase(unlocalizedPath);
      const isCurrentRoute =
        normalizeRouteKey(window.location.pathname) === routeToRefresh ||
        normalizeRouteKey(unmountedPath) === routeToRefresh;
      const target = !targetRoute && isCurrentRoute ? here : routeToRefresh;
      await navigate(target, {replace: true, force: true});
    }
  };

  if (!(window as any).__ae_spa_popstate_bound) {
    (window as any).__ae_spa_popstate_bound = true;
    if ('scrollRestoration' in window.history) {
      try {
        window.history.scrollRestoration = 'manual';
      } catch (_) {}
    }

    window.addEventListener('popstate', (e: PopStateEvent) => {
      const isSameLoc = Boolean((window as any).__ae_loc_is_same_route?.(e));
      const routerEl = document.querySelector<HTMLElement>(
        `[${AE.ATTR_ROUTER}]`,
      );
      if (routerEl && routerEl.getAttribute(AE.ATTR_HISTORY) === 'browser') {
        const subroute =
          e.state?.subroute ||
          routerEl.getAttribute(AE.ATTR_INITIAL) ||
          '/home';
        if (
          (e.state?.inPageRoute && !e.state?.__aetherLoc) ||
          routerEl.getAttribute(AE.ATTR_ACTIVE) !== subroute
        ) {
          switchInPageRoute(subroute, true, true);
          return;
        }
      }

      if (isSameLoc) {
        return;
      }

      const targetRoute =
        e.state?.route ||
        window.location.pathname +
          window.location.search +
          window.location.hash;
      navigateInternal(targetRoute, {replace: true, isPopState: true});
    });

    if (window.location.hash) {
      const el = getElById(window.location.hash.substring(1));
      if (el) {
        requestAnimationFrame(() => {
          scrollElementIntoContainer(el, 'smooth');
        });
      }
    }
  }
}
