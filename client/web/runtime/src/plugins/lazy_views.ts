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

import {initScrollViews, scrollToItem} from '../scroll_views';
import {settleSuspense, suspendSuspense, suspenseSourceId} from '../suspense';
import {
  activeAppLocale,
  effectiveOrigin,
  LAZY_LOAD_VIEWPORT_MARGIN,
  observeViewport,
  unobserveViewport,
  verifyRouteResponse,
} from './common';
import {
  fetchRouteDocument,
  parseInertFragment,
  readRouteDocument,
  ROUTE_DOCUMENT_ACCEPT,
  ROUTE_DOCUMENT_MEDIA_TYPES,
  routeDocumentUrl,
  runRouteScripts,
} from './route_document';

// ---------------------------------------------------------------------------
// Lazy views. A view loads its route's page when it first comes into view.
// Its `ae-lazy` target may be bound (a dynamic `src` / `lazyTargetUrl`, C6):
// the kernel's `ae-attr` binding rewrites the attribute, and the view loads
// the new target. A change aborts the load in flight, and the old content
// stays until the new content swaps in (no flash); the swap runs the old
// subtree's teardowns (its lifecycle scopes leave with its markup, as on an
// SPA navigation, when `Aether.init` runs on the view). Changes within one
// animation frame coalesce into one load. The target goes through the same
// same-origin and media-type checks as a static one.
// ---------------------------------------------------------------------------

/** Per-view load bookkeeping, as the view's `EXPANDO_LAZY`. */
interface LazyViewState {
  /** The root the view was found under (relative targets resolve against its route). */
  root: HTMLElement | Document;
  /** Bumped by every load and unload: a load whose generation is stale drops its result. */
  gen: number;
  /** Aborts the fetch in flight. */
  controller: AbortController | null;
  /** The resolved target of the content on screen ('' when none was loaded). */
  shown: string;
  /** `shown`, once its route scripts ran and the view was initialised. */
  settled: string;
  /** The view's own children (its placeholder), kept while loaded content replaces them. */
  placeholder: Node[] | null;
  /** The resolved target of the load in flight ('' when none). */
  pending: string;
  /** An `ae-lazy` change is queued for the next animation frame. */
  queued: boolean;
  observer: MutationObserver | null;
}

const EXPANDO_LAZY = '__aeLazy';

/** A lazy view element carrying its bookkeeping. */
interface LazyViewElement extends Element {
  [EXPANDO_LAZY]?: LazyViewState;
}

/** `ae-lazy` values that name no route: the view waits for a real one. */
function isLazyPlaceholder(raw: string | null): boolean {
  return !raw || raw === 'true' || raw === 'suspense';
}

/** A target with a scheme other than http(s) (`about:invalid#…` from the URL policy, …). */
const NON_ROUTE_SCHEME = /^(?!https?:)[a-z][a-z0-9+.-]*:/i;

/**
 * `raw` resolved against the route of `root` (a relative target is relative
 * to the current route's directory, as before), or null for a placeholder.
 */
export function resolveLazyTarget(
  raw: string | null,
  root: HTMLElement | Document,
): string | null {
  if (isLazyPlaceholder(raw)) return null;
  let targetUrl = raw as string;
  if (
    !targetUrl.startsWith('/') &&
    !targetUrl.includes('://') &&
    !NON_ROUTE_SCHEME.test(targetUrl)
  ) {
    const currentRoute =
      (root as HTMLElement).getAttribute?.(AE.ATTR_ROUTE) ||
      (root as HTMLElement | Document)
        .querySelector?.(`[${AE.ATTR_ROUTE}]`)
        ?.getAttribute(AE.ATTR_ROUTE) ||
      (typeof window !== 'undefined' ? window.location.pathname : '/');
    const parts = currentRoute.split('/');
    parts.pop();
    targetUrl = parts.join('/') + '/' + targetUrl;
  }
  return targetUrl;
}

/**
 * Whether `targetUrl` is a route of this origin. Anything else (another
 * origin, `about:invalid#…` from the URL policy, another scheme) is never
 * fetched: the response would be refused anyway (`verifyRouteResponse`).
 */
function isSameOriginTarget(targetUrl: string): boolean {
  if (NON_ROUTE_SCHEME.test(targetUrl)) return false;
  if (!targetUrl.includes('://') && !targetUrl.startsWith('//')) return true;
  if (typeof window === 'undefined' || !window.location) return false;
  const origin = effectiveOrigin();
  if (!origin) return false;
  try {
    return new URL(targetUrl, window.location.href).origin === origin;
  } catch (_) {
    return false;
  }
}

function lazyStateOf(
  el: HTMLElement,
  root: HTMLElement | Document,
): LazyViewState {
  const host = el as LazyViewElement;
  let st = host[EXPANDO_LAZY];
  if (!st) {
    st = {
      root,
      gen: 0,
      controller: null,
      shown: '',
      settled: '',
      placeholder: null,
      pending: '',
      queued: false,
      observer: null,
    };
    host[EXPANDO_LAZY] = st;
  }
  return st;
}

/** Abandons the view's load in flight, if any: its result is dropped. */
function abortLazyLoad(st: LazyViewState): void {
  st.gen++;
  st.controller?.abort();
  st.controller = null;
  st.pending = '';
}

/**
 * Stops every lazy view inside `el` (the subtree about to be replaced): their
 * loads in flight, their viewport observers and their `ae-lazy` watchers.
 */
function retireNestedLazyViews(el: HTMLElement): void {
  el.querySelectorAll?.(`[${AE.ATTR_LAZY}]`).forEach((inner) => {
    const st = (inner as LazyViewElement)[EXPANDO_LAZY];
    if (st) {
      abortLazyLoad(st);
      st.observer?.disconnect();
      st.observer = null;
    }
    unobserveViewport(inner);
  });
}

/** Re-initialises `el` (the kernel's teardown of whatever left it, then its new content). */
function reinitLazyView(el: HTMLElement): void {
  const init = (
    window as unknown as {Aether?: {init?: (root: Element) => void}}
  ).Aether?.init;
  if (typeof init === 'function') {
    try {
      init(el);
    } catch (e) {}
  }
}

/**
 * Removes content loaded for an earlier target, running its teardowns, and
 * puts the view's own children (its placeholder) back, as Android and iOS do.
 */
function clearShownContent(el: HTMLElement, st: LazyViewState): void {
  if (!st.shown) return;
  st.shown = '';
  st.settled = '';
  retireNestedLazyViews(el);
  el.replaceChildren(...(st.placeholder ?? []));
  st.placeholder = null;
  reinitLazyView(el);
}

/** Loads `targetUrl` into `el`: fetch, verify, parse inertly, swap, route scripts, init. */
function loadLazyView(
  el: HTMLElement,
  st: LazyViewState,
  targetUrl: string,
): void {
  abortLazyLoad(st);
  const gen = st.gen;
  const controller =
    typeof AbortController !== 'undefined' ? new AbortController() : null;
  st.controller = controller;
  st.pending = targetUrl;
  // Cleared and pending in one step: `initLazyViews` must not pick the view
  // up again (it selects views without the attribute) while it loads.
  el.setAttribute(AE.ATTR_LAZY_LOADED, 'pending');
  el.classList.remove(AE.CLASS_LAZY_ERROR);
  const superseded = () => gen !== st.gen || !el.isConnected;
  const source = suspenseSourceId(el, 'lv');

  const activeLocale = activeAppLocale(targetUrl);
  const langQuery = activeLocale
    ? `&lang=${encodeURIComponent(activeLocale)}`
    : '';
  const fetchUrl = targetUrl.includes('://')
    ? targetUrl
    : `${routeDocumentUrl(targetUrl)}?format=spa${langQuery}`;
  // The view is its route's page, parsed inertly: nothing in it runs.
  // Its code arrives as its route script (and, on an untrusted route,
  // its sandbox script), as for an SPA navigation.
  Promise.resolve()
    .then(() => {
      if (!isSameOriginTarget(targetUrl)) {
        throw new Error('lazy view target is not a same-origin route URL');
      }
      return fetchRouteDocument(fetch, fetchUrl, {
        headers: {Accept: ROUTE_DOCUMENT_ACCEPT},
        ...(controller ? {signal: controller.signal} : {}),
      });
    })
    .then((res) => {
      if (!verifyRouteResponse(res, ROUTE_DOCUMENT_MEDIA_TYPES)) {
        return Promise.reject(
          new Error('lazy view response rejected (origin, type or media type)'),
        );
      }
      return res.ok
        ? readRouteDocument(res, fetchUrl)
        : Promise.reject(res.statusText);
    })
    .then(async (view) => {
      if (superseded()) return;
      const frag = parseInertFragment(view.html_content || '');
      const content =
        frag.querySelector(`#${AE.ID_ROOT}, .${AE.CLASS_SCREEN}`) ||
        frag.firstElementChild;
      // The old content stayed up while this loaded; it leaves now. The
      // view's own children are kept for an unload or a failed reload.
      if (!st.shown) st.placeholder = Array.from(el.childNodes);
      retireNestedLazyViews(el);
      el.replaceChildren(content || frag);
      st.shown = targetUrl;
      st.settled = '';
      st.pending = '';
      st.controller = null;
      await runRouteScripts(view);
      // A newer target arrived while the route script loaded: it swaps in
      // next, and initialises the view then.
      if (gen !== st.gen) return;
      el.setAttribute(AE.ATTR_LAZY_LOADED, 'true');
      st.settled = targetUrl;
      console.debug(`📦 [Aether LazyViews] Loaded view for: "${targetUrl}"`);
      reinitLazyView(el);
      settleSuspense(source);
    })
    .catch((err) => {
      // Aborted or replaced by a newer target, or the view went away: that
      // is not a load failure.
      if (superseded()) return;
      st.pending = '';
      st.controller = null;
      console.debug(
        `❌ [Aether LazyViews] Failed to load view for "${targetUrl}":`,
        err,
      );
      // Content shown for an earlier target is not this target's.
      clearShownContent(el, st);
      el.setAttribute(AE.ATTR_LAZY_LOADED, 'error');
      el.classList.add(AE.CLASS_LAZY_ERROR);
      settleSuspense(source);
      const boundaryEl = el.closest?.(
        `[${AE.ATTR_ERROR_BOUNDARY}], [data-${AE.ATTR_ERROR_BOUNDARY}]`,
      );
      const trigger = (
        boundaryEl as unknown as Record<string, unknown> | null
      )?.[AE.EXPANDO_TRIGGER_ERROR];
      if (typeof trigger === 'function') trigger.call(boundaryEl, err);
    });
}

/**
 * Loads the view's current target: at once for `loading="eager"`, otherwise
 * once it comes within a viewport of the screen (STATE_SEMANTICS.md "Lazy
 * view loading"). In a pending SUSPENSE's hidden content the view sits where
 * the content will, beside the FALLBACK, so the FALLBACK's position decides.
 */
function observeLazyView(el: HTMLElement, st: LazyViewState): void {
  if (el.getAttribute('loading') === 'eager') {
    const targetUrl = resolveLazyTarget(el.getAttribute(AE.ATTR_LAZY), st.root);
    if (targetUrl !== null) loadLazyView(el, st, targetUrl);
    return;
  }
  observeViewport(
    el,
    (entry, unobserve) => {
      if (!entry.isIntersecting) return;
      const targetUrl = resolveLazyTarget(
        el.getAttribute(AE.ATTR_LAZY),
        st.root,
      );
      if (targetUrl === null) return;
      unobserve();
      loadLazyView(el, st, targetUrl);
    },
    LAZY_LOAD_VIEWPORT_MARGIN,
  );
}

const nextFrame: (cb: () => void) => void = (cb) => {
  if (typeof requestAnimationFrame === 'function') {
    requestAnimationFrame(() => cb());
  } else {
    setTimeout(cb, 16);
  }
};

/** Applies the view's current `ae-lazy` (once per frame, however often it changed). */
function applyLazyTarget(el: HTMLElement, st: LazyViewState): void {
  st.queued = false;
  if (!el.isConnected) return;
  const targetUrl = resolveLazyTarget(el.getAttribute(AE.ATTR_LAZY), st.root);
  if (!el.hasAttribute(AE.ATTR_LAZY_LOADED)) {
    // Not in view yet (or unloaded): load the current target when it is.
    unobserveViewport(el);
    observeLazyView(el, st);
    return;
  }
  if (targetUrl === null) {
    // No route to show: unload, and wait for one.
    abortLazyLoad(st);
    clearShownContent(el, st);
    el.removeAttribute(AE.ATTR_LAZY_LOADED);
    el.classList.remove(AE.CLASS_LAZY_ERROR);
    observeLazyView(el, st);
    return;
  }
  if (st.pending && targetUrl === st.pending) return;
  if (st.settled && targetUrl === st.settled && st.shown === st.settled) {
    // Back to what is on screen before the other target arrived.
    if (st.pending) {
      abortLazyLoad(st);
      el.setAttribute(AE.ATTR_LAZY_LOADED, 'true');
    }
    return;
  }
  // Swapped in, its route scripts still loading: it settles by itself.
  if (targetUrl === st.shown && !st.pending && !st.settled) return;
  loadLazyView(el, st, targetUrl);
}

/** Reloads the view when its `ae-lazy` changes (a bound `src`). Once per view. */
function watchLazyTarget(el: HTMLElement, st: LazyViewState): void {
  if (st.observer || typeof MutationObserver === 'undefined') return;
  st.observer = new MutationObserver(() => {
    if (st.queued) return;
    st.queued = true;
    nextFrame(() => applyLazyTarget(el, st));
  });
  st.observer.observe(el, {
    attributes: true,
    attributeFilter: [AE.ATTR_LAZY as string],
  });
}

export function initLazyViews(ctx?: any): void {
  const root = (ctx && ctx.root) || document;
  const lazyEls: Element[] = Array.from(
    (root as HTMLElement | Document).querySelectorAll?.(
      `[${AE.ATTR_LAZY}]:not([${AE.ATTR_LAZY_LOADED}])`,
    ) || [],
  );
  if (
    (root as HTMLElement).matches?.(
      `[${AE.ATTR_LAZY}]:not([${AE.ATTR_LAZY_LOADED}])`,
    ) &&
    !lazyEls.includes(root as HTMLElement)
  ) {
    lazyEls.push(root as HTMLElement);
  }

  lazyEls.forEach((el) => {
    const htmlEl = el as HTMLElement;
    const st = lazyStateOf(htmlEl, root);
    // In a pending SUSPENSE's hidden content, its first load holds the
    // suspense's FALLBACK up from now on (README §7 rule 4d), even before it
    // comes into view and starts.
    suspendSuspense(htmlEl, suspenseSourceId(htmlEl, 'lv'));
    watchLazyTarget(htmlEl, st);
    observeLazyView(htmlEl, st);
  });

  const executeFn = ctx?.executeAction ?? (window as any).Aether?.executeAction;
  if (!ctx?.skipAppear) {
    const appearEls: Element[] = Array.from(
      (root as HTMLElement | Document).querySelectorAll?.(
        `[${AE.ATTR_APPEAR}]`,
      ) || [],
    ).filter((el) => !(el as any)[AE.EXPANDO_APPEAR]);
    if (
      (root as HTMLElement).matches?.(`[${AE.ATTR_APPEAR}]`) &&
      !(root as any)[AE.EXPANDO_APPEAR] &&
      !appearEls.includes(root as HTMLElement)
    ) {
      appearEls.push(root as HTMLElement);
    }

    // `onAppear` means mount (STATE_SEMANTICS.md §11), as on Android and iOS:
    // it runs once per element when the subtree is initialised, not when the
    // element scrolls into view (that is `onVisible`). The hydrate pass in
    // `aether.ts` marks the elements it already ran.
    appearEls.forEach((el) => {
      (el as any)[AE.EXPANDO_APPEAR] = true;
      const appearExpr = el.getAttribute(AE.ATTR_APPEAR);
      if (!appearExpr) return;
      if (executeFn) {
        executeFn(appearExpr, el);
      } else {
        (window as any).Aether?.dispatchAction?.(appearExpr, {
          eventType: 'appear',
        });
      }
    });
  }

  initVisibility(root, executeFn);
  initScrollViews(root, executeFn);
  // Completion tracking for the views' `ae-tx` nodes (the transitions chunk).
  (window as any).AetherPlugins?.transitions?.afterState?.(root);
}

// ---------------------------------------------------------------------------
// Visibility triggers (STATE_SEMANTICS.md §11): `onVisible`, `onHidden`,
// `onVisibilityChange`, `onDwellCancel`, from the element's `ae-visible` list.
// Mirrors `core/src/visibility.rs` and the Android / iOS trackers.
// ---------------------------------------------------------------------------

interface VisibleSpec {
  t: string;
  h: string;
  r: number;
  x?: number;
  d: number;
  w: number;
  /** `visibility_group` of an `onActive` / `onInactive` (§15). */
  g?: string;
}

interface VisibleEntry {
  spec: VisibleSpec;
  enter: number;
  exit: number;
  entered: boolean;
  dwell?: ReturnType<typeof setTimeout>;
}

const DIRECTION_INCREASE = 1;
const DIRECTION_DECREASE = 2;
const EXPANDO_VISIBLE = '__aeVisible';

function clamp01(v: unknown): number {
  const n = Number(v);
  return Number.isFinite(n) ? Math.min(Math.max(n, 0), 1) : 0;
}

/** +1 enters, -1 leaves, 0 nothing (`core/src/visibility.rs::crossing`). */
export function visibilityCrossing(
  entered: boolean,
  ratio: number,
  enter: number,
  exit: number,
): number {
  const r = clamp01(ratio);
  if (!entered) return (enter <= 0 ? r > 0 : r >= enter) ? 1 : 0;
  return (exit <= 0 ? r <= 0 : r < exit) ? -1 : 0;
}

/** `intersection_exit_ratio` defaulted to, and clamped to at most, the enter ratio. */
export function visibilityExitRatio(enter: number, exit?: number): number {
  const e = clamp01(enter);
  return Math.min(exit === undefined ? e : clamp01(exit), e);
}

const observers = new Map<string, IntersectionObserver>();

function observerFor(thresholds: number[]): IntersectionObserver | null {
  if (typeof IntersectionObserver === 'undefined') return null;
  const key = thresholds.join(',');
  let io = observers.get(key);
  if (!io) {
    io = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const update = (entry.target as any)[EXPANDO_VISIBLE] as
            | ((ratio: number) => void)
            | undefined;
          update?.(entry.isIntersecting ? entry.intersectionRatio : 0);
        }
      },
      {threshold: thresholds},
    );
    observers.set(key, io);
  }
  return io;
}

function initVisibility(
  root: HTMLElement | Document,
  executeFn:
    | ((expr: string, el?: Element, event?: unknown) => void)
    | undefined,
): void {
  if (!executeFn) return;
  const els: Element[] = Array.from(
    root.querySelectorAll?.(`[${AE.ATTR_VISIBLE}]`) || [],
  );
  if ((root as HTMLElement).matches?.(`[${AE.ATTR_VISIBLE}]`)) {
    els.push(root as HTMLElement);
  }
  for (const el of els) {
    if ((el as any)[EXPANDO_VISIBLE]) continue;
    let specs: VisibleSpec[];
    try {
      specs = JSON.parse(el.getAttribute(AE.ATTR_VISIBLE) || '[]');
    } catch {
      continue;
    }
    const groupSpecs = specs.filter(
      (sp) => sp.t === 'onActive' || sp.t === 'onInactive',
    );
    if (groupSpecs.length) joinGroup(el, groupSpecs, executeFn);
    const entries: VisibleEntry[] = specs
      .filter((sp) => sp.t !== 'onActive' && sp.t !== 'onInactive')
      .map((spec) => ({
        spec,
        enter: clamp01(spec.r),
        exit: visibilityExitRatio(spec.r, spec.x),
        entered: false,
      }));
    if (!entries.length) continue;
    let lastRatio = 0;
    const fire = (spec: VisibleSpec, increase: boolean, ratio: number) =>
      executeFn(spec.h, el, {
        type: spec.t,
        visibleRatio: ratio,
        direction: increase ? 'increase' : 'decrease',
      });
    const onCrossing = (e: VisibleEntry, increase: boolean, ratio: number) => {
      const s = e.spec;
      if (s.t === 'onVisible' || s.t === 'onHidden') {
        const dir =
          s.d ||
          (s.t === 'onVisible' ? DIRECTION_INCREASE : DIRECTION_DECREASE);
        if (!increase && e.dwell !== undefined) {
          clearTimeout(e.dwell);
          e.dwell = undefined;
        }
        if ((dir === DIRECTION_INCREASE) !== increase) return;
        if (increase && s.w > 0 && s.t === 'onVisible') {
          if (e.dwell !== undefined) clearTimeout(e.dwell);
          e.dwell = setTimeout(() => {
            e.dwell = undefined;
            if (e.entered) fire(s, true, lastRatio);
          }, s.w);
        } else {
          fire(s, increase, ratio);
        }
      } else if (s.t === 'onVisibilityChange') {
        fire(s, increase, ratio);
      } else if (s.t === 'onDwellCancel' && s.w > 0) {
        if (increase) {
          if (e.dwell !== undefined) clearTimeout(e.dwell);
          e.dwell = setTimeout(() => {
            e.dwell = undefined;
          }, s.w);
        } else if (e.dwell !== undefined) {
          clearTimeout(e.dwell);
          e.dwell = undefined;
          fire(s, false, ratio);
        }
      }
    };
    (el as any)[EXPANDO_VISIBLE] = (ratio: number) => {
      lastRatio = ratio;
      for (const e of entries) {
        const c = visibilityCrossing(e.entered, ratio, e.enter, e.exit);
        if (c === 1) {
          e.entered = true;
          onCrossing(e, true, ratio);
        } else if (c === -1) {
          e.entered = false;
          onCrossing(e, false, ratio);
        }
      }
    };
    const thresholds = new Set<number>([0, 1]);
    for (const e of entries) {
      thresholds.add(e.enter);
      thresholds.add(e.exit);
    }
    observerFor(Array.from(thresholds).sort((a, b) => a - b))?.observe(el);
  }
}

const lazyViewsPlugin = {
  name: 'lazy_views',
  init: (ctx: any) => {
    const w = window as any;
    if (w.Aether) {
      w.Aether.visibility = visibilityGroups;
      // Index scroll / auto-advance (STATE_SEMANTICS.md §13), the target of
      // an index `SCROLL_NODE`'s lowering.
      w.Aether.scrollToItem = scrollToItem;
    }
    if (!w.__ae_initializing) {
      initLazyViews(ctx);
    }
    if (!w.__ae_lazy_views_listener) {
      w.__ae_lazy_views_listener = true;
      window.addEventListener('aether:init-complete', (e: any) => {
        const target =
          e.detail?.target ?? document.getElementById(AE.ID_ROOT) ?? document;
        initLazyViews({
          root: target,
          skipAppear: true,
          executeAction:
            ctx?.executeAction ?? (window as any).Aether?.executeAction,
        });
      });
    }
  },
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.lazy_views = lazyViewsPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('lazy_views', lazyViewsPlugin);
  }
}

// ---------------------------------------------------------------------------
// Visibility groups (STATE_SEMANTICS.md §15): one active element per group,
// page-wide. Mirrors `core/src/visibility.rs` (`elect`). Candidates are
// measured at election time (once per animation frame after a scroll, resize
// or membership change), against the window clipped by overflow ancestors.
// ---------------------------------------------------------------------------

interface GroupCandidate {
  el: Element;
  group: string;
  enter: number;
  exit: number;
  specs: VisibleSpec[];
  executeFn: (expr: string, el?: Element, event?: unknown) => void;
  dwells: Array<ReturnType<typeof setTimeout>>;
  /** The screen the element was mounted in: gone too means a teardown. */
  screen: Element | null;
}

type GroupComparator = (
  a: {el: Element; rect: DOMRect},
  b: {el: Element; rect: DOMRect},
  occlusionTop: number,
) => boolean;

const groupCandidates = new Set<GroupCandidate>();
const activeByGroup = new Map<string, GroupCandidate>();
const disabledGroups = new Set<string>();
const groupComparators = new Map<string, GroupComparator>();
const occlusions = new Map<string, number>();
let electionQueued = false;
let groupListeners = false;

function occlusionTop(): number {
  let top = 0;
  occlusions.forEach((v) => (top = Math.max(top, v)));
  return top;
}

/**
 * The window rect clipped by every ancestor that clips its overflow (scroll
 * views, carousels), so a candidate scrolled out of a shelf is not visible.
 */
function clipRect(el: Element): {l: number; t: number; r: number; b: number} {
  const clip = {l: 0, t: 0, r: window.innerWidth, b: window.innerHeight};
  for (let p = el.parentElement; p; p = p.parentElement) {
    const cs = getComputedStyle(p);
    const clipsX = cs.overflowX !== 'visible';
    const clipsY = cs.overflowY !== 'visible';
    if (!clipsX && !clipsY) continue;
    const pr = p.getBoundingClientRect();
    if (clipsX) {
      clip.l = Math.max(clip.l, pr.left);
      clip.r = Math.min(clip.r, pr.right);
    }
    if (clipsY) {
      clip.t = Math.max(clip.t, pr.top);
      clip.b = Math.min(clip.b, pr.bottom);
    }
  }
  return clip;
}

function effective(el: Element, occ: number): {rect: DOMRect; ratio: number} {
  const box = el.getBoundingClientRect();
  const clip = clipRect(el);
  const left = Math.max(box.left, clip.l);
  const top = Math.max(box.top, occ, clip.t);
  const right = Math.min(box.right, clip.r);
  const bottom = Math.min(box.bottom, clip.b);
  const area = box.width * box.height;
  const visible = Math.max(0, right - left) * Math.max(0, bottom - top);
  const rect = new DOMRect(
    left,
    top,
    Math.max(0, right - left),
    Math.max(0, bottom - top),
  );
  if (area <= 0) return {rect, ratio: right >= left && bottom >= top ? 1 : 0};
  return {rect, ratio: Math.min(1, visible / area)};
}

function defaultMoreProminent(a: DOMRect, b: DOMRect): boolean {
  if (a.top !== b.top) return a.top < b.top;
  const rtl = document.documentElement.dir === 'rtl';
  return rtl ? a.right > b.right : a.left < b.left;
}

function fireGroup(c: GroupCandidate, trigger: string, ratio: number): void {
  for (const sp of c.specs) {
    if (sp.t !== trigger) continue;
    const event = {type: trigger, visibleRatio: ratio, group: c.group};
    if (trigger === 'onActive' && sp.w > 0) {
      c.dwells.push(setTimeout(() => c.executeFn(sp.h, c.el, event), sp.w));
    } else {
      c.executeFn(sp.h, c.el, event);
    }
  }
}

function deactivate(c: GroupCandidate, ratio: number): void {
  c.dwells.forEach((t) => clearTimeout(t));
  c.dwells = [];
  if (!disabledGroups.has(c.group)) fireGroup(c, 'onInactive', ratio);
}

function electGroups(): void {
  electionQueued = false;
  const occ = occlusionTop();
  for (const c of Array.from(groupCandidates)) {
    if (!c.el.isConnected) {
      groupCandidates.delete(c);
      if (activeByGroup.get(c.group) === c) {
        activeByGroup.delete(c.group);
        // A screen teardown (navigation) removes its members silently, as
        // Android and iOS do; a single element unmounting leaves (§15).
        if (c.screen && !c.screen.isConnected) {
          c.dwells.forEach((t) => clearTimeout(t));
        } else {
          deactivate(c, 0);
        }
      }
    }
  }
  const measured = new Map<GroupCandidate, {rect: DOMRect; ratio: number}>();
  groupCandidates.forEach((c) => measured.set(c, effective(c.el, occ)));
  const groups = new Set<string>();
  groupCandidates.forEach((c) => groups.add(c.group));
  activeByGroup.forEach((_, g) => groups.add(g));
  groups.forEach((group) => {
    const cmp = groupComparators.get(group);
    const more = (a: GroupCandidate, b: GroupCandidate) => {
      const ma = measured.get(a)!;
      const mb = measured.get(b)!;
      return cmp
        ? cmp({el: a.el, rect: ma.rect}, {el: b.el, rect: mb.rect}, occ)
        : defaultMoreProminent(ma.rect, mb.rect);
    };
    let best: GroupCandidate | undefined;
    groupCandidates.forEach((c) => {
      if (c.group !== group) return;
      const r = measured.get(c)!.ratio;
      if (!(c.enter <= 0 ? r > 0 : r >= c.enter)) return;
      if (!best || more(c, best)) best = c;
    });
    const cur = activeByGroup.get(group);
    if (cur && measured.has(cur)) {
      const r = measured.get(cur)!.ratio;
      const exits = cur.exit <= 0 ? r <= 0 : r < cur.exit;
      const shifts = !exits && !!best && best !== cur && more(best, cur);
      if (!exits && !shifts) return;
      activeByGroup.delete(group);
      deactivate(cur, r);
    }
    if (best) {
      activeByGroup.set(group, best);
      if (!disabledGroups.has(group)) {
        fireGroup(best, 'onActive', measured.get(best)!.ratio);
      }
    }
  });
}

function queueElection(): void {
  if (electionQueued) return;
  electionQueued = true;
  requestAnimationFrame(electGroups);
}

function joinGroup(
  el: Element,
  specs: VisibleSpec[],
  executeFn: (expr: string, el?: Element, event?: unknown) => void,
): void {
  const head = specs.find((sp) => sp.t === 'onActive') ?? specs[0];
  groupCandidates.add({
    el,
    group: head.g ?? '',
    enter: clamp01(head.r),
    exit: visibilityExitRatio(head.r, head.x),
    specs,
    executeFn,
    dwells: [],
    screen: el.closest(`.${AE.CLASS_SCREEN}, #${AE.ID_ROOT}`),
  });
  if (!groupListeners) {
    groupListeners = true;
    window.addEventListener('scroll', queueElection, {
      capture: true,
      passive: true,
    });
    window.addEventListener('resize', queueElection, {passive: true});
  }
  queueElection();
}

/** Host controls for visibility groups (§15), as `Aether.visibility`. */
export const visibilityGroups = {
  setOcclusion(edge: 'top', px: number, id: string): void {
    if (edge !== 'top') return;
    if (px <= 0) occlusions.delete(id);
    else occlusions.set(id, px);
    queueElection();
  },
  setGroupEnabled(group: string, enabled: boolean): void {
    if (enabled) {
      if (disabledGroups.delete(group)) {
        const cur = activeByGroup.get(group);
        if (cur)
          fireGroup(cur, 'onActive', effective(cur.el, occlusionTop()).ratio);
      }
    } else {
      disabledGroups.add(group);
    }
  },
  setComparator(group: string, cmp: GroupComparator | null): void {
    if (cmp) groupComparators.set(group, cmp);
    else groupComparators.delete(group);
    queueElection();
  },
  activeNode(group: string): Element | null {
    return activeByGroup.get(group)?.el ?? null;
  },
};
