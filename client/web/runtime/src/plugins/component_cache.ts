import { AE } from "../constants";
import { trustedHTML } from '../trusted_types';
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

export interface ComponentCachePluginOptions {
  maxEntries?: number;
}



export function createComponentCachePlugin(
  options?: ComponentCachePluginOptions | boolean,
) {
  const opts = typeof options === 'object' && options !== null ? options : {};
  const maxEntries = opts.maxEntries ?? 100;
  const cache = new Map<string, string>();
  let observer: MutationObserver | null = null;

  function setSublayoutHtml(lfh: string, html: string): void {
    if (!lfh || !html) return;
    if (cache.size >= maxEntries && !cache.has(lfh)) {
      const oldestKey = cache.keys().next().value;
      if (oldestKey) cache.delete(oldestKey);
    }
    cache.set(lfh, html);
  }

  function getSublayoutHtml(lfh: string): string | undefined {
    return cache.get(lfh);
  }

  function scanAndIndexDom(root: HTMLElement): void {
    if (!root) return;
    const elements: HTMLElement[] = [];
    if (root.hasAttribute?.(AE.ATTR_LFH)) {
      elements.push(root);
    }
    const children = root.querySelectorAll?.(`[${AE.ATTR_LFH}]`) ?? [];
    for (const child of Array.from(children)) {
      elements.push(child as HTMLElement);
    }
    for (const el of elements) {
      const lfh = el.getAttribute(AE.ATTR_LFH);
      if (lfh && !cache.has(lfh)) {
        setSublayoutHtml(lfh, el.outerHTML);
      }
    }
  }

  function initSublayoutRefs(root: HTMLElement): void {
    if (!root) return;
    const refs: HTMLElement[] = [];
    if (root.tagName?.toLowerCase() === AE.ATTR_REF) {
      refs.push(root);
    }
    const childRefs = root.querySelectorAll?.(AE.ATTR_REF) ?? [];
    for (const child of Array.from(childRefs)) {
      refs.push(child as HTMLElement);
    }

    let refsInitialized = 0;
    const initializedLfhs = new Set<string>();

    for (const refEl of refs) {
      const lfh = refEl.getAttribute('lfh') ?? refEl.getAttribute(AE.ATTR_LFH);
      if (!lfh) continue;

      const cachedHtml = cache.get(lfh);
      if (cachedHtml) {
        const instancePrefix = `inst_${Date.now()}_${Math.random().toString(36).substr(2, 5)}`;
        const tempContainer = document.createElement('div');
        tempContainer.innerHTML = trustedHTML(cachedHtml);

        const elementsWithId = tempContainer.querySelectorAll('[id]');
        elementsWithId.forEach((el) => {
          const origId = el.getAttribute('id');
          if (origId && !origId.startsWith(AE.PREFIX_AE) && !origId.startsWith('inst_')) {
            el.setAttribute('id', `${instancePrefix}_${origId}`);
          }
        });

        const newSubTree = tempContainer.firstElementChild;

        if (newSubTree && refEl.parentNode) {
          refEl.parentNode.replaceChild(newSubTree, refEl);
          refsInitialized++;
          initializedLfhs.add(lfh);
          scanAndIndexDom(newSubTree as HTMLElement);
          initSublayoutRefs(newSubTree as HTMLElement);
          (window as any).Aether?.init?.(newSubTree, null, { clearRegistry: false });
        }
      }
    }

    if (refsInitialized > 0 && typeof window !== 'undefined' && (window as any).AETHER_DEBUG) {
      console.debug(
        '🧩 [Aether Component Cache]',
        `Initialized ${refsInitialized} sublayout ref(s) across ${initializedLfhs.size} unique LFH key(s) from cache`,
      );
    }
  }

  function init(_ctx?: unknown): void {
    if (typeof document === 'undefined') return;

    if (typeof window !== 'undefined') {
      const aether = (
        window as unknown as {Aether?: {fetch?: typeof fetch & {__ae_cc?: boolean}}}
      ).Aether;
      if (typeof aether?.fetch === 'function' && !aether.fetch.__ae_cc) {
        const inner = aether.fetch.bind(aether);
        const wrapped = ((input: RequestInfo | URL, reqInit?: RequestInit) => {
          const extra = getHeaders();
          if (!extra['X-Aether-LFHs']) return inner(input, reqInit);
          const nextInit: RequestInit = {...(reqInit ?? {})};
          const h = new Headers(nextInit.headers);
          if (!h.has('X-Aether-LFHs')) h.set('X-Aether-LFHs', extra['X-Aether-LFHs']);
          nextInit.headers = h;
          return inner(input, nextInit);
        }) as typeof fetch & {__ae_cc?: boolean};
        wrapped.__ae_cc = true;
        aether.fetch = wrapped;
      }

      const manifest = (window as any)[AE.ID_MANIFEST];
      if (manifest?.lfh && manifest.html_content) {
        registerLfh(manifest.lfh, manifest.html_content);
      } else {
        const manifestEl = document.getElementById(AE.ID_MANIFEST);
        if (manifestEl?.textContent) {
          try {
            const parsed = JSON.parse(manifestEl.textContent);
            if (parsed?.lfh && parsed.html_content) {
              registerLfh(parsed.lfh, parsed.html_content);
            }
          } catch (e) {}
        }
      }
    }

    scanAndIndexDom(document.body);
    initSublayoutRefs(document.body);

    if (typeof MutationObserver !== 'undefined') {
      observer = new MutationObserver((mutations) => {
        for (const mutation of mutations) {
          for (const node of Array.from(mutation.addedNodes)) {
            if (node.nodeType === Node.ELEMENT_NODE) {
              const el = node as HTMLElement;
              if (el.hasAttribute?.(AE.ATTR_LFH) || el.querySelector?.(`[${AE.ATTR_LFH}]`)) {
                scanAndIndexDom(el);
              }
              if (el.tagName?.toLowerCase() === AE.ATTR_REF || el.querySelector?.(AE.ATTR_REF)) {
                initSublayoutRefs(el);
              }
            }
          }
        }
      });

      observer.observe(document.body, {
        childList: true,
        subtree: true,
      });
    }
  }

  function getHeaders(): Record<string, string> {
    if (cache.size === 0) return {};
    return {
      'X-Aether-LFHs': Array.from(cache.keys()).join(','),
    };
  }

  function registerLfh(lfh: string, html?: string): void {
    if (!lfh || !html) return;
    setSublayoutHtml(lfh, html);
  }

  function registerSublayouts(sublayouts: Record<string, string>): void {
    if (!sublayouts || typeof sublayouts !== 'object') return;
    for (const [lfh, html] of Object.entries(sublayouts)) {
      if (lfh && html) {
        setSublayoutHtml(lfh, html);
      }
    }
  }

  return {
    name: 'component_cache',
    init,
    scanAndIndexDom,
    initSublayoutRefs,
    getSublayoutHtml,
    setSublayoutHtml,
    registerLfh,
    registerSublayouts,
    getHeaders,
    getKnownHashes: () => Array.from(cache.keys()),
    clear: () => cache.clear(),
  };
}

const componentCachePlugin = createComponentCachePlugin();

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.component_cache = componentCachePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('component_cache', componentCachePlugin);
  }
}
