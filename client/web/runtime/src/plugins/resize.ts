import { AE } from "../constants";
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

// client/web/runtime/src/plugins/resize.ts
// Continuous element layout geometry observer plugin for Aether using ResizeObserver.


let observer: ResizeObserver | null = null;
let observedElements = new WeakSet<Element>();

export function initResize(ctx?: any): void {
  if (typeof window === 'undefined' || typeof ResizeObserver === 'undefined')
    return;

  const win = window as any;
  const root = ctx?.root ?? document;
  const executeFn = ctx?.executeAction ?? win.Aether?.executeAction;

  if (observer) {
    observer.disconnect();
    observedElements = new WeakSet<Element>();
  }

  observer = new ResizeObserver((entries) => {
    for (const entry of entries) {
      const el = entry.target as HTMLElement;
      const actionExpr = el.getAttribute(AE.ATTR_LAYOUT);
      if (!actionExpr) continue;

      const rect = entry.contentRect;
      const bounds = {
        width: rect.width,
        height: rect.height,
        x: el.offsetLeft,
        y: el.offsetTop,
      };

      if (win.Aether?.state) {
        win.Aether.state.layout = bounds;
      }

      if (executeFn) {
        executeFn(actionExpr, el);
      } else {
        win.Aether?.executeAction?.(actionExpr, el);
      }
    }
  });

  const layoutElements = (root as HTMLElement | Document).querySelectorAll?.(
    `[${AE.ATTR_LAYOUT}]`,
  );
  if (layoutElements) {
    layoutElements.forEach((el) => {
      if (!observedElements.has(el)) {
        observedElements.add(el);
        observer!.observe(el);
      }
    });
  }

  // Observe dynamically added ae-layout nodes
  if (typeof MutationObserver !== 'undefined') {
    const mutObs = new MutationObserver((mutations) => {
      for (const m of mutations) {
        m.addedNodes.forEach((node) => {
          if (node.nodeType === 1) {
            const el = node as HTMLElement;
            if (el.hasAttribute(AE.ATTR_LAYOUT) && !observedElements.has(el)) {
              observedElements.add(el);
              observer!.observe(el);
            }
            el.querySelectorAll?.(`[${AE.ATTR_LAYOUT}]`).forEach((child) => {
              if (!observedElements.has(child)) {
                observedElements.add(child);
                observer!.observe(child);
              }
            });
          }
        });
      }
    });
    mutObs.observe(document.body, {childList: true, subtree: true});
  }
}

const resizePlugin = {
  name: 'resize',
  init: initResize,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.resize = resizePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('resize', resizePlugin);
  }
}
