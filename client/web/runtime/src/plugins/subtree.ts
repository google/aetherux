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

import {AE} from '../constants';
import {trustedHTML} from '../trusted_types';
import {
  isRouteScriptExecuted,
  isRouteScriptUrl,
  markRouteScriptExecuted,
  parseInertFragment,
} from './route_document';

export interface SubtreeOptions {
  parent?: HTMLElement;
  before?: Node;
  stateCtx?: Record<string, any>;
}

export interface SubtreeInstance {
  rootNodes: Node[];
  destroy: () => void;
}

/** Single DOM patch operation transcoded by `aether_web_ssr::transcode_tree_patches`. */
export interface WebDomPatch {
  op: 'insert' | 'update' | 'remove';
  target_id?: string;
  targetId?: string;
  index?: number;
  html?: string;
  replace_children?: boolean;
  replaceChildren?: boolean;
}

/** Envelope of incremental DOM patches, route script URLs, and atomic CSS. */
export interface WebTreePatchPayload {
  patches: WebDomPatch[];
  script_url?: string;
  scriptUrl?: string;
  sandbox_script_url?: string;
  sandboxScriptUrl?: string;
  css?: string;
  required_plugins?: string[];
  requiredPlugins?: string[];
}

function logSubtreeDebug(...args: any[]): void {
  console.debug('🌱 [Aether Subtree]', ...args);
}

export function createSubtree(
  templateIdOrHtml: string,
  data?: Record<string, any>,
  options?: SubtreeOptions,
): SubtreeInstance {
  const win = window as any;
  let fragment: DocumentFragment | null = null;

  if (templateIdOrHtml.startsWith('<')) {
    fragment = document
      .createRange()
      .createContextualFragment(trustedHTML(templateIdOrHtml));
  } else {
    const tplEl = document.getElementById(
      templateIdOrHtml,
    ) as HTMLTemplateElement | null;
    if (tplEl?.content) {
      fragment = tplEl.content.cloneNode(true) as DocumentFragment;
    }
  }

  if (!fragment) {
    logSubtreeDebug(
      'Failed to resolve template or HTML string:',
      templateIdOrHtml,
    );
    return {rootNodes: [], destroy: () => {}};
  }

  const rootNodes = Array.from(fragment.childNodes);

  // Initialize expressions and bindings if Aether micro-runtime is active
  if (data && typeof win.Aether?.applyStateUpdateImmediate === 'function') {
    const scopeCtx = Object.assign({}, win.Aether?.state ?? {}, data);
    win.Aether.applyStateUpdateImmediate(scopeCtx);
  }

  if (options?.parent) {
    if (options.before) {
      options.parent.insertBefore(fragment, options.before);
    } else {
      options.parent.appendChild(fragment);
    }
  }

  logSubtreeDebug(
    'Created subtree instance with root nodes:',
    rootNodes.length,
  );

  return {
    rootNodes,
    destroy: () => {
      rootNodes.forEach((node) => {
        node.parentNode?.removeChild(node);
      });
    },
  };
}

export function appendSubtree(
  parentOrSelector: HTMLElement | string,
  templateIdOrHtml: string,
  data?: Record<string, any>,
): SubtreeInstance {
  const parent =
    typeof parentOrSelector === 'string'
      ? document.querySelector<HTMLElement>(parentOrSelector)
      : parentOrSelector;

  if (!parent) {
    logSubtreeDebug('Target parent element not found:', parentOrSelector);
    return {rootNodes: [], destroy: () => {}};
  }

  return createSubtree(templateIdOrHtml, data, {parent});
}

interface SavedControlState {
  value: string;
  attrValue: string | null;
  checked: boolean;
  selectedIndex: number;
}

function removePrecedingSlotComments(el: Element, targetId: string): void {
  if (!targetId) return;
  // Visibility rides on `ae-attr` slots (`visibleKey`), like every other
  // bound attribute; there is no separate visibility comment.
  const attrPrefix = `${AE.ATTR_ATTR}:${targetId}:`;
  let prev = el.previousSibling;
  while (prev && prev.nodeType === Node.COMMENT_NODE) {
    const text = (prev.nodeValue || '').trim();
    const candidate = prev.previousSibling;
    if (text.startsWith(attrPrefix)) {
      prev.parentNode?.removeChild(prev);
    } else {
      break;
    }
    prev = candidate;
  }
}

function rewindBeforeElementSlotComments(el: Element): Node {
  const id = el.id;
  if (!id) return el;
  const attrPrefix = `${AE.ATTR_ATTR}:${id}:`;
  let cursor: Node = el;
  while (
    cursor.previousSibling &&
    cursor.previousSibling.nodeType === Node.COMMENT_NODE
  ) {
    const text = (cursor.previousSibling.nodeValue || '').trim();
    if (text.startsWith(attrPrefix)) {
      cursor = cursor.previousSibling;
    } else {
      break;
    }
  }
  return cursor;
}

interface AetherTreePatchWindow {
  AetherPlugins?: Record<string, unknown>;
  Aether?: {
    _liveState?: Record<string, unknown>;
    _beforeUpdate?: () => void;
    _afterUpdate?: () => void;
    pruneSlotRegistry?: () => void;
    init?: (
      root?: HTMLElement,
      initialDataState?: Record<string, unknown>,
      renderMs?: number,
      isInitialLoad?: boolean,
    ) => void;
    loadSandboxRouteScript?: (url: string) => unknown;
  };
}

/**
 * Applies a transcoded `WebTreePatchPayload` (or array of `WebDomPatch` entries)
 * to the live DOM while preserving focus, selection, and form control state.
 */
export async function applyTreePatches(
  payloadOrPatches: WebTreePatchPayload | WebDomPatch[],
  root?: HTMLElement,
): Promise<void> {
  if (typeof document === 'undefined') return;
  const win = window as unknown as AetherTreePatchWindow;
  const payload: WebTreePatchPayload = Array.isArray(payloadOrPatches)
    ? {patches: payloadOrPatches}
    : payloadOrPatches || {patches: []};
  const patches = Array.isArray(payload.patches) ? payload.patches : [];
  if (
    !patches.length &&
    !payload.css &&
    !payload.script_url &&
    !payload.scriptUrl
  ) {
    return;
  }

  // 1. Inject incremental atomic/page CSS
  if (typeof payload.css === 'string' && payload.css.trim() && document.head) {
    let styleEl = document.head.querySelector<HTMLStyleElement>(
      'style[data-ae-patch-css]',
    );
    if (!styleEl) {
      styleEl = document.createElement('style');
      styleEl.setAttribute('data-ae-patch-css', '');
      document.head.appendChild(styleEl);
    }
    const existingCss = styleEl.textContent || '';
    if (!existingCss.includes(payload.css)) {
      styleEl.textContent = existingCss
        ? `${existingCss}\n${payload.css}`
        : payload.css;
    }
  }

  // 2. Load any newly required lazy plugins
  const reqPlugins = payload.required_plugins || payload.requiredPlugins || [];
  if (Array.isArray(reqPlugins) && reqPlugins.length) {
    await Promise.all(
      reqPlugins.map((p) => {
        if (!p || win.AetherPlugins?.[p]) return Promise.resolve();
        const pluginModule = `aether/plugins/${p}`;
        return import(/* @vite-ignore */ pluginModule).catch(() => {});
      }),
    );
  }

  // 3. Load CSP-safe external route script delta before hydrating new bindings
  const scriptUrl = payload.script_url || payload.scriptUrl;
  if (isRouteScriptUrl(scriptUrl) && !isRouteScriptExecuted(scriptUrl)) {
    try {
      await import(/* @vite-ignore */ scriptUrl);
      markRouteScriptExecuted(scriptUrl);
    } catch (err) {
      logSubtreeDebug(
        'Route script import failed for tree patch:',
        scriptUrl,
        err,
      );
    }
  }
  const sandboxUrl = payload.sandbox_script_url || payload.sandboxScriptUrl;
  if (isRouteScriptUrl(sandboxUrl)) {
    if (typeof win.Aether?.loadSandboxRouteScript !== 'function') {
      const sandboxModule = 'aether/plugins/sandbox';
      await import(/* @vite-ignore */ sandboxModule).catch(() => {});
    }
    if (typeof win.Aether?.loadSandboxRouteScript === 'function') {
      await Promise.resolve(
        win.Aether.loadSandboxRouteScript(sandboxUrl),
      ).catch(() => {});
    }
  }

  const scopeRoot =
    root ||
    (document.getElementById(AE.ID_ROOT) as HTMLElement | null) ||
    document.body;
  if (!scopeRoot) return;

  // 4. Capture active focus and form control state before DOM mutation
  const activeEl = document.activeElement as HTMLElement | null;
  const focusedId =
    activeEl && scopeRoot.contains(activeEl) && activeEl.id
      ? activeEl.id
      : null;
  let selectionStart: number | null = null;
  let selectionEnd: number | null = null;
  if (
    focusedId &&
    activeEl &&
    (activeEl.tagName === 'INPUT' || activeEl.tagName === 'TEXTAREA')
  ) {
    try {
      selectionStart = (activeEl as HTMLInputElement).selectionStart;
      selectionEnd = (activeEl as HTMLInputElement).selectionEnd;
    } catch (_) {}
  }

  const savedControls = new Map<string, SavedControlState>();
  const controls = scopeRoot.querySelectorAll<
    HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement
  >('input[id], textarea[id], select[id]');
  for (const ctrl of Array.from(controls)) {
    if (!ctrl.id) continue;
    savedControls.set(ctrl.id, {
      value: ctrl.value,
      attrValue: ctrl.getAttribute('value'),
      checked: (ctrl as HTMLInputElement).checked ?? false,
      selectedIndex: (ctrl as HTMLSelectElement).selectedIndex ?? -1,
    });
  }

  win.Aether?._beforeUpdate?.();
  try {
    let mutatedDom = false;
    let insertedOrUpdatedDom = false;

    // 5. Apply each DOM patch in sequence
    for (const patch of patches) {
      if (!patch || typeof patch !== 'object') continue;
      const op = patch.op;
      const targetId = String(patch.target_id ?? patch.targetId ?? '');

      if (op === 'insert') {
        const frag = parseInertFragment(patch.html || '');
        if (!targetId) {
          while (scopeRoot.firstChild) {
            scopeRoot.removeChild(scopeRoot.firstChild);
          }
          scopeRoot.appendChild(frag);
          mutatedDom = true;
          insertedOrUpdatedDom = true;
          continue;
        }
        const parent = document.getElementById(targetId);
        if (!parent) continue;
        // Contract 4 container native views host authored children inside a dedicated
        // `[data-ae-nv-children="true"]` wrapper so inserts stay separate from fallback/chrome.
        const insertHost =
          parent.querySelector?.(':scope > [data-ae-nv-children="true"]') ||
          parent;
        const firstEl = frag.firstElementChild;
        const newId = firstEl?.id;
        if (newId) {
          const existing = document.getElementById(newId);
          if (existing && existing.parentNode) {
            removePrecedingSlotComments(existing, newId);
            existing.parentNode.removeChild(existing);
          }
        }
        const idx = typeof patch.index === 'number' ? patch.index : -1;
        if (idx >= 0 && idx < insertHost.children.length) {
          const refChild = rewindBeforeElementSlotComments(
            insertHost.children[idx],
          );
          insertHost.insertBefore(frag, refChild);
        } else {
          insertHost.appendChild(frag);
        }
        mutatedDom = true;
        insertedOrUpdatedDom = true;
      } else if (op === 'update') {
        if (!targetId) continue;
        const oldEl = document.getElementById(targetId);
        if (!oldEl || !oldEl.parentNode) continue;
        removePrecedingSlotComments(oldEl, targetId);
        const frag = parseInertFragment(patch.html || '');
        const replaceChildren =
          patch.replace_children ?? patch.replaceChildren ?? true;
        if (!replaceChildren) {
          const newEl =
            (typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
              ? frag.querySelector(`#${CSS.escape(targetId)}`)
              : null) || frag.firstElementChild;
          if (newEl) {
            const oldHost =
              oldEl.querySelector?.(':scope > [data-ae-nv-children="true"]') ||
              oldEl;
            const newHost =
              newEl.querySelector?.(':scope > [data-ae-nv-children="true"]') ||
              newEl;
            while (oldHost.firstChild) {
              newHost.appendChild(oldHost.firstChild);
            }
          }
        }
        oldEl.parentNode.replaceChild(frag, oldEl);
        mutatedDom = true;
        insertedOrUpdatedDom = true;
      } else if (op === 'remove') {
        if (!targetId) continue;
        const oldEl = document.getElementById(targetId);
        if (!oldEl || !oldEl.parentNode) continue;
        removePrecedingSlotComments(oldEl, targetId);
        oldEl.parentNode.removeChild(oldEl);
        mutatedDom = true;
      }
    }

    // 6. Prune stale bindings and hydrate newly inserted/updated slots against live state
    if (mutatedDom) {
      win.Aether?.pruneSlotRegistry?.();
    }
    if (insertedOrUpdatedDom && typeof win.Aether?.init === 'function') {
      win.Aether.init(scopeRoot, win.Aether?._liveState || {}, 0, false);
    }

    // 7. Restore form control state and active focus
    for (const [id, saved] of Array.from(savedControls.entries())) {
      const el = document.getElementById(id) as
        | HTMLInputElement
        | HTMLTextAreaElement
        | HTMLSelectElement
        | null;
      if (!el || el.hasAttribute(AE.ATTR_BIND)) continue;
      if (el.getAttribute('value') === saved.attrValue) {
        el.value = saved.value;
        if ('checked' in el && (el as HTMLInputElement).type === 'checkbox') {
          (el as HTMLInputElement).checked = saved.checked;
        }
        if (el.tagName === 'SELECT' && saved.selectedIndex >= 0) {
          (el as HTMLSelectElement).selectedIndex = saved.selectedIndex;
        }
      }
    }

    if (focusedId) {
      const nextFocus = document.getElementById(
        focusedId,
      ) as HTMLElement | null;
      if (nextFocus && typeof nextFocus.focus === 'function') {
        try {
          nextFocus.focus({preventScroll: true});
        } catch (_) {
          nextFocus.focus();
        }
        if (
          selectionStart !== null &&
          selectionEnd !== null &&
          (nextFocus.tagName === 'INPUT' || nextFocus.tagName === 'TEXTAREA') &&
          typeof (nextFocus as HTMLInputElement).setSelectionRange ===
            'function'
        ) {
          try {
            (nextFocus as HTMLInputElement).setSelectionRange(
              selectionStart,
              selectionEnd,
            );
          } catch (_) {}
        }
      }
    }
  } finally {
    win.Aether?._afterUpdate?.();
  }
}

export function initSubtree(ctx?: any): void {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.createSubtree = createSubtree;
  win.Aether.appendSubtree = appendSubtree;
  win.Aether.applyTreePatches = applyTreePatches;
}

const subtreePlugin = {
  name: 'subtree',
  init: initSubtree,
  createSubtree,
  appendSubtree,
  applyTreePatches,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.subtree = subtreePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('subtree', subtreePlugin);
  }
}
