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

import { appAssetUrl } from "../app_base";
import { AE } from "../constants";

let ReactInstance: any =
  typeof window !== 'undefined' ? (window as any).React ?? null : null;
let ReactDOMInstance: any =
  typeof window !== 'undefined' ? (window as any).ReactDOM ?? null : null;
let ReactDOMClientInstance: any =
  typeof window !== 'undefined' ? (window as any).ReactDOMClient ?? (window as any).ReactDOM ?? null : null;
let ReactRootInstance: any = null;
export let AetherContext: any =
  typeof window !== 'undefined' ? (window as any).AetherContext ?? null : null;

let isRenderScheduled = false;
let screenObserver: MutationObserver | null = null;
const loadedNativeViewModules = new Map<string, any>();

/**
 * Resolves React & ReactDOM via globals, native import maps, or configured vendor URLs.
 */
export async function resolveReact(): Promise<boolean> {
  if (ReactInstance && (ReactDOMClientInstance || ReactDOMInstance)) {
    return true;
  }

  const win = typeof window !== 'undefined' ? (window as any) : {};

  // 1. Prefer window globals (standard in host app embedding)
  if (win.React && (win.ReactDOM || win.ReactDOMClient)) {
    ReactInstance = win.React;
    ReactDOMClientInstance = win.ReactDOMClient || win.ReactDOM;
    ReactDOMInstance = win.ReactDOM || win.ReactDOMClient;
    return true;
  }

  // 2. Native Import Map & Dynamic Import Resolution
  // If a <script type="importmap"> is present, bare specifiers resolve natively
  const bridgeConfig = win.Aether?.config?.web?.plugins?.react_bridge;
  const reactSpecifier =
    (typeof bridgeConfig === 'object' && bridgeConfig?.imports?.react) ||
    'react';
  const domSpecifier =
    (typeof bridgeConfig === 'object' &&
      (bridgeConfig?.imports?.['react-dom/client'] || bridgeConfig?.imports?.['react-dom'])) ||
    'react-dom/client';

  try {
    const [r, rd] = await Promise.all([
      // @ts-ignore
      import(/* @vite-ignore */ reactSpecifier),
      // @ts-ignore
      import(/* @vite-ignore */ domSpecifier).catch(() => import(/* @vite-ignore */ 'react-dom')),
    ]);
    ReactInstance = r.default || r;
    ReactDOMClientInstance = rd.default || rd;
    ReactDOMInstance = rd.default || rd;
  } catch (specifierErr) {
    // React is whatever the application's import map provides (configured in
    // aether_app_config.json under web.plugins.react_bridge.imports); the
    // bridge never picks a version or a CDN itself.
    console.debug(
      '⚠️ [React Bridge] Could not import "react" / "react-dom/client". Map them in ' +
        'aether_app_config.json (web.plugins.react_bridge.imports).',
      specifierErr,
    );
    return false;
  }

  if (typeof window !== 'undefined') {
    (window as any).React = ReactInstance;
    (window as any).ReactDOM = ReactDOMInstance;
    (window as any).ReactDOMClient = ReactDOMClientInstance;
  }

  if (!AetherContext && ReactInstance) {
    AetherContext = ReactInstance.createContext({ state: {}, Aether: {} });
    if (typeof window !== 'undefined') {
      (window as any).AetherContext = AetherContext;
    }
  }

  return true;
}

export function registerReactRootWrapper(
  wrapperFn: (children: any) => any,
): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.__reactRootWrappers = win.Aether.__reactRootWrappers ?? [];
  win.Aether.__reactRootWrappers.push(wrapperFn);
  win.AetherPlugins?.react_bridge?.render?.();
}

/** The current value of `key` through the kernel's store contract. */
function readState(Aether: any, key: string): any {
  return typeof Aether?.read === 'function' ? Aether.read(key) : Aether?.state?.[key];
}

/**
 * Writes `key` through the kernel's store contract (`Aether.write`), which
 * routes `storage.*` / `session.*`, mirrors `sys.*`, applies bound DOM
 * updates, and accepts an updater of the current value like a `useState`
 * setter.
 */
function writeState(Aether: any, key: string, value: unknown): void {
  if (typeof Aether?.write === 'function') {
    Aether.write(key, value);
  } else if (Aether?.state) {
    Aether.state[key] =
      typeof value === 'function' ? (value as (v: unknown) => unknown)(Aether.state[key]) : value;
  }
}

/**
 * Subscribes to writes of `key` via `Aether.watch`. (This used to call
 * `Aether.subscribe`, which is the sse plugin's *channel* subscriber: every
 * hook opened an EventSource named after its state key and was never told
 * about a state change.)
 */
function watchState(Aether: any, key: string, cb: () => void): () => void {
  return typeof Aether?.watch === 'function' ? Aether.watch(key, cb) : () => {};
}

/**
 * Modern React 18/19 hook subscribing to Aether reactive state.
 * Uses useSyncExternalStore for tear-free concurrent rendering.
 */
export function useAetherState<T = any>(
  key: string,
  defaultValue?: T,
): [T, (val: T | ((prev: T) => T)) => void] {
  const win = typeof window !== 'undefined' ? (window as any) : {};
  const r = ReactInstance || win.React;
  if (!r) {
    throw new Error(
      '🔥 [React Bridge] React must be loaded before calling useAetherState.',
    );
  }

  const Aether = win.Aether;
  const updateVal = r.useCallback(
    (newVal: T | ((prev: T) => T)) => writeState(Aether, key, newVal),
    [key, Aether],
  );

  // React 18+ useSyncExternalStore for tear-free state subscriptions
  if (typeof r.useSyncExternalStore === 'function') {
    const value = r.useSyncExternalStore(
      r.useCallback((callback: () => void) => watchState(Aether, key, callback), [key, Aether]),
      () => readState(Aether, key) ?? defaultValue,
      () => defaultValue,
    );
    return [value, updateVal];
  }

  // Fallback for React 16/17
  const [val, setVal]: [T, (v: T) => void] = r.useState(() => readState(Aether, key) ?? defaultValue);
  r.useEffect(
    () => watchState(Aether, key, () => setVal(readState(Aether, key) ?? defaultValue)),
    [key, Aether],
  );
  return [val, updateVal];
}

/**
 * Runs an Aether handler or server action by name from React.
 *
 * A name in the page's expression manifest (or a helper) runs locally, with
 * `payload` as the handler's event argument; anything else is a server action
 * and goes to `dispatchAction` with its payload. (This used to pass `payload`
 * as `executeAction`'s *element* argument, and the server-action fallback
 * then dropped it.)
 */
function runAction(Aether: any, name: string, payload?: any, el?: HTMLElement): void {
  const win = window as any;
  const isLocal = name in (win[AE.EXPANDO_EXPR_MANIFEST] ?? {}) || typeof Aether?.helpers?.[name] === 'function';
  if (isLocal && typeof Aether?.executeAction === 'function') {
    Aether.executeAction(name, el, payload);
  } else if (typeof Aether?.dispatchAction === 'function') {
    Aether.dispatchAction(name, payload);
  }
}

/**
 * Modern React hook for dispatching declarative Aether actions.
 */
export function useAetherAction(): (actionName: string, payload?: any) => void {
  const win = typeof window !== 'undefined' ? (window as any) : {};
  const r = ReactInstance || win.React;
  if (!r) {
    throw new Error(
      '🔥 [React Bridge] React must be loaded before calling useAetherAction.',
    );
  }
  const Aether = win.Aether;

  return r.useCallback(
    (actionName: string, payload?: any) => runAction(Aether, actionName, payload),
    [Aether],
  );
}

/**
 * Dynamically resolves a Native View React component via registry, globals, or ESM import.
 */
export async function resolveNativeViewComponent(compName: string): Promise<any> {
  const win = typeof window !== 'undefined' ? (window as any) : {};
  if (loadedNativeViewModules.has(compName)) {
    return loadedNativeViewModules.get(compName);
  }

  // `win.Aether?.nativeViews?.[compName]` used to be a third fallback here.
  // Nothing ever assigns `Aether.nativeViews`, so it could never resolve.
  let comp = win[compName] || win._aether_native_views?.[compName];

  if (comp) {
    loadedNativeViewModules.set(compName, comp);
    return comp;
  }

  // Dynamic import fallback for native view component
  try {
    const mod = await import(/* @vite-ignore */ appAssetUrl(`/_aether/native_views/${compName}/web.js`));
    comp = mod.default || mod[compName] || mod;
    if (comp) {
      loadedNativeViewModules.set(compName, comp);
      return comp;
    }
  } catch (e1) {
    try {
      const mod = await import(/* @vite-ignore */ appAssetUrl(`/_aether/native_views/${compName}/web.mjs`));
      comp = mod.default || mod[compName] || mod;
      if (comp) {
        loadedNativeViewModules.set(compName, comp);
        return comp;
      }
    } catch (e2) {
      // Not found or network error
    }
  }

  return null;
}

/**
 * Renders all active React portals into discovered .ae-native-view containers.
 * Debounced via queueMicrotask to coalesce rapid mutations and state transitions.
 */
export async function scheduleRenderPortals(): Promise<void> {
  if (isRenderScheduled || typeof document === 'undefined') return;
  isRenderScheduled = true;

  queueMicrotask(async () => {
    isRenderScheduled = false;

    const activeContainers = Array.from(
      document.querySelectorAll(`.${AE.CLASS_NATIVE_VIEW}`),
    ) as HTMLElement[];

    if (activeContainers.length === 0) {
      if (ReactRootInstance) {
        ReactRootInstance.render(null);
      }
      return;
    }

    const ready = await resolveReact();
    if (!ready) return;

    let hostRoot = document.getElementById(AE.ID_REACT_BRIDGE_HOST);
    if (!hostRoot) {
      hostRoot = document.createElement('div');
      hostRoot.id = AE.ID_REACT_BRIDGE_HOST;
      hostRoot.style.display = 'none';
      document.body.appendChild(hostRoot);
    }

    const win = window as any;
    const aetherObj = win.Aether || {};
    const stateObj = aetherObj.state || {};

    const portalPromises = activeContainers
      .filter((el) => el.isConnected)
      .map(async (el) => {
        const compName =
          el.getAttribute(AE.ATTR_COMPONENT) ||
          el.getAttribute('data-component') ||
          '';
        const rawProps =
          el.getAttribute(AE.ATTR_PROPS) ||
          el.getAttribute('data-props') ||
          '{}';

        let props: Record<string, any> = {};
        try {
          props = JSON.parse(rawProps);
        } catch (e) {}

        const ComponentClass = await resolveNativeViewComponent(compName);
        if (!ComponentClass) {
          console.debug(`⚠️ [React Bridge] Native view '${compName}' not registered.`);
          return null;
        }

        const childrenContainer = el.querySelector?.(
          ':scope > [data-ae-nv-children="true"]',
        );
        const fallbackContainer = el.querySelector?.(
          ':scope > [data-ae-nv-fallback="true"]',
        ) as HTMLElement | null;
        if (fallbackContainer) {
          fallbackContainer.style.display = 'none';
        }

        // Merge state, declarative props, and Aether handle
        const mergedProps: Record<string, any> = {
          ...stateObj,
          ...props,
          ...(childrenContainer ? { childrenContainer } : {}),
          Aether: aetherObj,
        };

        // Model 1 Auto-Binding: Map string actions to invocation functions.
        // The kernel's `executeAction` runs a manifest handler with the
        // element and event, and dispatches any other name as a server action.
        const bindAction = (actionName: string) => (evt?: any) =>
          aetherObj.executeAction?.(actionName, el, evt);
        if (typeof mergedProps.onTap === 'string') {
          mergedProps.onTap = bindAction(mergedProps.onTap);
          if (!mergedProps.onClick) {
            mergedProps.onClick = mergedProps.onTap;
          }
        } else if (typeof mergedProps.onClick === 'string') {
          mergedProps.onClick = bindAction(mergedProps.onClick);
        }

        const portalKey =
          el.id ||
          `ae_portal_${compName}_${el.getAttribute('data-ve-id') || getOrAssignPortalKey(el)}`;

        return (ReactDOMClientInstance || ReactDOMInstance).createPortal(
          ReactInstance.createElement(ComponentClass, mergedProps),
          el,
          portalKey,
        );
      });

    const portals = (await Promise.all(portalPromises)).filter(Boolean);

    // Render active portals wrapped in AetherContext and any registered root wrappers
    let rootNode: any = ReactInstance.createElement(
      AetherContext.Provider,
      { value: { state: stateObj, Aether: aetherObj } },
      ReactInstance.createElement(ReactInstance.Fragment, null, portals),
    );

    const wrappers = win.Aether?.__reactRootWrappers;
    if (Array.isArray(wrappers)) {
      for (const wrapperFn of wrappers) {
        try {
          rootNode = wrapperFn(rootNode);
        } catch (e) {
          console.debug('❌ [React Bridge] Root wrapper execution failed:', e);
        }
      }
    }

    // Mount using React 18/19 createRoot (preferred) or legacy fallback
    if (ReactDOMClientInstance?.createRoot) {
      if (!ReactRootInstance) {
        ReactRootInstance = ReactDOMClientInstance.createRoot(hostRoot);
      }
      ReactRootInstance.render(rootNode);
    } else if (ReactDOMInstance?.render) {
      ReactDOMInstance.render(rootNode, hostRoot);
    }
  });
}

const portalKeyMap = new WeakMap<Element, string>();
let nextPortalKeyId = 0;
function getOrAssignPortalKey(el: Element): string {
  let k = portalKeyMap.get(el);
  if (!k) {
    k = String(++nextPortalKeyId);
    portalKeyMap.set(el, k);
  }
  return k;
}

let isBridgeListenersAttached = false;
let isWatchingState = false;

/**
 * Initializes the React Bridge runtime and sets up targeted lifecycle observation.
 */
export function initReactBridge(
  context: { state?: Record<string, any>; Aether?: any } = {},
): void {
  if (typeof document === 'undefined' || typeof window === 'undefined') return;

  scheduleRenderPortals();

  const win = window as any;
  // SPA navigations replace the root's children, never the root itself.
  const aetherRoot = document.getElementById(AE.ID_ROOT) || document.body;

  if (aetherRoot && !screenObserver) {
    screenObserver = new MutationObserver((mutations) => {
      let hasNativeViewChange = false;
      for (const m of mutations) {
        for (let i = 0; i < m.addedNodes.length; i++) {
          const node = m.addedNodes[i];
          if (
            node instanceof HTMLElement &&
            (node.classList.contains(AE.CLASS_NATIVE_VIEW) ||
              node.querySelector?.(`.${AE.CLASS_NATIVE_VIEW}`))
          ) {
            hasNativeViewChange = true;
            break;
          }
        }
        if (hasNativeViewChange) break;
        for (let i = 0; i < m.removedNodes.length; i++) {
          const node = m.removedNodes[i];
          if (
            node instanceof HTMLElement &&
            (node.classList.contains(AE.CLASS_NATIVE_VIEW) ||
              node.querySelector?.(`.${AE.CLASS_NATIVE_VIEW}`))
          ) {
            hasNativeViewChange = true;
            break;
          }
        }
        if (hasNativeViewChange) break;
      }

      if (hasNativeViewChange) {
        scheduleRenderPortals();
      }
    });

    screenObserver.observe(aetherRoot, { childList: true, subtree: true });
  }

  if (!isBridgeListenersAttached) {
    isBridgeListenersAttached = true;
    // The kernel fires this after every hydration pass: boot, SPA
    // navigation, range and fragment patches.
    window.addEventListener('aether:init-complete', () => scheduleRenderPortals());
  }

  // Re-render portals (whose props include state) on any state write. This
  // module may evaluate before the kernel, so a miss here is retried when
  // the kernel initialises the plugin.
  if (!isWatchingState && typeof win.Aether?.watch === 'function') {
    isWatchingState = true;
    win.Aether.watch('*', () => scheduleRenderPortals());
  }
}

export interface ReactBridgePlugin {
  name: string;
  init: (opts?: any) => void;
  render: () => void;
  scheduleRenderPortals: typeof scheduleRenderPortals;
  resolveReact: typeof resolveReact;
  resolveNativeViewComponent: typeof resolveNativeViewComponent;
  registerReactRootWrapper: typeof registerReactRootWrapper;
  useAetherState: typeof useAetherState;
  useAetherAction: typeof useAetherAction;
}

export const ReactBridgePlugin: ReactBridgePlugin = {
  name: 'react_bridge',
  init: (opts?: any) => {
    initReactBridge(opts);
  },
  render: () => {
    scheduleRenderPortals();
  },
  scheduleRenderPortals,
  resolveReact,
  resolveNativeViewComponent,
  registerReactRootWrapper,
  useAetherState,
  useAetherAction,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.registerReactRootWrapper = registerReactRootWrapper;
  win.Aether.useAetherState = useAetherState;
  win.Aether.useAetherAction = useAetherAction;
  win.useAetherState = useAetherState;
  win.useAetherAction = useAetherAction;

  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.react_bridge = ReactBridgePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('react_bridge', ReactBridgePlugin);
  }
}

if (typeof document !== 'undefined') {
  if (document.readyState !== 'loading') {
    initReactBridge();
  } else {
    document.addEventListener('DOMContentLoaded', () => initReactBridge());
  }
}

