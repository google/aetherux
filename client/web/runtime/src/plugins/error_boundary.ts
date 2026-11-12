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

export interface ErrorBoundaryState {
  hasError: boolean;
  error?: Error | null;
}

export function initErrorBoundary(ctx?: any): void {
  const root = (ctx && ctx.root) || (typeof document !== 'undefined' ? document : null);
  if (!root) return;

  const boundaryEls: Element[] = Array.from(
    (root as HTMLElement | Document).querySelectorAll?.(
      `[${AE.ATTR_ERROR_BOUNDARY}], [data-${AE.ATTR_ERROR_BOUNDARY}]`,
    ) || [],
  ).filter((el) => !(el as any)[AE.EXPANDO_ERROR_BOUNDARY]);

  boundaryEls.forEach((el) => {
    (el as any)[AE.EXPANDO_ERROR_BOUNDARY] = true;

    const fallbackEl = el.querySelector(`:scope > [${AE.ATTR_FALLBACK}], :scope > .${AE.CLASS_FALLBACK}, :scope > [data-${AE.ATTR_FALLBACK}]`);
    const primaryContentEls = Array.from(el.children).filter(
      (c) => c !== fallbackEl,
    );

    // By default, hide the fallback element
    if (fallbackEl) {
      (fallbackEl as HTMLElement).style.display = 'none';
    }

    const triggerError = (err: any) => {
      console.debug('🛡️ [Aether ErrorBoundary] Caught subtree error in boundary:', err);
      primaryContentEls.forEach((c) => {
        (c as HTMLElement).style.display = 'none';
      });
      if (fallbackEl) {
        (fallbackEl as HTMLElement).style.display = '';
      }
      const win = window as any;
      if (typeof win.Aether?.state === 'object') {
        const errorStateKey = el.getAttribute(AE.ATTR_ERROR_KEY);
        if (errorStateKey) {
          win.Aether.state[errorStateKey] = err?.message || String(err);
        }
      }
    };

    const resetBoundary = () => {
      if (fallbackEl) {
        (fallbackEl as HTMLElement).style.display = 'none';
      }
      primaryContentEls.forEach((c) => {
        (c as HTMLElement).style.display = '';
      });
      const win = window as any;
      if (typeof win.Aether?.state === 'object') {
        const errorStateKey = el.getAttribute(AE.ATTR_ERROR_KEY);
        if (errorStateKey) {
          win.Aether.state[errorStateKey] = null;
        }
      }
    };

    (el as any)[AE.EXPANDO_TRIGGER_ERROR] = triggerError;
    (el as any)[AE.EXPANDO_RESET_ERROR] = resetBoundary;
  });
}

const errorBoundaryPlugin = {
  name: 'error_boundary',
  init: initErrorBoundary,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.error_boundary = errorBoundaryPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('error_boundary', errorBoundaryPlugin);
  }
}
