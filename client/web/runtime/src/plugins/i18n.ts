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

// client/web/runtime/src/plugins/i18n.ts
// Aether i18n, ICU MessageFormat/CLDR plural & Intl formatting, locale switching,
// and <Trans> rich-text run rendering plugin.

import {AE} from '../constants';
import {
  formatDateTime,
  formatList,
  formatMessage,
  formatMessageRuns,
  formatNumber,
  formatRelativeTime,
  isValidBcp47Tag,
  localeToDirection,
  messageExists,
  normalizeMessageKey,
  parseNumber,
  resolveDefaultLocale,
  resolveMessageLocale,
  toFixed,
  type DateTimeFormatOptions,
  type I18nFormattedArg,
  type I18nMessage,
  type I18nPlural,
  type I18nToken,
  type NumberFormatOptions,
} from '../i18n_format';
import {
  localePrefixConfig,
  localizedPath,
  setPendingLocaleOverride,
  splitLocalePrefix,
  type AetherI18nInstance,
} from './common';

export {
  formatDateTime,
  formatList,
  formatMessage,
  formatMessageRuns,
  formatNumber,
  formatRelativeTime,
  isValidBcp47Tag,
  localeToDirection,
  messageExists,
  normalizeMessageKey,
  parseNumber,
  resolveDefaultLocale,
  resolveMessageLocale,
  toFixed,
  type AetherI18nInstance,
  type DateTimeFormatOptions,
  type I18nFormattedArg,
  type I18nMessage,
  type I18nPlural,
  type I18nToken,
  type NumberFormatOptions,
};

interface AetherWindowShape {
  Aether?: {
    state?: Record<string, unknown>;
    _liveState?: Record<string, unknown>;
    sys?: {locale?: string; dir?: string};
    revalidate?: () => Promise<void>;
    evalExpr?: (
      expr: string,
      stateCtx?: Record<string, unknown>,
      element?: Node,
    ) => unknown;
    _renderRichText?: (host: HTMLElement, text: string) => void;
  };
  AetherPlugins?: {
    common?: Record<string, unknown>;
    i18n?: Record<string, unknown>;
    route_cache?: {clear?: () => void};
    spa?: {
      navigate?: (
        route: string,
        opts?: {replace?: boolean; force?: boolean},
      ) => Promise<void>;
    };
  };
}

let localeSwitchGeneration = 0;
let activeLocaleSwitch: Promise<void> | null = null;

/**
 * Rewrites an explicit `?lang=` in the address bar to the new choice (or drops
 * it when clearing), since `?lang=` outranks the cookie on the next load.
 */
function syncLangQueryParam(tag: string): void {
  if (typeof window === 'undefined' || !window.history?.replaceState) {
    return;
  }
  try {
    const url = new URL(window.location.href);
    const cfg = localePrefixConfig();
    if (cfg) {
      // Locale prefixes: `/es/docs` becomes `/ja/docs` (or `/docs` for the
      // unprefixed default locale and when clearing the choice).
      const [, rest] = splitLocalePrefix(url.pathname);
      url.pathname = localizedPath(rest, tag || cfg.default);
      url.searchParams.delete('lang');
      window.history.replaceState(
        window.history.state,
        '',
        url.pathname + url.search + url.hash,
      );
      return;
    }
    if (!url.searchParams.has('lang')) {
      return;
    }
    if (tag) {
      url.searchParams.set('lang', tag);
    } else {
      url.searchParams.delete('lang');
    }
    window.history.replaceState(
      window.history.state,
      '',
      url.pathname + url.search + url.hash,
    );
  } catch (_) {}
}

/**
 * Creates the web runtime `Aether.i18n` object backed by `sys.locale`,
 * `sys.dir`, the `ae_locale` cookie, and `Aether.revalidate()`.
 */
export function createAetherI18n(): AetherI18nInstance {
  const getWin = (): AetherWindowShape | null =>
    typeof window !== 'undefined'
      ? (window as unknown as AetherWindowShape)
      : null;
  return {
    get language(): string {
      const win = getWin();
      const fromState =
        win?.Aether?.state?.[AE.KEY_SYS_LOCALE] ??
        win?.Aether?._liveState?.[AE.KEY_SYS_LOCALE] ??
        win?.Aether?.sys?.locale;
      return typeof fromState === 'string' && fromState.trim()
        ? fromState.trim()
        : 'en';
    },
    get resolvedLanguage(): string {
      return this.language;
    },
    dir(lng?: string): 'ltr' | 'rtl' {
      if (typeof lng === 'string' && lng.trim().length > 0) {
        return localeToDirection(lng);
      }
      const win = getWin();
      const fromState =
        win?.Aether?.state?.[AE.KEY_SYS_DIR] ??
        win?.Aether?._liveState?.[AE.KEY_SYS_DIR] ??
        win?.Aether?.sys?.dir;
      return fromState === 'rtl' ? 'rtl' : 'ltr';
    },
    t(key: string, options?: Record<string, unknown> | string | null): string {
      return formatMessage(key, options);
    },
    exists(key: string, options?: {ns?: string} | null): boolean {
      const raw = typeof key === 'string' ? key.trim() : '';
      if (!raw) return false;
      const effectiveKey =
        options &&
        typeof options === 'object' &&
        typeof options.ns === 'string' &&
        options.ns.trim() &&
        !raw.includes(':')
          ? `${options.ns.trim()}:${raw}`
          : raw;
      return messageExists(effectiveKey);
    },
    changeLanguage(lng?: string): Promise<void> {
      let tag: string;
      if (lng === undefined || lng === null) {
        tag = '';
      } else if (typeof lng === 'string') {
        tag = lng.trim().replace(/_/g, '-');
        if (tag !== '' && !isValidBcp47Tag(tag)) {
          return Promise.resolve();
        }
      } else {
        return Promise.resolve();
      }

      if (typeof document !== 'undefined') {
        try {
          document.cookie = tag
            ? `ae_locale=${encodeURIComponent(tag)}; path=/; max-age=31536000; SameSite=Lax`
            : 'ae_locale=; path=/; max-age=0; SameSite=Lax';
        } catch (_) {}
      }
      syncLangQueryParam(tag);

      // Switches run one at a time and only the latest request renders, so a
      // slow response for an earlier choice can never land after a later one.
      const generation = ++localeSwitchGeneration;
      const run = async (): Promise<void> => {
        if (generation !== localeSwitchGeneration) {
          return;
        }
        const win = getWin();
        // An earlier switch's navigation may have rewritten the address bar
        // while this one waited.
        syncLangQueryParam(tag);
        setPendingLocaleOverride(tag);
        try {
          win?.AetherPlugins?.route_cache?.clear?.();
          if (typeof win?.Aether?.revalidate === 'function') {
            await win.Aether.revalidate();
          } else if (typeof win?.AetherPlugins?.spa?.navigate === 'function') {
            const here =
              typeof window !== 'undefined'
                ? window.location.pathname + window.location.search
                : '/';
            await win.AetherPlugins.spa.navigate(here, {
              replace: true,
              force: true,
            });
          } else if (typeof window !== 'undefined') {
            // No SPA router on this page: the cookie is set, so a reload
            // renders the new language.
            window.location.reload();
          }
        } catch (err: unknown) {
          console.debug('[Aether i18n] changeLanguage failed:', err);
        } finally {
          setPendingLocaleOverride(null);
        }
      };
      const previous = activeLocaleSwitch;
      const current = previous ? previous.then(run) : run();
      activeLocaleSwitch = current;
      void current.then(() => {
        if (activeLocaleSwitch === current) {
          activeLocaleSwitch = null;
        }
      });
      return current;
    },
  };
}

const richActionAttrs = new Set([
  AE.ATTR_CLICK,
  AE.ATTR_PRESS,
  AE.ATTR_ONCE,
  AE.ATTR_DEBOUNCE,
  AE.ATTR_THROTTLE,
  AE.ATTR_PREVENT,
  AE.ATTR_STOP,
  'role',
  'tabindex',
] as string[]);

/**
 * Re-renders a rich-text message: `text` is the plain `formatMessage` output
 * and the `ae-rich` expression yields the `formatMessageRuns` JSON. Builds
 * allowlisted elements with `textContent` only (no HTML parsing); runs nest,
 * overlapping runs are dropped, and `\n` becomes `<br>`.
 */
export function renderRichText(host: HTMLElement, text: string): void {
  const win =
    typeof window !== 'undefined'
      ? (window as unknown as AetherWindowShape)
      : null;
  let runs: Array<{tag: string; start: number; length: number}> = [];
  let components: Record<string, string[]> = {};
  try {
    const rawRuns = win?.Aether?.evalExpr?.(
      host.getAttribute(AE.ATTR_RICH) || '',
      win.Aether._liveState,
      host,
    );
    const parsed = JSON.parse(typeof rawRuns === 'string' ? rawRuns : '[]');
    if (Array.isArray(parsed)) runs = parsed;
    const parsedComponents = JSON.parse(
      host.getAttribute(AE.ATTR_RICH_COMPONENTS) || '{}',
    );
    if (parsedComponents && typeof parsedComponents === 'object') {
      components = parsedComponents;
    }
  } catch (_) {}
  runs = runs
    .filter(
      (r) =>
        r &&
        typeof r.tag === 'string' &&
        Number.isFinite(r.start) &&
        Number.isFinite(r.length),
    )
    .sort((a, b) => a.start - b.start || b.length - a.length);
  const allowed = new Set(['b', 'strong', 'i', 'em', 'code', 'a', 'span']);
  const safeHref = (h: string) =>
    /^(?:[a-z][a-z0-9+.-]*:)/i.test(h) && !/^(?:https?|mailto|tel):/i.test(h)
      ? ''
      : h;
  const appendPlain = (parent: Node, str: string) => {
    str.split('\n').forEach((line, i) => {
      if (i > 0) parent.appendChild(document.createElement('br'));
      if (line) parent.appendChild(document.createTextNode(line));
    });
  };
  const total = text.length;
  const isLowSurrogate = (i: number) =>
    i > 0 && i < total && (text.charCodeAt(i) & 0xfc00) === 0xdc00;
  let next = 0;
  const build = (parent: Node, start: number, end: number) => {
    let cursor = start;
    while (next < runs.length && runs[next].start < end) {
      const run = runs[next++];
      const rawStart = Math.trunc(run.start);
      const rawEnd = run.length > 0 ? rawStart + Math.trunc(run.length) : total;
      let runStart = Math.max(0, Math.min(rawStart, end));
      let runEnd = Math.max(runStart, Math.min(rawEnd, end));
      if (isLowSurrogate(runStart)) runStart = Math.max(cursor, runStart - 1);
      if (runEnd > runStart && isLowSurrogate(runEnd)) {
        runEnd = Math.min(end, runEnd + 1);
      }
      if (runStart < cursor || runEnd <= runStart) continue;
      appendPlain(parent, text.slice(cursor, runStart));
      const spec = components[run.tag];
      const tag = Array.isArray(spec) && allowed.has(spec[0]) ? spec[0] : '';
      let target: Node = parent;
      if (tag) {
        const el = document.createElement(tag);
        const href =
          tag === 'a' && typeof spec[1] === 'string' ? safeHref(spec[1]) : '';
        if (href) el.setAttribute('href', href);
        const extra = spec[2] as unknown;
        if (extra && typeof extra === 'object') {
          for (const [k, v] of Object.entries(
            extra as Record<string, unknown>,
          )) {
            if (richActionAttrs.has(k) && typeof v === 'string') {
              el.setAttribute(k, v);
            }
          }
        }
        parent.appendChild(el);
        target = el;
      }
      build(target, runStart, runEnd);
      cursor = runEnd;
    }
    appendPlain(parent, text.slice(cursor, end));
  };
  const frag = document.createDocumentFragment();
  build(frag, 0, text.length);
  host.replaceChildren(frag);
}

export function initI18n(_ctx?: unknown): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.formatDateTime = formatDateTime;
  win.Aether.formatMessage = formatMessage;
  win.Aether.formatMessageRuns = formatMessageRuns;
  win.Aether.formatNumber = formatNumber;
  win.Aether.parseNumber = parseNumber;
  win.Aether.formatRelativeTime = formatRelativeTime;
  win.Aether.formatList = formatList;
  win.Aether.toFixed = toFixed;
  win.Aether._renderRichText = renderRichText;
  win.Aether.i18n = win.Aether.i18n ?? createAetherI18n();
  if (typeof win.Aether.i18n.t !== 'function') {
    win.Aether.i18n.t = (
      key: string,
      options?: Record<string, unknown> | string | null,
    ) => formatMessage(key, options);
  }
  if (typeof win.Aether.i18n.exists !== 'function') {
    win.Aether.i18n.exists = (key: string, options?: {ns?: string} | null) =>
      messageExists(
        options?.ns && !String(key ?? '').includes(':')
          ? `${options.ns.trim()}:${String(key ?? '').trim()}`
          : String(key ?? ''),
      );
  }
  win.formatDateTime = win.formatDateTime ?? formatDateTime;
  win.formatMessage = win.formatMessage ?? formatMessage;
  win.formatNumber = win.formatNumber ?? formatNumber;
  win.parseNumber = win.parseNumber ?? parseNumber;
  win.formatRelativeTime = win.formatRelativeTime ?? formatRelativeTime;
  win.formatList = win.formatList ?? formatList;
  win.toFixed = win.toFixed ?? toFixed;
  win.i18n = win.i18n ?? win.Aether.i18n;
  win.useTranslation =
    win.useTranslation ??
    ((ns?: string | string[], options?: {keyPrefix?: string}) => {
      const nsPrefix =
        typeof ns === 'string' && ns.trim()
          ? ns.trim()
          : Array.isArray(ns) && typeof ns[0] === 'string' && ns[0].trim()
            ? ns[0].trim()
            : '';
      const keyPrefix =
        options &&
        typeof options === 'object' &&
        typeof options.keyPrefix === 'string' &&
        options.keyPrefix.trim()
          ? options.keyPrefix.trim()
          : '';
      return {
        t: (key: string, opts?: Record<string, unknown> | string | null) => {
          let k = String(key ?? '');
          if (keyPrefix && !k.includes(':')) {
            k = `${keyPrefix}.${k}`;
          }
          if (nsPrefix && !k.includes(':')) {
            k = `${nsPrefix}:${k}`;
          }
          return win.Aether.i18n.t(k, opts);
        },
        i18n: win.Aether.i18n,
        ready: true,
      };
    });

  win.AetherPlugins = win.AetherPlugins ?? {};
  if (win.AetherPlugins.common) {
    win.AetherPlugins.common.formatDateTime = formatDateTime;
    win.AetherPlugins.common.formatMessage = formatMessage;
    win.AetherPlugins.common.formatNumber = formatNumber;
    win.AetherPlugins.common.parseNumber = parseNumber;
    win.AetherPlugins.common.formatRelativeTime = formatRelativeTime;
    win.AetherPlugins.common.formatList = formatList;
    win.AetherPlugins.common.toFixed = toFixed;
    win.AetherPlugins.common.i18n = win.Aether.i18n;
  }
}

/** Manifest id prefix of a static message's closure (`staticMessageExpr`). */
const STATIC_MESSAGE_EXPR_PREFIX = 'i18n:';

/**
 * The expression id that formats static message `key` (an `ae-i18n`
 * element: SSR shipped no closure for it, see html.rs). Registers the closure
 * in the page's expression manifest on first use, so the text re-renders
 * through the ordinary slot path on a locale change. `undefined` when there
 * is no key.
 */
function staticMessageExpr(win: any, key: string | null): string | undefined {
  if (!key) return undefined;
  const id = STATIC_MESSAGE_EXPR_PREFIX + key;
  const manifest = (win[AE.EXPANDO_EXPR_MANIFEST] ??= {});
  if (!Object.prototype.hasOwnProperty.call(manifest, id)) {
    manifest[id] = () => formatMessage(key);
  }
  return id;
}

export function seedI18nState(root?: Node): Record<string, unknown> {
  if (typeof window === 'undefined' || !root) return {};
  const win = window as any;
  const slotRegistry = win.Aether?._slotRegistry as
    | Map<string, any[]>
    | undefined;
  if (!slotRegistry) return {};
  const addSlot = (key: string, b: any) => {
    let list = slotRegistry.get(key);
    if (!list) slotRegistry.set(key, (list = []));
    let slot = list.find(
      (x: any) => x.node === b.node && x.prop === b.prop && x.spec === b.spec,
    );
    if (!slot) {
      slot = b;
      list.push(slot);
    }
    (slot.staticKeys ??= new Set()).add(key);
  };
  for (const el of [
    ...((root as HTMLElement).hasAttribute?.(AE.ATTR_FORMAT)
      ? [root as HTMLElement]
      : []),
    ...Array.from(
      (root as ParentNode).querySelectorAll?.(`[${AE.ATTR_FORMAT}]`) ?? [],
    ),
  ] as HTMLElement[]) {
    if (win.Aether?._itemRow?.(el) || el.closest?.(`[${AE.ATTR_ITEM}]`)) {
      continue;
    }
    const expr =
      el.getAttribute(AE.ATTR_EXPR) ||
      staticMessageExpr(win, el.getAttribute(AE.ATTR_I18N)) ||
      undefined;
    if (!expr) continue;
    const textNode: Node =
      el.hasAttribute(AE.ATTR_RICH) || el.hasAttribute(AE.ATTR_RUNS)
        ? el
        : ((Array.from(el.childNodes).find(
            (n) => n.nodeType === Node.TEXT_NODE,
          ) as Text | undefined) ??
          el.appendChild(document.createTextNode('')));
    const fmtSlot = {
      id: el.id || '',
      node: textNode,
      prop: 'text',
      expr,
    };
    addSlot(AE.KEY_SYS_DEVICE_LOCALE, fmtSlot);
    addSlot(AE.KEY_SYS_LOCALE, fmtSlot);
  }
  const liveState = win.Aether?._liveState ?? {};
  const seeded: Record<string, unknown> = {};
  if (slotRegistry.get(AE.KEY_SYS_DEVICE_LOCALE)?.length) {
    seeded[AE.KEY_SYS_DEVICE_LOCALE] =
      (liveState[AE.KEY_SYS_DEVICE_LOCALE] as string) ||
      win.Aether?.sys?.deviceLocale ||
      'en-US';
  }
  if (slotRegistry.get(AE.KEY_SYS_LOCALE)?.length) {
    seeded[AE.KEY_SYS_LOCALE] =
      (liveState[AE.KEY_SYS_LOCALE] as string) ||
      win.Aether?.sys?.locale ||
      'en';
  }
  return seeded;
}

export const i18nPlugin = {
  name: 'i18n',
  init: initI18n,
  seedState: seedI18nState,
  formatDateTime,
  formatMessage,
  formatMessageRuns,
  formatNumber,
  formatRelativeTime,
  formatList,
  toFixed,
  createAetherI18n,
  renderRichText,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  initI18n();
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.i18n = i18nPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('i18n', i18nPlugin);
  }
}
