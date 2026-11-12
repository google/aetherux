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

/**
 * `<Suspense>` pending state on the web (conformance/STATE_SEMANTICS.md
 * "Suspense pending state", core/layout_solver/README.md §7 rule 4d).
 *
 * SSR renders every SUSPENSE as a slot holding its FALLBACK and streams the
 * content as a deferred fragment. When that content holds client-side
 * suspension sources (a lazy view that has not loaded, an `<McpApp>` embed),
 * `mountSuspenseContent` keeps the FALLBACK up and mounts the content beside
 * it, hidden and out of flow, so the sources load; the content replaces the
 * slot once every source under it has settled. A suspense whose content holds
 * no source swaps in at once, as before.
 *
 * Sources register with `suspendSuspense(el, source)` and finish with
 * `settleSuspense(source)`. A source that registers outside pending content
 * (its suspense already revealed: a reload after a `src` change, a new embed)
 * is ignored, so a revealed suspense never flashes back to its FALLBACK. All
 * state lives on DOM elements, so the plugins that import this module (each
 * a bundle of its own) share it.
 */

/** Marks the hidden wrapper of a pending suspense's content (the slot id). */
export const ATTR_SUSPENSE_CONTENT = 'data-ae-suspense-content';

/** The registered sources of a pending wrapper. */
const EXPANDO_SOURCES = '__aeSuspenseSources';
/** The pending wrapper a source registered with. */
const EXPANDO_SOURCE_OWNERS = '__aeSuspenseSourceOwners';
/** Per-element suspension-source ids. */
const EXPANDO_SOURCE_ID = '__aeSuspenseSourceId';

let nextSourceId = 1;

interface PendingWrapper extends HTMLElement {
  [EXPANDO_SOURCES]?: Set<string>;
  /** The slot holding the FALLBACK, replaced by the content on reveal. */
  __aeSuspenseSlot?: Element;
  __aeSuspenseCheck?: boolean;
}

/** The pending wrappers by source, shared through `globalThis`. */
function owners(): Map<string, PendingWrapper> {
  const g = globalThis as unknown as Record<
    string,
    Map<string, PendingWrapper>
  >;
  return (g[EXPANDO_SOURCE_OWNERS] ??= new Map());
}

/** A stable suspension-source id for `el` (`<prefix>:<n>`). */
export function suspenseSourceId(el: Element, prefix: string): string {
  const rec = el as unknown as Record<string, string>;
  return (rec[EXPANDO_SOURCE_ID] ??= `${prefix}:${nextSourceId++}`);
}

/** Selects the client-side suspension sources a mounted fragment can hold. */
export const SUSPENSION_SOURCE_SELECTOR =
  '[ae-lazy]:not([ae-lazy-loaded="true"]), [data-ae-mcp-app]';

function nextFrame(cb: () => void): void {
  if (typeof requestAnimationFrame === 'function') {
    requestAnimationFrame(() => cb());
  } else {
    setTimeout(cb, 16);
  }
}

/**
 * Mounts a SUSPENSE's streamed `content` for its `slot` (the element holding
 * the FALLBACK). Content with no suspension source replaces the slot now.
 * Otherwise it goes into a hidden, out-of-flow, inert wrapper inside the slot
 * (after the FALLBACK, so it sits where the content will), and replaces the
 * slot once its sources settle. Returns whether the content is pending.
 */
export function mountSuspenseContent(
  slot: Element,
  content: DocumentFragment,
  slotId: string,
): boolean {
  if (!content.querySelector?.(SUSPENSION_SOURCE_SELECTOR)) {
    slot.replaceWith(content);
    return false;
  }
  const doc = slot.ownerDocument ?? document;
  const wrapper = doc.createElement('div') as PendingWrapper;
  wrapper.setAttribute(ATTR_SUSPENSE_CONTENT, slotId);
  wrapper.setAttribute('aria-hidden', 'true');
  wrapper.setAttribute('inert', '');
  // Out of flow at its static position, laid out (so a lazy view under it
  // still comes into view with the FALLBACK) but neither shown nor hit.
  wrapper.style.position = 'absolute';
  wrapper.style.visibility = 'hidden';
  wrapper.style.pointerEvents = 'none';
  wrapper.style.width = '100%';
  wrapper[EXPANDO_SOURCES] = new Set();
  wrapper.__aeSuspenseSlot = slot;
  wrapper.appendChild(content);
  slot.appendChild(wrapper);
  // Sources register while the content initialises; reveal once it has, if
  // none did.
  scheduleRevealCheck(wrapper);
  return true;
}

/** The pending wrapper `el` sits in, or null. */
function pendingWrapperOf(el: Element): PendingWrapper | null {
  return (el.closest?.(`[${ATTR_SUSPENSE_CONTENT}]`) as PendingWrapper) ?? null;
}

/** Whether `el` is in a pending suspense's hidden content. */
export function isInPendingSuspense(el: Element): boolean {
  return !!pendingWrapperOf(el)?.[EXPANDO_SOURCES];
}

/**
 * Registers `source` (a load that started at `el`) with the pending suspense
 * `el` is in; nothing when `el` is in none.
 */
export function suspendSuspense(el: Element, source: string): void {
  const wrapper = pendingWrapperOf(el);
  const sources = wrapper?.[EXPANDO_SOURCES];
  if (!wrapper || !sources) return;
  sources.add(source);
  owners().set(source, wrapper);
}

/** Settles `source` (loaded, failed, or gone). */
export function settleSuspense(source: string): void {
  const wrapper = owners().get(source);
  if (!wrapper) return;
  owners().delete(source);
  wrapper[EXPANDO_SOURCES]?.delete(source);
  scheduleRevealCheck(wrapper);
}

function scheduleRevealCheck(wrapper: PendingWrapper): void {
  if (wrapper.__aeSuspenseCheck) return;
  wrapper.__aeSuspenseCheck = true;
  nextFrame(() => {
    wrapper.__aeSuspenseCheck = false;
    if (wrapper[EXPANDO_SOURCES]?.size === 0) revealSuspense(wrapper);
  });
}

/**
 * Shows the content in place of the FALLBACK. Nothing moves (a moved frame
 * would reload): the FALLBACK's nodes leave the slot, and the wrapper becomes
 * `display: contents` like the slot, so the content lays out as the slot's
 * streamed replacement would.
 */
function revealSuspense(wrapper: PendingWrapper): void {
  const slot = wrapper.__aeSuspenseSlot;
  delete wrapper[EXPANDO_SOURCES];
  delete wrapper.__aeSuspenseSlot;
  if (!slot || !slot.isConnected || wrapper.parentNode !== slot) return;
  for (const node of Array.from(slot.childNodes)) {
    if (node !== wrapper) node.parentNode?.removeChild(node);
  }
  wrapper.removeAttribute('aria-hidden');
  wrapper.removeAttribute('inert');
  wrapper.removeAttribute('style');
  wrapper.style.display = 'contents';
}
