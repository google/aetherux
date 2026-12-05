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

// client/web/runtime/src/plugins/range_stream.ts
// Server-streamed HTML range patching, imperative range item insertion/removal,
// keyed DOM reordering, client-side repeater search filtering, and SSR DOM
// extraction plugin.

import {AE} from '../constants';
import {trustedHTML} from '../trusted_types';
import type {RangeBoundary} from './range_patching';

export interface ReorderPayload {
  keys: string[];
}

function withViewTransition(fn: () => void): void {
  if ((window as any)[AE.EXPANDO_VIEW_TRANSITION_ACTIVE]) {
    fn();
    return;
  }

  // Skip View Transitions inside embedded iframes (e.g. Aether Studio preview):
  // Chromium 159+ hits a Blink CHECK/SIGTRAP crash ("Aw, Snap! Error code 5")
  // when startViewTransition runs in a subframe during an active CSS transition.
  if (
    window.parent === window &&
    (document as Document & {startViewTransition?: unknown}).startViewTransition
  ) {
    try {
      const vt = (document as any).startViewTransition(fn);
      if (vt) {
        if (vt.ready) vt.ready.catch(() => {});
        if (vt.finished) vt.finished.catch(() => {});
      }
    } catch (_e) {
      fn();
    }
  } else {
    fn();
  }
}

export function renderSingleItemTemplate(tplHTML: string, item: any): string {
  const tempTemplate = document.createElement('template');
  tempTemplate.innerHTML = trustedHTML(tplHTML);
  const rp = (window as any).AetherPlugins?.range_patching;
  const fragment = rp?.instantiateItemTemplate
    ? rp.instantiateItemTemplate(tempTemplate, item, 0, '')
    : document.importNode(tempTemplate.content, true);
  const container = document.createElement('div');
  container.appendChild(fragment);
  return container.innerHTML;
}

export function applyKeyedReorder(
  rangeId: string,
  payload: ReorderPayload,
  rangeRegistry: Map<string, any>,
): void {
  if (!Array.isArray(payload?.keys)) return;

  const entry = rangeRegistry.get(rangeId);
  const boundaries: RangeBoundary[] = Array.isArray(entry)
    ? entry
    : entry
      ? [entry]
      : [];

  for (const boundary of boundaries) {
    if (!boundary?.start || !boundary?.end) continue;
    const parent = boundary.start.parentNode;
    if (!parent) continue;

    const nodeMap = new Map<string, HTMLElement>();
    let curr = boundary.start.nextSibling;
    while (curr && curr !== boundary.end) {
      if (curr.nodeType === Node.ELEMENT_NODE) {
        const el = curr as HTMLElement;
        const key = el.getAttribute(AE.ATTR_KEY) || el.id;
        if (key) {
          nodeMap.set(key, el);
        }
      }
      curr = curr.nextSibling;
    }

    let refNode: Node = boundary.end;
    for (let i = payload.keys.length - 1; i >= 0; i--) {
      const key = payload.keys[i];
      const el = nodeMap.get(key);
      if (el && el.nextSibling !== refNode) {
        parent.insertBefore(el, refNode);
      }
      if (el) {
        refNode = el;
      }
    }
  }

  console.debug(`Reordered items in-place for range "${rangeId}".`);
}

export function applyRangePatch(
  rangeId: string,
  action: string,
  htmlFragment: string | ReorderPayload,
  _initFn?: Function,
): void {
  const activeRegistry = (window as any).Aether?._rangeRegistry;
  const entry = activeRegistry?.get(rangeId);
  if (!entry) return;

  if (action === 'REORDER' && typeof htmlFragment === 'object') {
    applyKeyedReorder(rangeId, htmlFragment as ReorderPayload, activeRegistry);
    return;
  }

  const boundaries: RangeBoundary[] = Array.isArray(entry) ? entry : [entry];

  for (const boundary of boundaries) {
    if (!boundary || !boundary.start || !boundary.end) continue;

    withViewTransition(() => {
      const range = document.createRange();
      range.setStartAfter(boundary.start!);
      range.setEndBefore(boundary.end!);

      if (action === AE.PATCH_REPLACE || action === AE.PATCH_CLEAR) {
        range.deleteContents();
      }

      if (action === AE.PATCH_REPLACE || action === AE.PATCH_APPEND) {
        // prettier-ignore
        const fragment = range.createContextualFragment(trustedHTML(String(htmlFragment)));
        range.insertNode(fragment);
      }
    });
  }
}

export function extractArrayFromDomRanges(rangeId: string): any[] {
  const activeRegistry = (window as any).Aether?._rangeRegistry;
  const entry = activeRegistry?.get(rangeId);
  if (!entry) return [];

  const boundaries: RangeBoundary[] = Array.isArray(entry) ? entry : [entry];

  for (const boundary of boundaries) {
    if (!boundary || !boundary.start || !boundary.end) continue;

    const items: any[] = [];
    let curr: Node | null = boundary.start.nextSibling;

    while (curr && curr !== boundary.end) {
      if (curr.nodeType === Node.ELEMENT_NODE) {
        const el = curr as Element;
        const itemObj: Record<string, any> = {};

        const walker = document.createTreeWalker(el, NodeFilter.SHOW_ALL, null);
        let currentNode: Node | null = walker.currentNode;

        while (currentNode) {
          if (currentNode.nodeType === Node.COMMENT_NODE) {
            const text = (currentNode.nodeValue || '').trim();
            if (text.startsWith(AE.ATTR_S_PREFIX)) {
              const parts = text.split(':');
              if (parts.length >= 3) {
                const rawKey = parts[2] || parts[1];
                const dotIdx = rawKey.indexOf('.');
                const propKey =
                  dotIdx !== -1 ? rawKey.slice(dotIdx + 1) : rawKey;
                const textChild = currentNode.nextSibling;
                if (textChild && textChild.nodeType === Node.TEXT_NODE) {
                  itemObj[propKey] = textChild.nodeValue || '';
                }
              }
            } else if (text.startsWith(AE.ATTR_ATTR_PREFIX)) {
              const parts = text.split(':');
              if (parts.length >= 3) {
                const rawKey = parts[2] || parts[1];
                const dotIdx = rawKey.indexOf('.');
                const propKey =
                  dotIdx !== -1 ? rawKey.slice(dotIdx + 1) : rawKey;
                const targetSpec = parts[3] || 'src';
                const [attrName] = targetSpec.split('=');
                const targetEl =
                  (currentNode as Comment).nextElementSibling ||
                  (currentNode.parentElement as Element);
                if (targetEl) {
                  const attrVal = targetEl.getAttribute(attrName);
                  if (attrVal) itemObj[propKey] = attrVal;
                }
              }
            }
          }
          currentNode = walker.nextNode();
        }

        if (Object.keys(itemObj).length > 0) {
          items.push(itemObj);
        }
      }
      curr = curr.nextSibling;
    }
    if (items.length > 0) return items;
  }

  return [];
}

export function insertItemAtRange(
  rangeId: string,
  index: number,
  itemData: any,
): void {
  const win = window as any;
  const activeRegistry = win.Aether?._rangeRegistry;
  const rp = win.AetherPlugins?.range_patching;
  const stateKey = rangeId.split(':')[0].replace(/^state\./, '');
  const entry = activeRegistry?.get(stateKey) || activeRegistry?.get(rangeId);
  if (!entry || !rp) return;

  const boundaries: RangeBoundary[] = Array.isArray(entry) ? entry : [entry];
  for (const boundary of boundaries) {
    if (!boundary || !boundary.start || !boundary.end) continue;

    const templateEl =
      boundary.templateEl ||
      (boundary.start?.previousElementSibling as HTMLTemplateElement | null) ||
      (boundary.start?.parentElement?.querySelector(
        'template',
      ) as HTMLTemplateElement | null) ||
      (document.getElementById(
        `${AE.ID_TPL_PREFIX}${(boundary as any).id || stateKey}`,
      ) as HTMLTemplateElement | null) ||
      (document.getElementById(
        `${AE.ID_TPL_PREFIX}${stateKey}`,
      ) as HTMLTemplateElement | null);
    if (!templateEl) continue;

    if (boundary.sliceStart !== undefined) {
      rp.refreshRangeSlice?.(boundary, 1);
      continue;
    }
    const existingItems: HTMLElement[] =
      rp.getItemElementsInRange?.(boundary) ?? [];
    if (boundary.windowSize !== undefined) {
      boundary.totalCount = (boundary.totalCount ?? existingItems.length) + 1;
      templateEl.setAttribute(AE.ATTR_TOTAL, String(boundary.totalCount));
      // A row past the mounted window is mounted when the window reaches it.
      if (
        index >= existingItems.length &&
        existingItems.length >= boundary.windowSize
      ) {
        boundary.onWindowChange?.(boundary);
        continue;
      }
    }
    const fragment = rp.instantiateItemTemplate(
      templateEl,
      itemData,
      index,
      (boundary as any).id || stateKey,
    );

    if (index >= existingItems.length || existingItems.length === 0) {
      boundary.end.parentNode?.insertBefore(fragment, boundary.end);
    } else {
      const targetNode = existingItems[index];
      targetNode.parentNode?.insertBefore(fragment, targetNode);
    }
  }
}

export function removeItemAtRange(rangeId: string, index: number): void {
  const win = window as any;
  const activeRegistry = win.Aether?._rangeRegistry;
  const rp = win.AetherPlugins?.range_patching;
  const stateKey = rangeId.split(':')[0].replace(/^state\./, '');
  const entry = activeRegistry?.get(stateKey) || activeRegistry?.get(rangeId);
  if (!entry || !rp) return;

  const boundaries: RangeBoundary[] = Array.isArray(entry) ? entry : [entry];
  for (const boundary of boundaries) {
    if (!boundary || !boundary.start || !boundary.end) continue;
    if (boundary.sliceStart !== undefined) {
      rp.refreshRangeSlice?.(boundary, 0);
      continue;
    }

    const existingItems: HTMLElement[] =
      rp.getItemElementsInRange?.(boundary) ?? [];
    if (index < existingItems.length) {
      const targetNode = existingItems[index];
      targetNode.parentNode?.removeChild(targetNode);
    }
    if (
      boundary.windowSize !== undefined &&
      boundary.totalCount !== undefined
    ) {
      boundary.totalCount = Math.max(0, boundary.totalCount - 1);
      boundary.templateEl?.setAttribute(
        AE.ATTR_TOTAL,
        String(boundary.totalCount),
      );
      boundary.onWindowChange?.(boundary);
    }
  }
}

interface TemplateFilter {
  queryKey: string;
  fields: string[];
  mode: string;
  maxResults: number;
}

function readTemplateFilter(
  templateEl: HTMLTemplateElement,
): TemplateFilter | null {
  const queryKey = templateEl.getAttribute(AE.ATTR_FILTER_QUERY);
  if (!queryKey) return null;
  let fields: string[] = [];
  const raw = templateEl.getAttribute(AE.ATTR_FILTER_FIELDS);
  if (raw) {
    try {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        fields = parsed.filter((f) => typeof f === 'string');
      }
    } catch (_e) {
      fields = [];
    }
  }
  const mode = templateEl.getAttribute(AE.ATTR_FILTER_MODE) || 'substring';
  const rawMax = parseInt(
    templateEl.getAttribute(AE.ATTR_FILTER_MAX) || '',
    10,
  );
  const maxResults = Number.isFinite(rawMax) && rawMax > 0 ? rawMax : 0;
  return {queryKey, fields, mode, maxResults};
}

function readStateKey(key: string): any {
  if (!key) return undefined;
  const liveState =
    (window as any).Aether?._liveState ?? (window as any).Aether?.state ?? {};
  if (liveState[key] !== undefined) return liveState[key];
  if (liveState[`state.${key}`] !== undefined) return liveState[`state.${key}`];
  let cursor: any = liveState;
  for (const part of key.split('.')) {
    if (cursor == null || typeof cursor !== 'object') return undefined;
    cursor = cursor[part];
  }
  return cursor;
}

function readQueryValue(queryKey: string): string {
  const raw = readStateKey(queryKey);
  return typeof raw === 'string' ? raw.trim().toLowerCase() : '';
}

function fieldMatches(value: string, query: string, mode: string): boolean {
  switch (mode) {
    case 'prefix':
      return value.startsWith(query);
    case 'exact':
      return value === query;
    default:
      return value.includes(query);
  }
}

export function applyItemFilter(
  itemsArray: any[],
  templateEl: HTMLTemplateElement,
): any[] {
  const filter = readTemplateFilter(templateEl);
  if (!filter) return itemsArray;
  const query = filter.fields.length > 0 ? readQueryValue(filter.queryKey) : '';
  const matched = query
    ? itemsArray.filter((item) =>
        filter.fields.some((field) => {
          const val = item?.[field];
          return (
            typeof val === 'string' &&
            fieldMatches(val.toLowerCase(), query, filter.mode)
          );
        }),
      )
    : itemsArray;
  return filter.maxResults > 0 ? matched.slice(0, filter.maxResults) : matched;
}

export function updateEmptyState(
  rangeId: string,
  isEmpty: boolean,
  boundary?: RangeBoundary,
): void {
  if (!rangeId) return;
  let els = boundary?.emptyEls;
  if (!els || els.some((el) => !el.isConnected)) {
    const selector = `[${AE.ATTR_FILTER_EMPTY}="${CSS.escape(rangeId)}"]`;
    els = Array.from(document.querySelectorAll(selector));
    if (boundary) boundary.emptyEls = els;
  }
  for (let i = 0; i < els.length; i++) {
    const el = els[i];
    if (isEmpty) {
      el.removeAttribute(AE.ATTR_HIDDEN);
    } else {
      el.setAttribute(AE.ATTR_HIDDEN, 'true');
    }
  }
}

export function refilterRangesForQuery(queryKey: string): void {
  if (!queryKey) return;
  const normalizedQuery = queryKey.replace(/^state\./, '');
  const win = window as any;
  const activeRegistry = win.Aether?._rangeRegistry;
  const rp = win.AetherPlugins?.range_patching;
  if (!activeRegistry || !rp?.updateArrayRange) return;
  const liveState = win.Aether?._liveState ?? win.Aether?.state ?? {};

  for (const [itemsKey, entry] of activeRegistry.entries()) {
    const boundaries: RangeBoundary[] = Array.isArray(entry) ? entry : [entry];
    const watches = boundaries.some((b) => {
      const tpl = b?.templateEl;
      const attrVal = tpl
        ?.getAttribute(AE.ATTR_FILTER_QUERY)
        ?.replace(/^state\./, '');
      return !!tpl && attrVal === normalizedQuery;
    });
    if (!watches) continue;

    const items = liveState[itemsKey] ?? liveState[`state.${itemsKey}`];
    if (Array.isArray(items)) {
      rp.updateArrayRange(itemsKey, items);
    }
  }
}

export function attachRangeStreamHelpers(): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  const rp = (win.AetherPlugins.range_patching =
    win.AetherPlugins.range_patching ?? {});
  rp.applyRangePatch = applyRangePatch;
  rp.applyKeyedReorder = applyKeyedReorder;
  rp.reorder = applyKeyedReorder;
  rp.extractArrayFromDomRanges = extractArrayFromDomRanges;
  rp.renderSingleItemTemplate = renderSingleItemTemplate;
  rp.insertItemAtRange = insertItemAtRange;
  rp.removeItemAtRange = removeItemAtRange;
  rp.applyItemFilter = applyItemFilter;
  rp.updateEmptyState = updateEmptyState;
  rp.refilterRangesForQuery = refilterRangesForQuery;
}

export const rangeStreamPlugin: Record<string, any> = {
  name: 'range_stream',
  init: attachRangeStreamHelpers,
  applyRangePatch,
  applyKeyedReorder,
  reorder: applyKeyedReorder,
  extractArrayFromDomRanges,
  renderSingleItemTemplate,
  insertItemAtRange,
  removeItemAtRange,
  applyItemFilter,
  updateEmptyState,
  refilterRangesForQuery,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  attachRangeStreamHelpers();
  win.AetherPlugins = win.AetherPlugins ?? {};
  // `Aether.patchRange`: a server-sent HTML fragment for a range.
  win.Aether = win.Aether ?? {};
  win.Aether.patchRange = applyRangePatch;
  win.AetherPlugins.range_stream = rangeStreamPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('range_stream', rangeStreamPlugin);
  }
}
