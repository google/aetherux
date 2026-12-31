import {applyAttrSpec, seedAppliedClasses} from './attr_spec';
import {
  AE,
  assignState,
  gateStateKey,
  isForbiddenStateKey,
  stripStatePrefix,
} from './constants';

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

declare const IS_DEV: boolean, ALL_ROUTES_TRUSTED: boolean;

/**
 * An untrusted route's script handler as its route script names it: the id
 * of a function the sandbox frame loaded from the route's sandbox script.
 */
interface SandboxMarker {
  sandbox: string;
}

function isSandboxMarker(v: any): v is SandboxMarker {
  return !!v && typeof v === 'object' && typeof v.sandbox === 'string';
}

(function (window: Window & typeof globalThis, document: Document) {
  'use strict';
  if ((window as any)[AE.EXPANDO_INITIALIZED]) {
    return;
  }
  (window as any)[AE.EXPANDO_INITIALIZED] = true;

  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.registerPlugin = (name: string, instance: any) => {
    (win.AetherPlugins ??= {})[name] = instance;
  };
  console.debug('⚡ [Aether Engine] Micro-runtime engine active');

  const liveState: Record<string, any> = {};
  /** A slot the hydration pass found: a text node or an element attribute bound to a state key. */
  interface SlotBinding {
    id: string;
    node: Node;
    prop: 'text' | 'attr';
    spec?: string;
    expr?: string;
    staticKeys?: Set<string>;
    dynKeys?: Set<string>;
  }
  const slotRegistry: Map<string, SlotBinding[]> =
    win.Aether._slotRegistry ?? new Map<string, SlotBinding[]>();

  win.Aether._liveState = liveState;
  win.Aether._slotRegistry = slotRegistry;

  /**
   * Bindings whose value only a plugin can apply (a rich text slot, a
   * handler-only `ae-attr` spec) that changed before that plugin's lazy chunk
   * arrived, with their latest value: `hydrateLatePlugin` replays them.
   */
  const deferredBindings = new Map<SlotBinding, unknown>();

  const MICRO_BATCH_TOKEN = Symbol();
  const gateKey = (rawKey: string, opts?: any): string | null =>
    gateStateKey(rawKey, isCurrentRouteTrusted(), opts, MICRO_BATCH_TOKEN);

  const microStateProxy: Record<string, any> = new Proxy(liveState, {
    get(target, prop: string | symbol) {
      if (typeof prop === 'symbol') return (target as any)[prop];
      const propStr = String(prop), cleanKey = stripStatePrefix(propStr);
      const readK = (typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) ? cleanKey : (!isCurrentRouteTrusted() && gateKey(cleanKey)) || cleanKey;
      const val = target[readK] !== undefined ? target[readK] : (typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) || readK === cleanKey ? target[propStr] : undefined;
      return cleanKey === 'sys' && val && typeof val === 'object' ? (isCurrentRouteTrusted() ? val : {...val}) : val;
    },
    set(target, prop: string | symbol, value: any, receiver: any) {
      if (typeof prop === 'symbol') {
        (target as any)[prop] = value;
        return true;
      }
      if (receiver && receiver !== microStateProxy && receiver !== stateProxy) {
        defineOwn(receiver, String(prop), value);
        return true;
      }
      const cleanKey = gateKey(String(prop));
      if (cleanKey) {
        target[cleanKey] = value;
        applyStateUpdateImmediate({[cleanKey]: value});
      }
      return true;
    },
    deleteProperty(target, prop: string | symbol) {
      if (typeof prop === 'symbol') {
        delete (target as any)[prop];
        return true;
      }
      const cleanKey = gateKey(String(prop));
      if (cleanKey) {
        applyStateUpdateImmediate({[cleanKey]: undefined});
        delete target[cleanKey];
      }
      return true;
    },
  });

  const stateProxy =
    typeof win.Aether.createStateProxy === 'function'
      ? win.Aether.createStateProxy(liveState)
      : microStateProxy;

  Object.defineProperty(win.Aether, 'state', {
    get: () =>
      typeof win.Aether.createStateProxy === 'function' &&
      (!win.Aether._stateProxy || win.Aether._stateProxy === microStateProxy)
        ? (win.Aether._stateProxy = win.Aether.createStateProxy(liveState))
        : (win.Aether._stateProxy ?? stateProxy),
    set: (v: Record<string, any>) => {
      if (v && typeof v === 'object') {
        Object.assign(win.Aether.state, v);
      }
    },
    configurable: true,
    enumerable: true,
  });

  // Protected system namespace hydrated from __AE_SYSTEM__. The reactive
  // `sys.theme` / `sys.contrast` / `sys.os` keys are the `system` plugin's.
  const sysEl = document.getElementById(AE.ID_SYSTEM);
  let sysInit: Record<string, any> = {};
  if (sysEl?.textContent) {
    try {
      sysInit = JSON.parse(sysEl.textContent) || {};
    } catch (_) {}
  }
  const initialPrefetch = /^(?:hover|viewport|none)$/.test(sysInit.prefetch)
    ? sysInit.prefetch
    : 'hover';
  const initialLocale = sysInit.locale || 'en';
  win.Aether.sys = {
    platform: sysInit.platform || 'Web',
    fontScale: parseFloat(sysInit.scale || sysInit.font_scale) || 1.0,
    prefetch: initialPrefetch,
    locale: initialLocale,
    dir: sysInit.dir || 'ltr',
    ...(sysInit.theme
      ? {theme: sysInit.theme, colorScheme: sysInit.theme}
      : {}),
    ...(sysInit.os ? {os: sysInit.os} : {}),
    ...(sysInit.locale_prefix ? {localePrefix: sysInit.locale_prefix} : {}),
    // `sys.base_path` / `sys.url_style` (aether_common::route_url): where the
    // app's routes and assets live, and how the address bar shows a route.
    // Undefined when absent; readers check the type (plugins/common.ts).
    basePath: sysInit.base_path,
    urlStyle: sysInit.url_style,
    deviceLocale:
      (typeof navigator !== 'undefined' && navigator.language) || initialLocale,
    ...(sysInit.messages && typeof sysInit.messages === 'object'
      ? {messages: (win.Aether._messages = sysInit.messages)}
      : {}),
  };
  win.Aether.allowedRpc = sysInit.allowed_rpc || sysInit.allowed_rpcs || [];
  liveState['sys.prefetch'] = initialPrefetch;
  liveState.sys = {prefetch: initialPrefetch};

  // `Aether.read` / `Aether.write`: a state key's value, a function of the
  // previous one, written through the state. The storage plugin routes
  // `storage.*` / `session.*` keys to its stores.
  const readKey = (rawKey: string): any => {
    const raw = String(rawKey);
    const key = (typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) ? raw : (!isCurrentRouteTrusted() && gateKey(raw)) || stripStatePrefix(raw);
    const value = liveState[key];
    if (value === undefined && key.startsWith('sys.'))
      return win.Aether.sys?.[key.slice('sys.'.length)];
    return value;
  };
  const writeKey = (rawKey: string, value: any): any => {
    const raw = String(rawKey);
    const key = win.AetherPlugins?.state?.gatedStateKey?.(raw) ?? gateKey(raw);
    if (!key) return undefined;
    const next =
      typeof value === 'function' ? value(win.Aether.read(key)) : value;
    win.Aether.state[key] = next;
    if (key.startsWith('sys.') && win.Aether.sys)
      win.Aether.sys[key.slice(4)] = next;
    return next;
  };
  win.Aether.read = readKey;
  win.Aether.write = writeKey;
  win.Aether.ref = (id: string) => {
    const target = String(id);
    const quoted = target.replace(/["\\]/g, '\\$&');
    return {
      get current(): HTMLElement | null {
        return (
          document.getElementById(target) ||
          document.querySelector(
            `[ref="${quoted}"],[${AE.ATTR_REF}="${quoted}"]`,
          )
        );
      },
    };
  };

  const existingPlugins = win.AetherPlugins ?? {};
  const pluginsTarget: Record<string, any> = {};
  const initializedPlugins = new Set<string>();

  // ── Plugin bus ──────────────────────────────────────────────────────
  type ClaimFn = (c: Comment, parts: string[]) => Node | void;
  type PluginObj = Record<string, unknown> & {claims?: Record<string, ClaimFn>};
  type PluginEntry = [string, PluginObj];

  // Calls `hook` on each plugin that has it, in order, isolating failures;
  // returns the non-empty results.
  function runHooks(
    plugins: PluginEntry[],
    hook: string,
    ...args: unknown[]
  ): Array<Record<string, unknown>> {
    const out: Array<Record<string, unknown>> = [];
    for (const [name, p] of plugins) {
      const fn = p?.[hook];
      if (typeof fn !== 'function') continue;
      try {
        const r = (
          fn as (...a: unknown[]) => Record<string, unknown> | void
        ).apply(p, args);
        if (r) out.push(r);
      } catch (err) {
        console.debug(
          '❌ [Aether Engine] Plugin hook failed:',
          name,
          hook,
          err,
        );
      }
    }
    return out;
  }

  // The comment tags a plugin claims (`claims: {'ae-r': fn}`), as a Map so
  // that a tag can never resolve to an Object.prototype member.
  const claimsOf = (plugins: PluginEntry[]) => {
    const m = new Map<string, ClaimFn>();
    for (const [, p] of plugins) {
      for (const [tag, fn] of Object.entries(p?.claims ?? {})) {
        if (!m.has(tag)) m.set(tag, fn); // the first plugin in order wins
      }
    }
    return m;
  };

  // Hands a comment to the plugin that claimed its tag. A claim may return
  // the node its construct ends at (a list's closing comment), for the walk
  // to resume after: everything in between is the plugin's.
  function claimComment(
    claims: Map<string, ClaimFn>,
    c: Comment,
    parts: string[],
    walker: TreeWalker,
  ): void {
    const end = claims.get(parts[0])?.(c, parts);
    if (end) walker.currentNode = end;
  }

  function walkComments(
    root: Node,
    visit: (c: Comment, parts: string[], walker: TreeWalker) => void,
  ): void {
    const walker = document.createTreeWalker(
      root,
      NodeFilter.SHOW_COMMENT,
      null,
    );
    let c: Comment | null;
    while ((c = walker.nextNode() as Comment | null))
      visit(c, c.data.trim().split(':'), walker);
  }

  const pluginContext = (root: Node) => ({
    root,
    evalExpr,
    updateTextNode,
    executeAction,
    get state() { return win.Aether.state; },
    // `Aether.fetch` when a server plugin installed it (fetch.ts).
    fetch: (input: RequestInfo | URL, init?: RequestInit) =>
      (win.Aether?.fetch ?? fetch)(input, init),
  });

  // First pass only: `init(ctx)`, once per plugin. Returns whether it ran.
  function initPlugin(
    name: string,
    plugin: PluginObj,
    rootNode: Node = document.body,
  ): boolean {
    if (!win.Aether?.ready || initializedPlugins.has(name)) return false;
    initializedPlugins.add(name);
    runHooks([[name, plugin]], 'init', pluginContext(rootNode));
    return true;
  }

  // A plugin that registers after boot (a lazy chunk) hydrates the current
  // page once, on arrival, with every hook the boot pass would have run, then
  // gets the bindings no registered plugin could apply before it arrived.
  function hydrateLatePlugin(name: string, plugin: PluginObj): void {
    const root = document.body;
    const one: PluginEntry[] = [[name, plugin]];
    const claims = claimsOf(one);
    if (claims.size)
      walkComments(root, (c, parts, walker) =>
        claimComment(claims, c, parts, walker),
      );
    for (const d of runHooks(one, 'seedState', root))
      applyStateUpdateImmediate(d, {allowSys: true});
    runHooks(one, 'hydrate', root, pluginContext(root));
    runHooks(one, 'afterState', root);
    runHooks(one, 'afterHydrate', root);
    const pending = Array.from(deferredBindings);
    deferredBindings.clear();
    for (const [b, v] of pending) applyBinding(b, b.node, v);
  }

  // Calls `hook` on every registered plugin until one returns true: the
  // plugin that owns the node (e.g. a text slot it renders).
  const pluginClaims = (hook: string, ...args: unknown[]): boolean =>
    Object.values(pluginsTarget).some(
      (p) => typeof p?.[hook] === 'function' && p[hook](...args),
    );
  // Runs `hook` (`beforeUpdate` / `afterUpdate`) on every plugin, around each
  // state update the kernel or the state plugin applies.
  const updateHook = (hook: string) => {
    for (const k in pluginsTarget) pluginsTarget[k]?.[hook]?.();
  };

  function initAllPlugins(plugins: PluginEntry[], rootNode: Node) {
    for (const [name, plugin] of plugins) initPlugin(name, plugin, rootNode);
    if (win.__ae_has_bootstrapped) return;
    const stylesLink = document.getElementById(AE.ID_STYLES);
    if (stylesLink instanceof HTMLLinkElement && stylesLink.rel === 'preload') {
      stylesLink.rel = 'stylesheet';
      stylesLink.removeAttribute('as');
    }
    document
      .querySelectorAll<HTMLLinkElement>('link[rel="modulepreload"]')
      .forEach((link) => {
        const href = link.getAttribute('href');
        if (href?.includes('/plugins/')) {
          import(/* webpackIgnore: true */ href).catch((err) => {
            console.debug(
              '⚠️ [Aether Engine] Failed to load preloaded plugin module:',
              href,
              err,
            );
          });
        }
      });
  }

  win.AetherPlugins = new Proxy(pluginsTarget, {
    set(target, prop, value) {
      const name = String(prop);
      target[name] = value;
      if (initPlugin(name, value) && !win.__ae_initializing)
        hydrateLatePlugin(name, value);
      return true;
    },
    get(target, prop) {
      return target[String(prop)];
    },
  });

  for (const [k, v] of Object.entries(existingPlugins)) {
    win.AetherPlugins[k] = v;
  }

  /** The element a rich-text (`<Trans components>` or bound `styled_runs`) slot renders into. */
  function richHost(node: Node): HTMLElement | null {
    const el = (
      node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement
    ) as HTMLElement | null;
    return el?.hasAttribute?.(AE.ATTR_RICH) || el?.hasAttribute?.(AE.ATTR_RUNS)
      ? el
      : null;
  }

  function updateTextNode(el: Node, val: any): void {
    const strVal = String(val ?? '');
    const t =
      el.nodeType === Node.TEXT_NODE
        ? (el as Text)
        : (Array.from(el.childNodes).find(
            (n) => n.nodeType === Node.TEXT_NODE,
          ) as Text | undefined);
    if (t) {
      if (t.data !== strVal) t.data = strVal;
    } else if (el.nodeType === Node.ELEMENT_NODE) {
      el.appendChild(document.createTextNode(strVal));
    }
  }

  function pruneSlotRegistry(): void {
    for (const [key, items] of slotRegistry) {
      const active = (Array.isArray(items) ? items : [items]).filter(
        (b) => b.node?.isConnected,
      );
      if (active.length) slotRegistry.set(key, active);
      else slotRegistry.delete(key);
    }
  }

  function addSlot(key: string, b: SlotBinding, isDynamic = false): void {
    let list = slotRegistry.get(key);
    if (!list) slotRegistry.set(key, (list = []));
    let slot = list.find(
      (x) => x.node === b.node && x.prop === b.prop && x.spec === b.spec,
    );
    if (!slot) {
      slot = b;
      list.push(slot);
    }
    if (!isDynamic) {
      (slot.staticKeys ??= new Set()).add(key);
    }
  }

  function init(
    root: Node = document.body,
    initialDataState?: Record<string, any>,
    renderMs?: number,
    isInitialLoad?: boolean,
  ): void {
    const initStart = performance.now();
    const isColdBoot =
      isInitialLoad !== undefined
        ? isInitialLoad
        : !Boolean(win.__ae_has_bootstrapped);
    const renderDurationMs = renderMs ?? win.__ae_render_ms ?? 0;
    win.__ae_render_ms = 0;
    win.__ae_initializing = true;

    pruneSlotRegistry();
    const seeded: Record<string, unknown> = {};
    const plugins: PluginEntry[] = Object.entries(pluginsTarget);
    const claims = claimsOf(plugins);
    try {
      // One pass over the comments: the kernel binds `ae-s` / `ae-attr`
      // itself and hands every other tag to the plugin that claimed it.
      walkComments(root, (commentNode, parts, walker) => {
        const tag = parts[0];

        if (tag === AE.ATTR_S && parts.length >= 3) {
          const id = parts[1];
          const key = parts.slice(2).join(':');
          let node = commentNode.nextSibling;
          const richEl = richHost(commentNode);
          if (richEl) {
            node = richEl;
          } else if (!node || node.nodeType !== Node.TEXT_NODE) {
            node = document.createTextNode('');
            commentNode.parentNode?.insertBefore(node, commentNode.nextSibling);
          }
          const targetEl =
            richEl ??
            (node.parentElement || (commentNode.parentNode as Element | null));
          if (!targetEl?.closest?.(`[${AE.ATTR_ITEM}]`)) {
            const slot: SlotBinding = {
              id,
              node,
              prop: 'text',
              expr: targetEl?.getAttribute?.(AE.ATTR_EXPR) || undefined,
            };
            addSlot(key, slot);
          }
        } else if (tag === AE.ATTR_ATTR && parts.length >= 4) {
          const [, id, key, spec, rawExpr, seed] = parts;
          const parent = commentNode.parentNode as Element | null;
          const el =
            parent?.tagName === 'CANVAS'
              ? parent
              : (id ? document.getElementById(id) : null) ||
                commentNode.nextElementSibling ||
                commentNode.parentElement;
          if (el && !el.closest?.(`[${AE.ATTR_ITEM}]`)) {
            if (spec === AE.SPEC_CLASS) seedAppliedClasses(el, seed || '');
            addSlot(key, {
              id,
              node: el,
              prop: 'attr',
              spec,
              expr: rawExpr || undefined,
            });
          }
        } else {
          claimComment(claims, commentNode, parts, walker);
        }
      });

      const stateEl =
        (root !== document.body &&
          (root as ParentNode).querySelector?.(AE.SEL_STATE)) ||
        document.getElementById(AE.ID_STATE);
      let initialState: unknown = initialDataState ?? stateEl?.textContent;
      if (typeof initialState === 'string') {
        try {
          initialState = JSON.parse(initialState);
        } catch (e) {
          console.debug('❌ [Aether Engine] Dynamic state parse failed:', e);
        }
      }
      if (initialState && typeof initialState === 'object') {
        assignState(
          liveState,
          initialState as Record<string, unknown>,
          true,
          isCurrentRouteTrusted(),
        );
        win[AE.ID_STATE] = liveState;
      }

      // Plugins seed state the page did not carry (the storage plugin's
      // persisted `storage.*` / `session.*` values), in order.
      for (const d of runHooks(plugins, 'seedState', root)) {
        assignState(liveState, d);
        Object.assign(seeded, d);
      }

      initAllPlugins(plugins, root);
      runHooks(plugins, 'hydrate', root, pluginContext(root));
    } finally {
      win.__ae_initializing = false;

      preEvaluateComputedKeyBindings();
      runDerive();

      if (!isColdBoot) {
        applyStateUpdateImmediate(liveState, {allowExperiments: true});
      }
      if (Object.keys(seeded).length) {
        applyStateUpdateImmediate(seeded, {allowSys: true});
      }
      // Plugins that finish what the state just applied (a transition's
      // completion tracking, a rich text the server left partial) run before
      // any `onAppear` action can change it again.
      runHooks(plugins, 'afterState', root);
      win.__ae_has_bootstrapped = true;

      const appearList = (root as Element).hasAttribute?.(AE.ATTR_APPEAR)
        ? [root as HTMLElement]
        : [];
      const walkAppear = (n: ParentNode) => {
        let skip = false;
        for (let c = n.firstElementChild; c; c = c.nextElementSibling) {
          if (c.hasAttribute(AE.ATTR_APPEAR)) appearList.push(c as HTMLElement);
          if (c.tagName === 'TEMPLATE') {
            skip = !(c as HTMLTemplateElement).content.querySelector(
              `[${AE.ATTR_APPEAR}],template`,
            );
          } else if (!skip || !win.Aether._itemRow?.(c)) walkAppear(c);
        }
      };
      walkAppear(root as ParentNode);
      for (const el of appearList) {
        const r = el as unknown as Record<string, unknown>;
        const expr = !r[AE.EXPANDO_APPEAR] && el.getAttribute(AE.ATTR_APPEAR);
        r[AE.EXPANDO_APPEAR] = true;
        if (expr) executeAction(expr, el);
      }
      runHooks(plugins, 'afterHydrate', root);
    }

    window.dispatchEvent(
      new CustomEvent('aether:init-complete', {
        detail: {
          route: getCurrentRoute(),
          renderDurationMs,
          activationDurationMs: performance.now() - initStart,
          success: true,
          target: root,
        },
      }),
    );
  }

  function resolvePropertyPath(obj: any, path: string): any {
    if (obj == null || !path) return undefined;
    if (path in obj) return obj[path];
    let curr = obj;
    for (const part of path.split('.')) {
      if (curr == null) return undefined;
      curr = curr[part];
    }
    return curr;
  }

  // The shape of every manifest id the compiler mints: `e_` expressions,
  // `a_` Commands handlers, `s_` script handlers (6-char Base62).
  const HANDLER_ID = /^[eas]_[0-9a-zA-Z]{6}$/;

  // Defines `key` as an own property of `obj`. Props objects inherit from the
  // state Proxy, so a plain `obj[key] = v` would run the Proxy's `set` trap:
  // writing `item` / `index` / `$event` into global state and dispatching a
  // full state update for every binding evaluated inside a repeater row.
  function defineOwn(
    obj: Record<string, unknown>,
    key: string,
    value: unknown,
  ): void {
    Object.defineProperty(obj, key, {
      value,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  }

  /** `clientX` / `clientY` relative to the element's box, or undefined. */
  function relativeCoord(
    client: unknown,
    element: Node | undefined,
    edge: 'left' | 'top',
  ): number | undefined {
    if (typeof client !== 'number') return undefined;
    const el = element as Element | undefined;
    if (!el || typeof el.getBoundingClientRect !== 'function') return client;
    return client - el.getBoundingClientRect()[edge];
  }

  /** Reports a manifest entry that threw, as the development `__ae_expr_err`
   * wrapper the SSR compiler emits does. */
  let exprErr = false;
  function reportExprError(expr: string, err: unknown): void {
    exprErr = true;
    const e = err as {name?: unknown; message?: unknown} | null | undefined;
    console.error(
      `[Aether Expressions] ${e?.name ? String(e.name) : 'Error'} in ${expr}: ${
        e?.message ? String(e.message) : String(err)
      }`,
    );
  }

  function evalExpr(
    expr: string,
    stateCtx?: Record<string, any>,
    element?: Node,
    propsOverride?: Record<string, any>,
    event?: Event,
  ): any {
    const rawEntry = win[AE.EXPANDO_EXPR_MANIFEST]?.[expr];
    const manifestFn =
      typeof rawEntry === 'function' ? rawEntry : rawEntry?.fn || rawEntry;
    const activeProxy = win.Aether?.state || stateProxy || {};
    const stateObj =
      !stateCtx || stateCtx === liveState || stateCtx === stateProxy
        ? activeProxy
        : stateCtx;

    let propsObj: Record<string, unknown> = stateObj;
    if (propsOverride) {
      if (Object.getPrototypeOf(propsOverride) === stateObj) {
        // Already layered over the state (range_patching builds one such
        // object per repeater row and shares it across the row's bindings).
        propsObj = propsOverride;
      } else {
        propsObj = Object.create(stateObj);
        for (const k of Object.keys(propsOverride))
          defineOwn(propsObj, k, propsOverride[k]);
      }
    }

    if (!propsOverride && element) {
      // The loop variables of the list row `element` is in (range_patching).
      const scope = win.Aether._itemScope?.(element, stateObj);
      if (scope) propsObj = scope;
    }

    if (event && typeof event === 'object') {
      const evtRec = event as unknown as Record<string, unknown>;
      const target = (evtRec.target || evtRec.currentTarget || element) as
        | Record<string, unknown>
        | undefined;
      const targetEl = target as unknown as Element | undefined;
      const titleAttr =
        typeof targetEl?.getAttribute === 'function'
          ? targetEl.getAttribute('title')
          : undefined;
      // A DOM `MouseEvent`'s own `x` / `y` alias `clientX` / `clientY`.
      const isDomEvent = typeof evtRec.preventDefault === 'function';
      const normalizedEvent: Record<string, unknown> = {
        value: target?.value ?? evtRec.value,
        checked: target?.checked ?? evtRec.checked,
        title:
          target?.title ||
          titleAttr ||
          evtRec.title ||
          target?.validationMessage,
        validationMessage:
          target?.validationMessage ?? evtRec.validationMessage,
        key: evtRec.key,
        code: evtRec.code,
        altKey: Boolean(evtRec.altKey),
        ctrlKey: Boolean(evtRec.ctrlKey),
        shiftKey: Boolean(evtRec.shiftKey),
        metaKey: Boolean(evtRec.metaKey),
        clientX: evtRec.clientX ?? evtRec.x,
        clientY: evtRec.clientY ?? evtRec.y,
        // STATE_SEMANTICS.md §10: `x` / `y` are relative to the node, as on
        // Android and iOS (a synthetic payload's own `x` / `y` win).
        x: isDomEvent
          ? relativeCoord(evtRec.clientX, element, 'left')
          : evtRec.x,
        y: isDomEvent
          ? relativeCoord(evtRec.clientY, element, 'top')
          : evtRec.y,
        name: target?.name ?? evtRec.name,
        index:
          evtRec.index ??
          (target?.selectedIndex !== undefined
            ? target.selectedIndex
            : undefined),
        target,
        raw: event,
      };
      // A synthetic payload (a native view package's `dispatch`; the scroll,
      // visibility and visibility-group payloads, §10) may carry fields
      // beyond the standard ones, e.g. `scrollY` or `message`; Android and
      // iOS pass every field through, so the web does too. DOM events don't.
      if (!isDomEvent) {
        for (const [k, v] of Object.entries(evtRec)) {
          if (
            normalizedEvent[k] !== undefined ||
            k === 'type' ||
            k === '__proto__'
          ) {
            continue;
          }
          try {
            const s = JSON.stringify(v);
            if (s !== undefined) {
              normalizedEvent[k] = JSON.parse(s, (p, x) =>
                p === '__proto__' ? undefined : x,
              );
            }
          } catch {}
        }
      }
      // `$event` is transient (§10): it is bound for this evaluation only and
      // never written into state, where a later binding could read a stale one.
      if (win.Aether) {
        win.Aether.$event = normalizedEvent;
      }
      if (propsObj === stateObj) {
        propsObj = Object.create(stateObj);
      }
      defineOwn(propsObj, '$event', normalizedEvent);
    }

    if (isSandboxMarker(manifestFn)) {
      const run = win.AetherPlugins?.sandbox?.runSandboxed;
      if (typeof run !== 'function') {
        throw new Error(
          `[Aether Security] ${expr} must run in the sandbox, but the sandbox runtime is not loaded; it was not run.`,
        );
      }
      return run(expr, manifestFn, element, event, propsObj);
    }

    if (typeof manifestFn === 'string') {
      console.debug('[Aether Security] Program text is not executable:', expr);
      return undefined;
    }

    if (typeof manifestFn === 'function') {
      if (expr.startsWith('s_') && !isCurrentRouteTrusted()) {
        throw new Error(
          `[Aether Security] Script handler ${expr} is callable on an untrusted route; refusing to run it in the page`,
        );
      }
      // A failing expression renders as '' and is reported, never thrown into
      // the binding or handler that evaluated it. A development manifest
      // also guards each entry itself (`__ae_expr_err`, for a per-expression
      // DevTools frame); a production manifest's compact entries rely on this
      // single guard, which also covers an async entry's rejection.
      let result: unknown;
      try {
        result = manifestFn.call(
          element || win,
          stateObj,
          propsObj,
          win.Aether,
          event,
        );
      } catch (err) {
        reportExprError(expr, err);
        return '';
      }
      // An async entry's promise. Duck-typed rather than `instanceof
      // Promise`, which is false for a promise from another realm (a frame).
      const pending = result as Promise<unknown> | null | undefined;
      if (
        pending &&
        typeof pending.then === 'function' &&
        typeof pending.catch === 'function'
      ) {
        return pending.catch((err: unknown) => {
          reportExprError(expr, err);
          return '';
        });
      }
      return result;
    }

    const helperFn = win.Aether?.helpers?.[expr];
    if (typeof helperFn === 'function') {
      return helperFn;
    }

    return (
      resolvePropertyPath(propsObj, expr) ?? resolvePropertyPath(stateObj, expr)
    );
  }

  let activeReadSet: Set<string> | null = null;
  win.Aether._trackStateRead = (rawKey: string) => {
    if (!activeReadSet || !rawKey) return;
    const clean = stripStatePrefix(String(rawKey));
    if (clean && !isForbiddenStateKey(clean)) {
      activeReadSet.add(clean);
    }
  };

  function evalSlotExpr(b: SlotBinding, node: Node): unknown {
    const readSet = new Set<string>();
    const prev = activeReadSet;
    activeReadSet = readSet;
    try {
      return evalExpr(b.expr!, liveState, node);
    } finally {
      activeReadSet = prev;
      if (readSet.size > 0 || (b.dynKeys && b.dynKeys.size > 0)) {
        if (b.dynKeys) {
          for (const oldKey of b.dynKeys) {
            if (!readSet.has(oldKey) && !b.staticKeys?.has(oldKey)) {
              const list = slotRegistry.get(oldKey);
              if (list) {
                const next = list.filter((x) => x !== b);
                if (next.length) slotRegistry.set(oldKey, next);
                else slotRegistry.delete(oldKey);
              }
            }
          }
        }
        for (const newKey of readSet) {
          addSlot(newKey, b, true);
        }
        b.dynKeys = readSet;
      }
    }
  }

  // Whether a manifest function calls the `stateValue` helper, which reports
  // its computed key through `_trackStateRead` (expr.rs). Cached per function.
  const computedKeyReaders = new WeakMap<object, boolean>();
  function readsComputedStateKey(fn: object): boolean {
    let reads = computedKeyReaders.get(fn);
    if (reads === undefined) {
      reads = String(fn).includes('_trackStateRead');
      computedKeyReaders.set(fn, reads);
    }
    return reads;
  }

  /**
   * A `stateValue(<computed>)` binding learns which key it reads only by
   * evaluating. SSR rendered it, so nothing would evaluate it before one of its
   * static inputs changes (a warm boot re-applies only keys present in live
   * state); evaluate those few bindings once at init. One that throws is
   * skipped, never aborting init.
   */
  function preEvaluateComputedKeyBindings(): void {
    const seen = new Set<SlotBinding>();
    for (const list of Array.from(slotRegistry.values())) {
      for (const b of list) {
        if (!b.expr || seen.has(b)) continue;
        seen.add(b);
        const rawEntry = win[AE.EXPANDO_EXPR_MANIFEST]?.[b.expr];
        const fn = typeof rawEntry === 'function' ? rawEntry : rawEntry?.fn;
        if (typeof fn !== 'function' || !readsComputedStateKey(fn)) continue;
        try {
          evalSlotExpr(b, b.node);
        } catch (e) {
          console.debug(
            '[Aether Engine] stateValue dependency pre-evaluation failed',
            b.expr,
            e,
          );
        }
      }
    }
  }

  let isApplyingUpdates = false;
  let microBatchDepth = 0;
  let microBatchedDelta: Record<string, unknown> = {};

  win.Aether.beginBatch = () => {
    if (win.AetherPlugins?.state?.beginBatch) {
      win.AetherPlugins.state.beginBatch();
    } else {
      microBatchDepth++;
    }
  };
  win.Aether.commitBatch = () => {
    if (win.AetherPlugins?.state?.commitBatch) {
      win.AetherPlugins.state.commitBatch();
    } else if (microBatchDepth > 0 && --microBatchDepth === 0) {
      const pending = microBatchedDelta;
      microBatchedDelta = {};
      if (Object.keys(pending).length > 0)
        applyStateUpdateImmediate(pending, {_bt: MICRO_BATCH_TOKEN});
    }
  };

  type Watcher = (value: unknown, key: string) => void;
  const watchers = new Map<string, Set<Watcher>>();
  const callWatchers = (
    set: Set<Watcher> | undefined,
    value: unknown,
    key: string,
  ) =>
    set?.forEach((cb) => {
      try {
        cb(value, key);
      } catch (err) {
        setTimeout(() => {
          throw err;
        });
      }
    });
  /**
   * Runs the screen's `__ae_derive` -- the derived state (`__ae_derived_*`)
   * the compiler hoists out of expressions CEL cannot express -- unless a
   * run is already in progress. Given `stateDelta`, only when it changes a
   * key other than a derived one, so the writes `__ae_derive` makes do not
   * re-trigger it. The kernel and the state plugin (`_runDerive`) share it.
   * A throwing derivation is logged and leaves the last derived values.
   */
  function runDerive(stateDelta?: Record<string, unknown>): void {
    if (win.__ae_deriving) return;
    if (typeof win.Aether?.helpers?.__ae_derive !== 'function') return;
    if (
      stateDelta &&
      !Object.keys(stateDelta).some(
        (k) => !stripStatePrefix(k).startsWith('__ae_derived_'),
      )
    ) {
      return;
    }
    win.__ae_deriving = true;
    try {
      win.Aether.helpers.__ae_derive();
    } catch (err) {
      console.debug('❌ [Aether Engine] Derived state failed:', err);
    } finally {
      win.__ae_deriving = false;
    }
  }
  function notifyWatchers(stateDelta: Record<string, unknown>): void {
    if (!watchers.size) return;
    for (const [rawKey, value] of Object.entries(stateDelta)) {
      if (isForbiddenStateKey(rawKey)) continue;
      const key = stripStatePrefix(rawKey);
      callWatchers(watchers.get(key), value, key);
      callWatchers(watchers.get('*'), value, key);
    }
  }
  function watch(rawKey: string, cb: Watcher): () => void {
    const key = String(rawKey);
    let set = watchers.get(key);
    if (!set) watchers.set(key, (set = new Set()));
    set.add(cb);
    return () => {
      set!.delete(cb);
      if (!set!.size && watchers.get(key) === set) watchers.delete(key);
    };
  }

  function applyBinding(b: SlotBinding, node: Node, val: unknown): void {
    if (
      node?.nodeType === Node.ELEMENT_NODE &&
      !node.isConnected &&
      b.id &&
      typeof document !== 'undefined'
    ) {
      const live = document.getElementById(b.id);
      if (live) {
        b.node = live;
        node = live;
      }
    }
    exprErr = false;
    const v = b.expr ? evalSlotExpr(b, node) : val;
    if (b.prop === 'text') {
      const host = richHost(node);
      const text = String(v ?? '');
      // A rich host renders through the plugin that owns it (`renderText`):
      // styled runs (rich_text), else `<Trans>` markup (i18n).
      if (!host) updateTextNode(node, v);
      else if (pluginClaims('renderText', host, text)) return;
      else if (host.hasAttribute(AE.ATTR_RUNS)) deferredBindings.set(b, val);
      else if (win.Aether?._renderRichText)
        win.Aether._renderRichText(host, text);
      else updateTextNode(node, v);
    } else if (
      !exprErr &&
      node?.nodeType === Node.ELEMENT_NODE &&
      applyAttrSpec(node as HTMLElement, b.spec || '', v, {
        attributeHandlers: win.Aether?.attributeHandlers,
        evalExpr,
        resolveUrl: win.Aether?.resolveBoundUrl,
      })
    ) {
      deferredBindings.set(b, val);
    }
  }

  function applyStateUpdateImmediate(
    stateDelta: Record<string, unknown>,
    options?: any,
  ): void {
    if (win.__ae_initializing || isApplyingUpdates) {
      return;
    }
    if (!(typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) && stateDelta === liveState) options = {...options, _sh: true};
    const statePlugin = win.AetherPlugins?.state;
    if (typeof statePlugin?.applyStateUpdateImmediate === 'function') {
      isApplyingUpdates = true;
      try {
        const base = {liveState, slotRegistry};
        statePlugin.applyStateUpdateImmediate(
          stateDelta,
          options ? {...options, ...base} : base,
        );
      } finally {
        isApplyingUpdates = false;
      }
      return;
    }
    if (microBatchDepth > 0) {
      for (const [rawKey, val] of Object.entries(stateDelta)) {
        const key = gateKey(rawKey, options);
        if (!key) continue;
        if (val === undefined) delete liveState[key];
        else liveState[key] = val;
        microBatchedDelta[key] = val;
      }
      return;
    }
    isApplyingUpdates = true;
    updateHook('beforeUpdate');
    try {
      // Built-in micro-reactivity kernel (standalone aether.ts without state plugin)
      const rp = win.AetherPlugins?.range_patching;
      for (const [rawKey, val] of Object.entries(stateDelta)) {
        const key = gateKey(rawKey, options);
        if (!key) continue;
        if (val === undefined) {
          delete liveState[key];
          if (key !== rawKey && ((typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) || key === stripStatePrefix(rawKey))) delete liveState[rawKey];
        } else {
          liveState[key] = val;
          if (key !== rawKey && ((typeof ALL_ROUTES_TRUSTED !== 'undefined' && ALL_ROUTES_TRUSTED) || key === stripStatePrefix(rawKey))) liveState[rawKey] = val;
        }
        // The `system` plugin mirrors these into the document.
        if (key === AE.KEY_SYS_THEME) win.Aether._applyTheme?.(String(val));
        if (key === AE.KEY_SYS_OS) win.Aether._applyOs?.(String(val));
        if (rp) {
          if (Array.isArray(val) || val === undefined) {
            rp.updateArrayRange?.(rawKey, Array.isArray(val) ? val : [], init);
          }
          rp.refilterRangesForQuery?.(key);
          rp.updateRangesForStateKey?.(key, val);
        }
        (
          slotRegistry.get(key) ??
          (key !== rawKey ? slotRegistry.get(rawKey) : undefined)
        )
          ?.slice()
          .forEach((b) => applyBinding(b, b.node, val));
      }
    } finally {
      updateHook('afterUpdate');
      isApplyingUpdates = false;
    }
    runDerive(stateDelta);
    notifyWatchers(stateDelta);
  }

  function getCurrentRoute(): string {
    const rootRoute = document
      .getElementById(AE.ID_ROOT)
      ?.getAttribute(AE.ATTR_ROUTE);
    if (rootRoute) return rootRoute;
    const urlParams = new URLSearchParams(window.location.search);
    return (
      urlParams.get('file') ??
      urlParams.get('route') ??
      window.location.pathname
    );
  }

  function isCurrentRouteTrusted(): boolean {
    const rootEl = document.getElementById(AE.ID_ROOT);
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

    for (const sys of [win[AE.ID_SYSTEM], sysInit]) {
      if (typeof sys?.is_trusted === 'boolean') return sys.is_trusted;
      if (sys?.sandboxed === true) return false;
    }

    const route = getCurrentRoute();
    const check =
      win.AetherPlugins?.spa?.isRouteTrusted ??
      (win.Aether?.isRouteTrusted !== isCurrentRouteTrusted
        ? win.Aether?.isRouteTrusted
        : undefined);
    return typeof check === 'function' ? Boolean(check(route)) : false;
  }

  function navigate(
    targetUrl: string | number,
    options?: {replace?: boolean; transition?: string},
  ): void {
    if (
      targetUrl == null ||
      (typeof targetUrl === 'string' && !targetUrl.trim())
    )
      return;
    const spaPlugin = win.AetherPlugins?.spa;
    if (typeof spaPlugin?.navigate === 'function') {
      spaPlugin.navigate(targetUrl, options);
    } else if (typeof targetUrl === 'number') {
      history.go(targetUrl);
    } else {
      // Localized, under the app's base path and in its URL style when the
      // common plugin is loaded (`resolveNavigationUrl`).
      const target = targetUrl.trim();
      const href = win.Aether?.resolveNavigationUrl?.(target) ?? target;
      location[options?.replace ? 'replace' : 'assign'](href);
    }
  }

  // `ae-debounce` / `ae-throttle`, applied by the `rate_limit` plugin when
  // loaded: true when it absorbed the call.
  const rateLimited = (
    el: HTMLElement | undefined,
    fallbackKey: string,
    eventType: string,
    fn: () => void,
  ): boolean =>
    Boolean(el && win.Aether.runRateLimited?.(el, fallbackKey, eventType, fn));

  function executeAction(
    actionInput: string | Record<string, any> | Array<Record<string, any>>,
    element?: HTMLElement,
    event?: any,
    skipTimers: boolean = false,
  ): boolean {
    if (!actionInput) return false;
    const isText = typeof actionInput === 'string';
    if (
      !skipTimers &&
      rateLimited(
        element,
        isText
          ? actionInput
          : (actionInput as {__action_type?: string}).__action_type || 'action',
        event?.type || 'action',
        () => executeAction(actionInput, element, event, true),
      )
    ) {
      return true;
    }
    const s = isText ? actionInput.trim() : '';
    console.debug(
      '⚡ [Aether Engine]',
      `Executing ${event?.type || 'action'} action:`,
      s || actionInput,
    );

    const manifest = win[AE.EXPANDO_EXPR_MANIFEST];
    if (s && manifest && s in manifest) {
      const res = evalExpr(s, stateProxy, element, undefined, event);
      if (typeof res === 'function') {
        try {
          res(event || win.Aether, win.Aether);
        } catch (err) {
          console.debug(
            '❌ [Aether Engine] Expression returned function execution failed:',
            err,
          );
        }
      }
      return true;
    }

    if (!isText || s[0] === '{' || s[0] === '[') {
      const run = win.AetherPlugins?.actions?.executeActionImmediate;
      if (typeof run === 'function') return run(actionInput, element, 0, event);
      console.debug(
        '[Aether Engine] A command needs the actions plugin; it was not run:',
        actionInput,
      );
      return false;
    }

    // Tier 2 (a bare helper name) exists only on trusted routes: an untrusted
    // route's helpers live in its sandbox frame, never in the page.
    const helperFn = isCurrentRouteTrusted()
      ? win.Aether?.helpers?.[s]
      : undefined;
    if (typeof helperFn === 'function') {
      try {
        helperFn(event || win.Aether, win.Aether);
        return true;
      } catch (err) {
        console.debug('❌ [Aether Engine] Helper action failed:', s, err);
        return false;
      }
    }

    if (HANDLER_ID.test(s)) {
      throw new Error(
        `[Aether Engine] Handler ${s} is not in this page's expression manifest`,
      );
    }
    return false;
  }

  function handleDelegatedEvent(e: Event): void {
    // A plugin's earlier (window) listener already handled it.
    if (e.defaultPrevented) return;
    const raw = (e.target as HTMLElement | null)?.closest(
      `[${AE.ATTR_TO}], [${AE.ATTR_CLICK}]` +
        (win.AetherPlugins?.spa ? ', a[href]' : ''),
    ) as HTMLElement | null;
    const navEl = win.Aether._resolveClick?.(e.target, raw) ?? raw;
    if (!navEl) return;

    if (
      e.type === 'click' &&
      !(
        (navEl.tagName === 'INPUT' &&
          !/^(?:checkbox|radio)$/.test((navEl as HTMLInputElement).type)) ||
        navEl.tagName === 'TEXTAREA'
      )
    ) {
      const navAttr =
        navEl.getAttribute(AE.ATTR_TO) || navEl.getAttribute('href');
      if (navAttr && !/^https?:\/\//.test(navAttr)) {
        e.preventDefault();
        const go = () =>
          navigate(navAttr, {
            transition: navEl.getAttribute(AE.ATTR_TRANSITION) || undefined,
            replace: navEl.getAttribute(AE.ATTR_REPLACE) === 'true',
          });
        if (!rateLimited(navEl, navAttr, 'click', go)) go();
        return;
      }

      const expr = navEl.getAttribute(AE.ATTR_CLICK);
      if (expr) {
        if (
          navEl.tagName !== 'INPUT' ||
          (navEl as HTMLInputElement).type !== 'checkbox'
        ) {
          e.preventDefault();
        }
        executeAction(expr, navEl, e);
      }
    }
  }

  const routerInstance = {
    push: (
      target: string,
      options?: {replace?: boolean; transition?: string},
    ) => navigate(target, options),
    replace: (target: string, options?: {transition?: string}) =>
      navigate(target, {...options, replace: true}),
    back: () => navigate(-1),
    forward: () => navigate(1),
  };

  let booted = false;
  Object.assign(win.Aether, {
    ready: false,
    init,
    boot: boot,
    state: stateProxy,
    errors: win.Aether.errors ?? {},
    touched: win.Aether.touched ?? {},
    helpers: win.Aether.helpers ?? {},
    attributeHandlers: win.Aether.attributeHandlers ?? {},
    navigate,
    router: routerInstance,
    getCurrentRoute,
    isCurrentRouteTrusted,
    evalExpr,
    updateTextNode,
    // Adds a component's expression entries (`lfh` names the component; an
    // entry already registered keeps its function).
    registerExpressions: (
      lfhOrMap: string | Record<string, unknown>,
      mapOrReset?: Record<string, unknown> | boolean,
    ) => {
      const manifest = (win[AE.EXPANDO_EXPR_MANIFEST] ??= {});
      const map = typeof lfhOrMap === 'string' ? mapOrReset : lfhOrMap;
      for (const [exprId, fn] of Object.entries(
        map && typeof map === 'object' ? map : {},
      )) {
        if (typeof fn === 'function' || isSandboxMarker(fn)) {
          manifest[exprId] ??= fn;
        }
      }
    },
    applyJsonPatch: (patch: unknown[], options?: unknown) =>
      win.AetherPlugins?.state?.applyJsonPatch?.(patch, options),
    applyStateUpdate: applyStateUpdateImmediate,
    watch,
    _applyBinding: applyBinding,
    _exprErr: reportExprError,
    _notifyWatchers: notifyWatchers,
    _runDerive: runDerive,
    _beforeUpdate: () => updateHook('beforeUpdate'),
    _afterUpdate: () => updateHook('afterUpdate'),
    applyStateDelta: (delta: Record<string, unknown>, options?: unknown) =>
      win.AetherPlugins?.state?.applyStateDelta
        ? win.AetherPlugins.state.applyStateDelta(delta, options)
        : delta &&
          typeof delta === 'object' &&
          applyStateUpdateImmediate(delta, options),
    pruneSlotRegistry,
    executeAction: (
      expr: string | Record<string, any> | Array<Record<string, any>>,
      el?: HTMLElement,
      event?: any,
    ) =>
      executeAction(expr, el, event) ||
      // A server action id, through the rpc plugin (`Aether.dispatchAction`).
      (typeof expr === 'string' &&
        typeof win.Aether.dispatchAction === 'function' &&
        (win.Aether.dispatchAction(expr), true)),
  });

  // Delegated listeners observe nothing, so they are attached at definition
  // time; events that arrive before `boot()` are handled against the
  // server-rendered DOM like any other.
  document.addEventListener('click', handleDelegatedEvent, {
    capture: true,
  });
  // A non-native control (`role="button"` with `ae-click`, such as a tappable
  // text run) activates on Enter and Space like a <button>.
  document.addEventListener('keydown', (e: KeyboardEvent) => {
    if (e.key !== 'Enter' && e.key !== ' ') return;
    const el = e.target as HTMLElement | null;
    if (
      !el?.getAttribute ||
      el.getAttribute('role') !== 'button' ||
      !el.hasAttribute(AE.ATTR_CLICK) ||
      /^(?:BUTTON|INPUT|TEXTAREA|SELECT|A)$/.test(el.tagName)
    )
      return;
    e.preventDefault();
    el.click();
  });

  // ── Boot phase ────────────────────────────────────────────────────────
  // The only initiator of the initial hydration. The page's `__AE_BOOT__`
  // module script calls it exactly once, after every definition bundle has
  // evaluated (module scripts execute in document order, once parsing is
  // complete -- including every streamed deferred fragment). The runtime
  // never schedules it itself, and a second call is a bug, not a no-op.
  function boot(): void {
    if (booted) {
      throw new Error('[Aether Engine] Aether.boot() was called twice');
    }
    booted = true;
    win.Aether.ready = true;
    // Before the initial hydration, so that work the plugins start here (the
    // sandbox plugin hands an untrusted route's module to its frame) is
    // queued ahead of anything hydration dispatches, such as onAppear.
    window.dispatchEvent(new CustomEvent('aether:boot'));
    init(document.body);
  }
})(window, document);
