import {
  applyAttrSpec,
  AttrSpecContext,
  hasAppliedClasses,
  seedAppliedClasses,
} from '../attr_spec';
import {
  AE,
  isSafeBoundUrl,
  SECURITY_HANDLER_ATTRIBUTE,
  SECURITY_URL_ATTRIBUTES,
} from '../constants';
import {trustedAttrValue} from '../trusted_types';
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

export interface RangeBoundary {
  id?: string;
  /** The registry key: the state key the repeater iterates. */
  stateKey?: string;
  start?: Comment;
  end?: Comment;
  templateEl?: HTMLTemplateElement;
  lastHTML?: string;
  /**
   * Rows this range may mount (`ae-window`), or undefined when every row is
   * mounted. Only ever grows: rows scrolled past stay mounted, like the rows a
   * user already scrolled through in a mobile list keep their state.
   */
  windowSize?: number;
  /** The post-filter item count (`ae-total`), which may exceed the window. */
  totalCount?: number;
  /** Node count of one row (`ae-item-weight`), for prefetch sizing. */
  itemWeight?: number;
  /** Called after an update or a growth changes the total or the rows. */
  onWindowChange?: (boundary: RangeBoundary) => void;
  /**
   * First mounted row of a virtualized (`ae-virtual`) range, which mounts the
   * contiguous slice `sliceStart .. sliceStart + mounted - 1` of its list and
   * recycles rows as the slice moves. Undefined for every other range.
   */
  sliceStart?: number;
  /** Detached rows of a virtualized range, kept for reuse. */
  rowPool?: HTMLElement[];
  /** Brings row `index` of a virtualized range into view (its binder). */
  ensureIndex?: (index: number) => void;
  /** Cached `[ae-filter-empty]` elements for this range. */
  emptyEls?: Element[];
  /** Mounted row element lookup by item key. */
  keyMap?: Map<string | number, HTMLElement>;
  /** Last seen values of external state keys used in equality-key bindings. */
  lastExternalValues?: Map<string, unknown>;
  /** Whether SSR-rendered rows in this boundary have been seeded with expandos. */
  ssrSeeded?: boolean;
  /** Snapshot of the initial SSR visible items before any client array mutation. */
  ssrItems?: unknown[];
}

function getRangeRegistry(): Map<string, RangeBoundary[]> {
  const win = window as unknown as {
    Aether?: {_rangeRegistry?: Map<string, RangeBoundary[]>};
  };
  win.Aether = win.Aether ?? {};
  if (!win.Aether._rangeRegistry) {
    win.Aether._rangeRegistry = new Map<string, RangeBoundary[]>();
  }
  return win.Aether._rangeRegistry;
}

function pruneRangeRegistry(): void {
  const reg = getRangeRegistry();
  for (const [key, items] of reg.entries()) {
    const active = (Array.isArray(items) ? items : [items]).filter((b) =>
      Boolean(b.start?.isConnected),
    );
    if (active.length > 0) reg.set(key, active);
    else reg.delete(key);
  }
}

/**
 * Locates the closing comment (`<!--/ae-r:...-->` or `<!--ae-re:...-->`) of a
 * flat repeater range so `walkComments` can skip over all repeater-internal
 * `ae-s` / `ae-attr` comments and `[ae-item]` subtrees in O(1) when the range
 * ends its parent element, or via direct sibling hops otherwise. Returns null
 * if the repeater's template contains a nested `<template>`.
 */
function findRangeEndComment(
  startComment: Comment,
  startTag: string,
  parts: string[],
): Comment | null {
  const prevEl = startComment.previousElementSibling;
  if (prevEl?.tagName === 'TEMPLATE') {
    const hasNestedTpl = ((
      prevEl as unknown as {__aeHasNestedTpl?: boolean}
    ).__aeHasNestedTpl ??= Boolean(
      (prevEl as HTMLTemplateElement).content.querySelector('template'),
    ));
    if (hasNestedTpl) return null;
  } else {
    return null;
  }
  const parent = startComment.parentNode as Element | null;
  if (!parent) return null;
  const endTag = startTag === AE.ATTR_RS ? AE.ATTR_RE : `/${AE.ATTR_R}`;
  const fullId = parts.slice(1).join(':');
  const expected = fullId ? `${endTag}:${fullId}` : endTag;
  if (
    parts.length >= 3 ||
    parent.getElementsByTagName?.('template')?.length === 1
  ) {
    for (
      let n = parent.lastChild;
      n && n !== startComment;
      n = n.previousSibling
    ) {
      if (n.nodeType === Node.COMMENT_NODE) {
        const d = (n as Comment).data.trim();
        if (d === expected || (parts.length < 3 && d === endTag))
          return n as Comment;
        break;
      }
      if (n.nodeType === Node.ELEMENT_NODE) break;
    }
  }
  for (let sib = startComment.nextSibling; sib; sib = sib.nextSibling) {
    if (sib.nodeType === Node.COMMENT_NODE) {
      const d = (sib as Comment).data.trim();
      if (d === expected || (!fullId && d === endTag)) return sib as Comment;
    } else if (
      sib.nodeType === Node.ELEMENT_NODE &&
      (sib as Element).tagName === 'TEMPLATE'
    ) {
      return null;
    }
  }
  return null;
}

/** Registers a range's start; returns its end comment when it is found by
 * sibling hops, for the kernel's comment walk to resume after (so the rows'
 * own markers are not walked), having registered that end too. */
function claimRangeStart(
  commentNode: Comment,
  parts: string[],
): Comment | void {
  registerRangeStart(commentNode, parts);
  const tag = parts[0];
  const end = findRangeEndComment(commentNode, tag, parts);
  if (end) {
    const endTag: string = tag === AE.ATTR_RS ? AE.ATTR_RE : `/${AE.ATTR_R}`;
    claimRangeEnd(end, [endTag, ...parts.slice(1)]);
    return end;
  }
}

function findRangeTemplate(
  start: Comment | undefined,
  id: string,
  stateKey: string,
): HTMLTemplateElement | null {
  const prev = start?.previousElementSibling;
  if (prev?.tagName === 'TEMPLATE') return prev as HTMLTemplateElement;
  const parent = start?.parentElement;
  const byId = (k: string) =>
    (parent?.querySelector?.(
      `template#${AE.ID_TPL_PREFIX.replace(':', '\\:')}${k}`,
    ) ??
      document.getElementById(
        `${AE.ID_TPL_PREFIX}${k}`,
      )) as HTMLTemplateElement | null;
  return (
    byId(id) ??
    byId(stateKey) ??
    (parent?.querySelector('template') as HTMLTemplateElement | null)
  );
}

function registerRangeStart(commentNode: Comment, parts: string[]): void {
  const rangeRegistry = getRangeRegistry();
  const stateKey = parts[1] || '';
  const fullId = parts.slice(1).join(':');
  const parentEl = commentNode.parentNode as Element | null;
  const templateEl = findRangeTemplate(commentNode, fullId, stateKey);
  const boundary: RangeBoundary = {
    id: fullId,
    stateKey,
    start: commentNode,
    templateEl: templateEl || undefined,
  };
  const list = (rangeRegistry.get(stateKey) ?? []).filter((b) =>
    Boolean(b.start?.isConnected),
  );
  const existingBoundary = list.find((b) => b.start === commentNode);
  const activeBoundary = existingBoundary ?? boundary;
  if (!existingBoundary) {
    list.push(activeBoundary);
  }
  rangeRegistry.set(stateKey, list);
  const unprefixedKey = stateKey.replace(
    /^(?:storage|session|entity_sets)\./,
    '',
  );
  if (unprefixedKey && unprefixedKey !== stateKey) {
    const aliasList = (rangeRegistry.get(unprefixedKey) ?? []).filter((b) =>
      Boolean(b.start?.isConnected),
    );
    if (!aliasList.includes(activeBoundary)) {
      aliasList.push(activeBoundary);
    }
    rangeRegistry.set(unprefixedKey, aliasList);
  }
  if (parentEl) {
    const p = parentEl as unknown as {__aeBoundaries?: RangeBoundary[]};
    p.__aeBoundaries = (p.__aeBoundaries ?? []).filter((b: RangeBoundary) =>
      Boolean(b.start?.isConnected),
    );
    if (!p.__aeBoundaries.includes(activeBoundary)) {
      p.__aeBoundaries.push(activeBoundary);
    }
  }
}

function claimRangeEnd(commentNode: Comment, parts: string[]): void {
  const list = getRangeRegistry().get(parts[1] || '');
  if (list) {
    const activeBoundary = list
      .slice()
      .reverse()
      .find((b) => b.start && !b.end);
    if (activeBoundary) {
      activeBoundary.end = commentNode;
    }
  }
}

/** The value to write for `attr`: unchanged unless `attr` is one the browser
 * navigates to or loads from and `value` fails the URL policy, in which case
 * the inert `SECURITY_URL_INVALID` is written instead (see constants.ts). */
function safeAttributeValue(
  el: Element | null | undefined,
  attr: string,
  value: string,
): string {
  return SECURITY_URL_ATTRIBUTES.test(attr) && !isSafeBoundUrl(el, attr, value)
    ? AE.SECURITY_URL_INVALID
    : value;
}

interface TextBindingSlot {
  kind: 'text';
  textNode: Text;
  parentEl: HTMLElement | undefined;
  exprId: string;
  compiledFn?: Function | null;
}

interface AttrBindingSlot {
  kind: 'attr';
  targetEl: HTMLElement;
  exprId: string;
  targetSpec: string;
  seedClasses: string;
  seeded: boolean;
  hasLastVal: boolean;
  lastVal?: unknown;
  compiledFn?: Function | null;
}

interface BindBindingSlot {
  kind: 'bind';
  el: HTMLElement;
  bindAttr: string;
  rawStateKey: string;
}

type ItemBindingSlot = TextBindingSlot | AttrBindingSlot | BindBindingSlot;

/** Everything `applyItemBindings` needs from the runtime, read once per
 * update rather than once per row. */
interface BindingContext {
  evalExprFn: Function;
  state: Record<string, any>;
  aether: any;
  manifest: Record<string, any> | undefined;
  canCallCompiledDirect: boolean;
  attrCtx: AttrSpecContext;
}

function getBindingContext(): BindingContext | null {
  const win = window as any;
  const aether = win.Aether;
  const evalExprFn = aether?.evalExpr;
  if (typeof evalExprFn !== 'function') return null;
  const manifest = win[AE.EXPANDO_EXPR_MANIFEST];
  return {
    evalExprFn,
    state: aether?.state,
    aether,
    manifest,
    canCallCompiledDirect: Boolean(manifest && !(evalExprFn as any).and),
    attrCtx: {
      attributeHandlers: aether?.attributeHandlers,
      evalExpr: evalExprFn,
      resolveUrl: aether?.resolveBoundUrl,
    },
  };
}

/** The props one row's bindings evaluate against: the loop variables as own
 * properties over the state. It inherits from the same object `evalExpr`
 * treats as state, so `evalExpr` uses it as is instead of copying it for
 * every binding. Defined, not assigned: assignment would run the state
 * Proxy's `set` trap. */
function makeRowProps(
  ctx: BindingContext,
  itemVar: string | null,
  indexVar: string | null,
  itemData: any,
  itemIndex: number,
): Record<string, any> {
  const props = Object.create(ctx.state ?? null);
  if (itemVar) {
    Object.defineProperty(props, itemVar, {
      value: itemData,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  }
  if (indexVar) {
    Object.defineProperty(props, indexVar, {
      value: itemIndex,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  }
  return props;
}

/** Mutates the own writable loop-variable slots on a pre-allocated row props
 * object without triggering the prototype state Proxy's `set` trap. */
function updateRowProps(
  rowProps: Record<string, any>,
  itemVar: string | null,
  indexVar: string | null,
  itemData: any,
  itemIndex: number,
): Record<string, any> {
  if (itemVar) rowProps[itemVar] = itemData;
  if (indexVar) rowProps[indexVar] = itemIndex;
  return rowProps;
}

/** Evaluates a repeater binding expression, calling compiled manifest functions
 * directly when possible to avoid per-slot wrapper overhead. */
function evalItemExpr(
  ctx: BindingContext,
  exprId: string,
  el: Node | undefined,
  itemProps: Record<string, any>,
): any {
  if (ctx.canCallCompiledDirect && !exprId.startsWith('s_')) {
    const raw = ctx.manifest?.[exprId];
    const fn = typeof raw === 'function' ? raw : raw?.fn;
    if (typeof fn === 'function') {
      return fn.call(el || window, ctx.state, itemProps, ctx.aether, undefined);
    }
  }
  return ctx.evalExprFn(exprId, ctx.state, el, itemProps);
}

/** Evaluates a slot whose compiled manifest function can be cached on the slot. */
function evalSlotExpr(
  ctx: BindingContext,
  slot: {exprId: string; compiledFn?: Function | null},
  el: Node | undefined,
  itemProps: Record<string, any>,
): any {
  if (ctx.canCallCompiledDirect) {
    let fn = slot.compiledFn;
    if (fn === undefined) {
      const raw = ctx.manifest?.[slot.exprId];
      const resolved = typeof raw === 'function' ? raw : raw?.fn;
      fn =
        !slot.exprId.startsWith('s_') && typeof resolved === 'function'
          ? resolved
          : null;
      slot.compiledFn = fn;
    }
    if (fn) {
      return fn.call(el || window, ctx.state, itemProps, ctx.aether, undefined);
    }
  }
  return ctx.evalExprFn(slot.exprId, ctx.state, el, itemProps);
}

function applyItemBindings(
  slots: ItemBindingSlot[],
  itemProps: Record<string, any>,
  bindingCtx?: BindingContext | null,
): void {
  const ctx = bindingCtx ?? getBindingContext();
  if (!ctx) return;
  const {attrCtx} = ctx;

  for (let i = 0; i < slots.length; i++) {
    const slot = slots[i];
    if (slot.kind === 'text') {
      const val = evalSlotExpr(ctx, slot, slot.parentEl, itemProps);
      if (val !== undefined) {
        const strVal = String(val ?? '');
        if (slot.textNode.data !== strVal) {
          slot.textNode.data = strVal;
        }
      }
    } else if (slot.kind === 'attr') {
      const val = evalSlotExpr(ctx, slot, slot.targetEl, itemProps);
      if (val !== undefined) {
        if (!slot.seeded && slot.targetSpec === AE.SPEC_CLASS) {
          if (
            (val === '' || val === null) &&
            !slot.seedClasses &&
            !hasAppliedClasses(slot.targetEl)
          ) {
            slot.seeded = true;
            slot.lastVal = val;
            slot.hasLastVal = true;
            continue;
          }
          // This row is a clone of the template, so it carries whatever
          // the template's own evaluation painted. Seed from the fifth
          // field so the row's value replaces exactly that, then apply.
          seedAppliedClasses(slot.targetEl, slot.seedClasses);
          slot.seeded = true;
        }
        const comparable =
          typeof val === 'object' && val !== null ? JSON.stringify(val) : val;
        if (!slot.hasLastVal || !Object.is(slot.lastVal, comparable)) {
          applyRowSpec(slot.targetEl, slot.targetSpec, val, attrCtx);
          slot.lastVal = comparable;
          slot.hasLastVal = true;
        }
      }
    } else {
      applyBind(
        slot.el,
        slot.bindAttr,
        evalItemExpr(ctx, slot.rawStateKey, slot.el, itemProps),
      );
    }
  }
}

/**
 * `applyAttrSpec` for a row's binding. On a node whose style cases the lazy
 * `style_switch` chunk has yet to apply, the value also waits on the element
 * for that chunk (`__aeSw`, read by ../style_switch.ts): the kernel replays
 * only bindings outside rows, and a list held here would keep removed rows.
 */
function applyRowSpec(
  el: HTMLElement,
  spec: string,
  val: unknown,
  ctx: Parameters<typeof applyAttrSpec>[3],
): void {
  if (applyAttrSpec(el, spec, val, ctx) && el.hasAttribute('ae-sw'))
    ((el as any).__aeSw ??= new Map<string, unknown>()).set(spec, val);
}

/** A row's two-way `bind` binding: the control's `checked` / `value`, or an
 * attribute through the URL and handler-attribute policies. */
function applyBind(el: HTMLElement, bindAttr: string, val: unknown): void {
  if (val === undefined) return;
  if (bindAttr === 'checked') {
    const isChecked = Boolean(val && val !== 'false' && val !== '0');
    if ('checked' in el && (el as HTMLInputElement).checked !== isChecked) {
      (el as HTMLInputElement).checked = isChecked;
    }
    if (isChecked !== el.hasAttribute('checked')) {
      el.toggleAttribute('checked', isChecked);
    }
  } else if (bindAttr === 'value' && 'value' in el) {
    const strVal = String(val ?? '');
    if ((el as any).value !== strVal) (el as any).value = strVal;
  } else if (!SECURITY_HANDLER_ATTRIBUTE.test(bindAttr)) {
    // prettier-ignore
    el.setAttribute(bindAttr, trustedAttrValue(el, bindAttr, safeAttributeValue(el, bindAttr, String(val ?? ''))));
  }
}

/** A row's `click` slot: runs `clickExpr` for a click on `el` (once wired). */
function wireClick(
  el: HTMLElement,
  clickExpr: string,
  executeActionFn: unknown,
): void {
  if (typeof executeActionFn !== 'function' || el.onclick) return;
  el.onclick = (e) => {
    e.stopPropagation();
    executeActionFn(clickExpr, el, e);
  };
}

function normalizeKeyProp(
  rawKeyAttr: string | null,
  itemVar: string | null,
): string | null {
  if (!rawKeyAttr) return null;
  const trimmed = rawKeyAttr.trim();
  if (!trimmed) return null;
  if (itemVar && trimmed.startsWith(`${itemVar}.`)) {
    return trimmed.slice(itemVar.length + 1);
  }
  return trimmed;
}

function extractItemKey(
  itemData: any,
  keyProp: string | null,
): string | number | null {
  if (itemData === null || typeof itemData !== 'object') return null;
  const raw = keyProp
    ? itemData[keyProp]
    : itemData.id !== undefined
      ? itemData.id
      : itemData.key;
  if (raw === undefined || raw === null) return null;
  return typeof raw === 'string' || typeof raw === 'number' ? raw : String(raw);
}

function tagItemRootElement(
  child: HTMLElement,
  itemData: any,
  itemIndex: number,
  itemVar: string | null,
  indexVar: string | null,
  keyProp?: string | null,
  keyMap?: Map<string | number, HTMLElement>,
  knownKey?: string | number | null,
): void {
  if ((child as any).__aeItemIndex !== itemIndex) {
    child.setAttribute(AE.ATTR_ITEM, String(itemIndex));
    (child as any).__aeItemIndex = itemIndex;
  }
  if (itemVar && (child as any)[AE.EXPANDO_ITEM_AS] !== itemVar) {
    child.setAttribute(AE.ATTR_AS, itemVar);
    (child as any)[AE.EXPANDO_ITEM_AS] = itemVar;
  }
  if (indexVar && (child as any)[AE.EXPANDO_ITEM_INDEX_AS] !== indexVar) {
    child.setAttribute(AE.ATTR_INDEX_AS, indexVar);
    (child as any)[AE.EXPANDO_ITEM_INDEX_AS] = indexVar;
  }
  (child as any)[AE.EXPANDO_ITEM_DATA] = itemData;
  const itemKey =
    knownKey !== undefined
      ? knownKey
      : extractItemKey(itemData, keyProp ?? null);
  if (keyMap) {
    const prevKey = (child as any).__aeItemKey as
      | string
      | number
      | null
      | undefined;
    if (
      prevKey !== undefined &&
      prevKey !== null &&
      prevKey !== itemKey &&
      keyMap.get(prevKey) === child
    ) {
      keyMap.delete(prevKey);
    }
    if (itemKey !== null) {
      keyMap.set(itemKey, child);
    }
  }
  (child as any).__aeItemKey = itemKey;
}

function updateItemElementInPlace(
  rootEl: HTMLElement,
  templateEl: HTMLTemplateElement,
  itemData: any,
  itemIndex: number,
  boundaryStart?: Comment,
  bindingCtx?: BindingContext | null,
  planOverride?: TemplatePlan,
  sharedRowProps?: Record<string, any> | null,
  keyMap?: Map<string | number, HTMLElement>,
  knownKey?: string | number | null,
): void {
  const plan = planOverride ?? getTemplatePlan(templateEl);
  const {itemVar, indexVar, keyProp} = plan;
  if (
    itemData !== undefined &&
    Object.is((rootEl as any)[AE.EXPANDO_ITEM_DATA], itemData) &&
    (!indexVar || (rootEl as any).__aeItemIndex === itemIndex)
  ) {
    if ((rootEl as any).__aeItemIndex !== itemIndex) {
      if (!rootEl.hasAttribute(AE.ATTR_ITEM)) {
        rootEl.setAttribute(AE.ATTR_ITEM, String(itemIndex));
      }
      (rootEl as any).__aeItemIndex = itemIndex;
    }
    if (keyMap && keyMap.size > 0) {
      const k =
        knownKey !== undefined
          ? knownKey
          : (rootEl as any).__aeItemKey !== undefined
            ? ((rootEl as any).__aeItemKey as string | number | null)
            : extractItemKey(itemData, keyProp);
      if (k !== null) keyMap.set(k, rootEl);
    }
    return;
  }
  const ctx = bindingCtx !== undefined ? bindingCtx : getBindingContext();

  tagItemRootElement(
    rootEl,
    itemData,
    itemIndex,
    itemVar,
    indexVar,
    keyProp,
    keyMap && keyMap.size > 0 ? keyMap : undefined,
    knownKey,
  );

  let slots = (rootEl as any).__aeItemBindings as ItemBindingSlot[] | undefined;
  if (!slots) {
    slots =
      (plan.singleRootIdx >= 0
        ? resolvePlanSlots(plan, rootEl, plan.singleRootIdx)
        : null) ?? [];
    (rootEl as any).__aeItemBindings = slots;
  }

  if (!ctx) return;
  const rowProps = sharedRowProps
    ? updateRowProps(sharedRowProps, itemVar, indexVar, itemData, itemIndex)
    : makeRowProps(ctx, itemVar, indexVar, itemData, itemIndex);
  applyItemBindings(slots, rowProps, ctx);
}

interface SlotStepPlan {
  path: number[];
  relDepth: number;
  stepStartDepth: number;
  reuseSiblingAtStart: boolean;
  stepHops: number[];
}

/** Where a binding sits in a clone of a template: `childNodes` indices from
 * the cloned fragment, plus precomputed relative `firstChild`/`nextSibling`
 * steps and everything about the binding that is the same for every row. */
type SlotPlan = SlotStepPlan &
  (
    | {
        kind: 'text';
        soleText: boolean;
        emptySoleText: boolean;
        exprId: string;
        bindKey?: string;
        compiledFn?: Function | null;
      }
    | {
        kind: 'attr';
        exprId: string;
        targetSpec: string;
        seedClasses: string;
        bindKeys: string[];
        compiledFn?: Function | null;
      }
    | {kind: 'bind'; bindAttr: string; rawStateKey: string}
    | {kind: 'click'; clickExpr: string}
  );

type RawSlotTarget =
  | {
      kind: 'text';
      target: Node;
      soleText: boolean;
      emptySoleText: boolean;
      exprId: string;
      bindKey?: string;
    }
  | {
      kind: 'attr';
      target: HTMLElement;
      exprId: string;
      targetSpec: string;
      seedClasses: string;
      bindKeys: string[];
    }
  | {
      kind: 'bind';
      target: HTMLElement;
      bindAttr: string;
      rawStateKey: string;
    }
  | {kind: 'click'; target: HTMLElement; clickExpr: string};

interface TemplatePlan {
  slots: SlotPlan[];
  itemVar: string | null;
  indexVar: string | null;
  keyProp: string | null;
  /** `childNodes` index of the single root element, or -1 if multi-root. */
  singleRootIdx: number;
  /** Maximum depth of a slot relative to the single root element. */
  maxRelDepth: number;
  /** Whether any `click` slots exist in `slots`. */
  hasClickSlots: boolean;
  /** Pre-imported single root prototype element for fast `cloneNode(true)`. */
  protoRoot?: HTMLElement;
  /** Top-level external state keys referenced inside repeater bindings. */
  externalKeys: Set<string>;
  /** External state keys whose bindings only test equality against the row key. */
  equalityKeyStateKeys: Set<string>;
  /**
   * Whether an evicted row's DOM may be reused for an item with a different
   * key. Reuse only rewrites the row's bindings, so it is off for a template
   * holding DOM state its bindings do not own (see `STATEFUL_ROW_SELECTOR`):
   * that state would otherwise carry over to the new item.
   */
  recyclable: boolean;
}

/**
 * Prefix of the manifest data entries carrying the compiler's key-equality
 * hints (`KEY_EQ_HINT_PREFIX` in the SSR compiler's `html.rs`): entry
 * `KEY_EQ_HINT_PREFIX + exprId` holds `[[path, key], ...]`, meaning "if `key`
 * is external state, expression `exprId` reads it only through
 * `path == key` / `path != key`".
 */
const KEY_EQ_HINT_PREFIX = '__eq:';

/**
 * Row content whose DOM state no binding rewrites: form controls (typed
 * values, checked state), disclosure and dialog state, media and frames,
 * canvases, nested lists and conditionals, components, `ae-ref` targets,
 * native views and editable regions. Custom elements are checked separately.
 */
const STATEFUL_ROW_SELECTOR = [
  'input',
  'textarea',
  'select',
  'details',
  'dialog',
  'video',
  'audio',
  'iframe',
  'canvas',
  'object',
  'embed',
  'template',
  '[contenteditable]',
  `[${AE.ATTR_COMPONENT}]`,
  `[${AE.ATTR_REF}]`,
  `[${AE.ATTR_BIND}]`,
  `.${AE.CLASS_NATIVE_VIEW}`,
].join(',');

/** Whether rows cloned from `content` can be reused for another key. */
function isRecyclableRowContent(content: DocumentFragment): boolean {
  if (content.querySelector(STATEFUL_ROW_SELECTOR)) return false;
  const all = content.querySelectorAll('*');
  for (let i = 0; i < all.length; i++) {
    if (all[i].localName.includes('-')) return false;
  }
  return true;
}

/**
 * Whether the compiler marked `exprId` as reading `extKey` only through an
 * equality test against the row key path `keyPath` (or `altKeyPath`).
 */
function hasKeyEqualityHint(
  manifest: Record<string, unknown> | undefined,
  exprId: string,
  keyPath: string,
  altKeyPath: string,
  extKey: string,
): boolean {
  let hint = manifest?.[KEY_EQ_HINT_PREFIX + exprId];
  if (typeof hint === 'function') {
    try {
      hint = (hint as () => unknown)();
    } catch {
      return false;
    }
  }
  if (!Array.isArray(hint)) return false;
  const clean = (p: unknown): string =>
    typeof p === 'string' ? p.replace(/^(?:state|props)\./, '') : '';
  return hint.some(
    (pair) =>
      Array.isArray(pair) &&
      pair.length === 2 &&
      (clean(pair[0]) === keyPath || clean(pair[0]) === altKeyPath) &&
      clean(pair[1]) === extKey,
  );
}

/// Computed once per template and reused for every row cloned from it, so a
/// new row costs a clone plus one indexed walk per binding instead of a full
/// TreeWalker pass that re-parses every marker comment. Keyed weakly so a
/// replaced template (hot reload, route swap) simply gets a new plan.
const templatePlans = new WeakMap<HTMLTemplateElement, TemplatePlan>();

/** A dotted path of plain identifiers, e.g. `row.id` or `row.owner.name`. */
const PLAIN_PATH = /^[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)+$/;

/**
 * A direct reader for a binding that is a plain path into the row's item
 * variable (`{row.label}`), which the compiler emits without a manifest
 * closure. It reads the item the way the compiled row-scope closures do
 * (`p?.row?.label`), and defers to `Aether.evalExpr` -- which also looks the
 * path up in state -- only when the item has no value there (null or
 * undefined, where `evalExpr` falls back to state), so a row update no longer
 * runs the generic evaluator for every such cell. The one difference: a flat
 * state key spelled exactly like the path (`state['row.id']`) no longer
 * shadows the row's own value, matching the compiled row-scope closures.
 * Undefined when `exprId` is not such a path.
 */
function itemPathAccessor(
  exprId: string,
  itemVar: string | null,
): Function | undefined {
  if (!itemVar || !PLAIN_PATH.test(exprId)) return undefined;
  const parts = exprId.split('.');
  if (parts[0] !== itemVar) return undefined;
  const fields = parts.slice(1);
  return function (
    this: unknown,
    s: Record<string, any>,
    p: Record<string, any> | undefined,
    aether: any,
  ): unknown {
    let v: any = p?.[itemVar];
    for (let i = 0; i < fields.length && v != null; i++) v = v[fields[i]];
    if (v != null) return v;
    return aether?.evalExpr?.(
      exprId,
      s,
      this instanceof Node ? this : undefined,
      p,
    );
  };
}

function indexInParent(node: Node): number {
  let i = 0;
  for (let n = node.previousSibling; n; n = n.previousSibling) i++;
  return i;
}

function pathFromRoot(root: Node, target: Node): number[] {
  const path: number[] = [];
  let curr: Node | null = target;
  while (curr && curr !== root) {
    path.push(indexInParent(curr));
    curr = curr.parentNode;
  }
  path.reverse();
  return path;
}

function planNode(
  node: Node,
  canStripComments: boolean,
  hasDelegatedClick: boolean,
  rawSlots: RawSlotTarget[],
  nodesToRemove: Node[],
): void {
  if (node.nodeType === Node.COMMENT_NODE) {
    const c = node as Comment;
    const parts = (c.data || '').trim().split(':');
    const tag = parts[0];
    if (tag === AE.ATTR_S && parts.length >= 3) {
      const target = c.nextSibling;
      if (target && target.nodeType === Node.TEXT_NODE) {
        const parentEl = c.parentElement;
        const rawBindKey = parts.slice(2).join(':');
        const afterText = target.nextSibling;
        const hasSoleClosing =
          afterText !== null &&
          afterText.nodeType === Node.COMMENT_NODE &&
          ((afterText as Comment).data || '')
            .trim()
            .startsWith(`/${AE.ATTR_S}`) &&
          afterText.nextSibling === null;
        const soleText =
          canStripComments &&
          parentEl !== null &&
          c.previousSibling === null &&
          (afterText === null || hasSoleClosing);
        const emptySoleText =
          soleText && (target.nodeValue || '').trim() === '';
        if (soleText) {
          nodesToRemove.push(c);
          if (hasSoleClosing) nodesToRemove.push(afterText);
          if (emptySoleText) nodesToRemove.push(target);
        }
        rawSlots.push({
          kind: 'text',
          target: soleText ? parentEl : target,
          soleText,
          emptySoleText,
          exprId: parentEl?.getAttribute(AE.ATTR_EXPR) || rawBindKey,
          bindKey: rawBindKey,
        });
      }
    } else if (tag === AE.ATTR_ATTR && parts.length >= 4) {
      const targetEl = (c.nextElementSibling ||
        c.parentElement) as HTMLElement | null;
      if (targetEl) {
        if (canStripComments) nodesToRemove.push(c);
        const bindKey = parts[2] || '';
        const exprId = parts[4] || bindKey;
        const targetSpec = parts[3];
        const prevSlot = rawSlots[rawSlots.length - 1];
        if (
          prevSlot &&
          prevSlot.kind === 'attr' &&
          prevSlot.target === targetEl &&
          prevSlot.targetSpec === targetSpec &&
          prevSlot.exprId === exprId
        ) {
          if (bindKey && !prevSlot.bindKeys.includes(bindKey)) {
            prevSlot.bindKeys.push(bindKey);
          }
          return;
        }
        rawSlots.push({
          kind: 'attr',
          target: targetEl,
          exprId,
          targetSpec,
          seedClasses: parts[5] || '',
          bindKeys: bindKey ? [bindKey] : [],
        });
      }
    }
    return;
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return;
  const el = node as HTMLElement;
  if (el.hasAttribute(AE.ATTR_BIND)) {
    const [bindAttr, rawStateKey] = (el.getAttribute(AE.ATTR_BIND) || '').split(
      ':',
    );
    if (bindAttr && rawStateKey) {
      rawSlots.push({kind: 'bind', target: el, bindAttr, rawStateKey});
    }
  }
  if (!hasDelegatedClick && el.hasAttribute(AE.ATTR_CLICK)) {
    const clickExpr = el.getAttribute(AE.ATTR_CLICK) || '';
    if (clickExpr) rawSlots.push({kind: 'click', target: el, clickExpr});
  }
  const children = el.childNodes;
  for (let i = 0; i < children.length; i++) {
    planNode(
      children[i],
      canStripComments,
      hasDelegatedClick,
      rawSlots,
      nodesToRemove,
    );
  }
}

function getTemplatePlan(templateEl: HTMLTemplateElement): TemplatePlan {
  let plan = templatePlans.get(templateEl);
  if (!plan) {
    const canStripComments =
      templateEl.content.children.length === 1 &&
      !templateEl.content.querySelector('template, canvas, svg');
    const hasDelegatedClick =
      typeof (window as any).Aether?.boot === 'function';
    const rawSlots: RawSlotTarget[] = [];
    const nodesToRemove: Node[] = [];
    const top = templateEl.content.childNodes;
    for (let i = 0; i < top.length; i++) {
      planNode(
        top[i],
        canStripComments,
        hasDelegatedClick,
        rawSlots,
        nodesToRemove,
      );
    }
    for (const n of nodesToRemove) {
      n.parentNode?.removeChild(n);
    }
    const manifest = (window as any)[AE.EXPANDO_EXPR_MANIFEST] as
      | Record<string, unknown>
      | undefined;
    const planItemVar = templateEl.getAttribute(AE.ATTR_AS);
    const resolveCompiledFn = (exprId: string): Function | undefined => {
      if (!manifest || exprId.startsWith('s_')) return undefined;
      const raw = manifest[exprId] as Function | {fn?: Function} | undefined;
      const fn = typeof raw === 'function' ? raw : raw?.fn;
      if (typeof fn === 'function') return fn;
      return raw === undefined
        ? itemPathAccessor(exprId, planItemVar)
        : undefined;
    };
    const slots: SlotPlan[] = rawSlots.map((r): SlotPlan => {
      const path = pathFromRoot(templateEl.content, r.target);
      const baseStep: SlotStepPlan = {
        path,
        relDepth: 0,
        stepStartDepth: 0,
        reuseSiblingAtStart: false,
        stepHops: [],
      };
      if (r.kind === 'text') {
        return {
          ...baseStep,
          kind: 'text',
          soleText: r.soleText,
          emptySoleText: r.emptySoleText,
          exprId: r.exprId,
          bindKey: r.bindKey,
          compiledFn: resolveCompiledFn(r.exprId),
        };
      }
      if (r.kind === 'attr') {
        return {
          ...baseStep,
          kind: 'attr',
          exprId: r.exprId,
          targetSpec: r.targetSpec,
          seedClasses: r.seedClasses,
          bindKeys: r.bindKeys,
          compiledFn: resolveCompiledFn(r.exprId),
        };
      }
      if (r.kind === 'bind') {
        return {
          ...baseStep,
          kind: 'bind',
          bindAttr: r.bindAttr,
          rawStateKey: r.rawStateKey,
        };
      }
      return {
        ...baseStep,
        kind: 'click',
        clickExpr: r.clickExpr,
      };
    });
    const singleRootIdx =
      templateEl.content.children.length === 1
        ? indexInParent(templateEl.content.children[0])
        : -1;
    let maxRelDepth = 0;
    let hasClickSlots = false;
    let prevRelPath: number[] = [];
    for (const s of slots) {
      if (s.kind === 'click') hasClickSlots = true;
      if (
        singleRootIdx >= 0 &&
        s.path.length > 0 &&
        s.path[0] === singleRootIdx
      ) {
        const relPath = s.path.slice(1);
        const dEnd = relPath.length;
        if (dEnd > maxRelDepth) maxRelDepth = dEnd;
        let l = 0;
        const minLen = Math.min(prevRelPath.length, dEnd);
        while (l < minLen && prevRelPath[l] === relPath[l]) {
          l++;
        }
        const reuseSibling =
          l < dEnd && l < prevRelPath.length && relPath[l] >= prevRelPath[l];
        const hops: number[] = [];
        for (let d = l; d < dEnd; d++) {
          hops.push(
            d === l && reuseSibling ? relPath[d] - prevRelPath[d] : relPath[d],
          );
        }
        s.relDepth = dEnd;
        s.stepStartDepth = l;
        s.reuseSiblingAtStart = reuseSibling;
        s.stepHops = hops;
        prevRelPath = relPath;
      }
    }
    const itemVar = templateEl.getAttribute(AE.ATTR_AS);
    const indexVar = templateEl.getAttribute(AE.ATTR_INDEX_AS);
    const keyProp = normalizeKeyProp(
      templateEl.getAttribute(AE.ATTR_KEY),
      itemVar,
    );
    const externalKeys = new Set<string>();
    const equalityKeyStateKeys = new Set<string>();
    const nonEqualityExternalKeys = new Set<string>();
    const isLoopKey = (k: string): boolean =>
      !k ||
      k === itemVar ||
      k === indexVar ||
      Boolean(itemVar && k.startsWith(`${itemVar}.`));

    for (const s of slots) {
      if (s.kind === 'text' && s.bindKey) {
        const clean = s.bindKey.replace(/^state\./, '').replace(/^props\./, '');
        const rootKey = clean.split('.')[0];
        if (!isLoopKey(clean) && !isLoopKey(rootKey)) {
          externalKeys.add(rootKey);
          nonEqualityExternalKeys.add(rootKey);
        }
      } else if (s.kind === 'attr') {
        // The O(1) path (`updateRangesForStateKey`) rebinds only the rows
        // keyed by the old and new value, so it is taken only for a binding
        // the compiler proved reads its one external key solely through an
        // equality test against the row key.
        const keyPropName = keyProp || 'id';
        const extSlotKeys: string[] = [];
        for (const bk of s.bindKeys) {
          const clean = bk.replace(/^state\./, '').replace(/^props\./, '');
          if (isLoopKey(clean)) continue;
          const rootKey = clean.split('.')[0];
          if (isLoopKey(rootKey)) continue;
          externalKeys.add(rootKey);
          if (!extSlotKeys.includes(rootKey)) extSlotKeys.push(rootKey);
        }
        if (
          itemVar &&
          extSlotKeys.length === 1 &&
          hasKeyEqualityHint(
            manifest,
            s.exprId,
            `${itemVar}.${keyPropName}`,
            `${itemVar}.key`,
            extSlotKeys[0],
          )
        ) {
          equalityKeyStateKeys.add(extSlotKeys[0]);
        } else {
          for (const k of extSlotKeys) nonEqualityExternalKeys.add(k);
        }
      }
    }
    for (const k of nonEqualityExternalKeys) {
      equalityKeyStateKeys.delete(k);
    }

    let protoRoot: HTMLElement | undefined;
    if (singleRootIdx >= 0 && templateEl.content.children.length === 1) {
      const doc = templateEl.ownerDocument || document;
      const imported = doc.importNode(templateEl.content, true);
      if (imported.children.length === 1) {
        protoRoot = imported.children[0] as HTMLElement;
        if (!protoRoot.hasAttribute(AE.ATTR_ITEM)) {
          protoRoot.setAttribute(AE.ATTR_ITEM, '0');
        }
      }
    }

    plan = {
      slots,
      itemVar,
      indexVar,
      keyProp,
      singleRootIdx,
      maxRelDepth,
      hasClickSlots,
      protoRoot,
      externalKeys,
      equalityKeyStateKeys,
      recyclable: isRecyclableRowContent(templateEl.content),
    };
    templatePlans.set(templateEl, plan);
  }
  return plan;
}

function nodeAtPath(root: Node, path: number[], start = 0): Node | undefined {
  let n: Node | undefined = root;
  for (let i = start; n && i < path.length; i++) n = n.childNodes[path[i]];
  return n;
}

function stepToSlotNode(s: SlotPlan, cursorNodes: Node[]): Node | null {
  const dEnd = s.relDepth;
  const hops = s.stepHops;
  for (let k = 0, d = s.stepStartDepth; d < dEnd; k++, d++) {
    let n: Node | null =
      k === 0 && s.reuseSiblingAtStart
        ? cursorNodes[d + 1]
        : cursorNodes[d].firstChild;
    for (let h = hops[k]; h > 0 && n; h--) {
      n = n.nextSibling;
    }
    if (!n) return null;
    cursorNodes[d + 1] = n;
  }
  return cursorNodes[dEnd];
}

/** The plan's slots bound to one clone (or single-root element when
 * `singleRootIdx` is passed), or null if the shape does not match the plan;
 * the caller then falls back to walking the node. */
function resolvePlanSlots(
  plan: TemplatePlan,
  root: Node,
  singleRootIdx?: number,
): ItemBindingSlot[] | null {
  const executeActionFn = (window as any).Aether?.executeAction;
  const slots: ItemBindingSlot[] = [];
  const cursorNodes =
    singleRootIdx !== undefined ? new Array<Node>(plan.maxRelDepth + 1) : null;
  if (cursorNodes) cursorNodes[0] = root;
  for (const p of plan.slots) {
    if (
      singleRootIdx !== undefined &&
      (p.path.length === 0 || p.path[0] !== singleRootIdx)
    ) {
      return null;
    }
    const node = cursorNodes
      ? (stepToSlotNode(p, cursorNodes) ?? nodeAtPath(root, p.path, 1))
      : nodeAtPath(root, p.path, 0);
    if (!node) return null;
    if (p.kind === 'text') {
      if (p.soleText) {
        if (node.nodeType !== Node.ELEMENT_NODE) return null;
        const el = node as HTMLElement;
        let textNode: Text | null = null;
        const first = el.firstChild;
        if (first && first.nodeType === Node.TEXT_NODE) {
          textNode = first as Text;
        } else if (!first) {
          textNode = document.createTextNode('');
          el.appendChild(textNode);
        } else {
          for (let c: Node | null = first; c; c = c.nextSibling) {
            if (c.nodeType === Node.TEXT_NODE) {
              textNode = c as Text;
              break;
            }
          }
        }
        if (!textNode) return null;
        slots.push({
          kind: 'text',
          textNode,
          parentEl: el,
          exprId: p.exprId,
          compiledFn: p.compiledFn,
        });
        continue;
      }
      if (
        node.nodeType !== Node.TEXT_NODE ||
        node.previousSibling?.nodeType !== Node.COMMENT_NODE
      ) {
        return null;
      }
      slots.push({
        kind: 'text',
        textNode: node as Text,
        parentEl: (node.parentElement as HTMLElement) || undefined,
        exprId: p.exprId,
        compiledFn: p.compiledFn,
      });
      continue;
    }
    if (node.nodeType !== Node.ELEMENT_NODE) return null;
    const el = node as HTMLElement;
    if (p.kind === 'attr') {
      slots.push({
        kind: 'attr',
        targetEl: el,
        exprId: p.exprId,
        targetSpec: p.targetSpec,
        seedClasses: p.seedClasses,
        seeded: false,
        hasLastVal: false,
        compiledFn: p.compiledFn,
      });
    } else if (p.kind === 'bind') {
      slots.push({
        kind: 'bind',
        el,
        bindAttr: p.bindAttr,
        rawStateKey: p.rawStateKey,
      });
    } else {
      wireClick(el, p.clickExpr, executeActionFn);
    }
  }
  return slots;
}

/** Applies a template plan directly to a newly cloned single-root row using
 * relative `firstChild`/`nextSibling` steps without allocating per-row
 * `ItemBindingSlot[]` objects. */
function applyPlanDirect(
  plan: TemplatePlan,
  root: HTMLElement,
  itemProps: Record<string, any>,
  ctx: BindingContext,
  cursorNodes: Node[],
): void {
  cursorNodes[0] = root;
  const slots = plan.slots;
  for (let i = 0; i < slots.length; i++) {
    const p = slots[i];
    const node = stepToSlotNode(p, cursorNodes);
    if (!node) continue;
    if (p.kind === 'text') {
      if (p.soleText) {
        const el = node as HTMLElement;
        const val = evalSlotExpr(ctx, p, el, itemProps);
        if (val !== undefined) {
          const strVal = String(val ?? '');
          if (strVal !== '' || !p.emptySoleText) {
            el.textContent = strVal;
          }
        }
      } else {
        const textNode = node as Text;
        const val = evalSlotExpr(
          ctx,
          p,
          (textNode.parentElement as HTMLElement) || undefined,
          itemProps,
        );
        if (val !== undefined) {
          const strVal = String(val ?? '');
          if (textNode.data !== strVal) {
            textNode.data = strVal;
          }
        }
      }
    } else if (p.kind === 'attr') {
      const el = node as HTMLElement;
      const val = evalSlotExpr(ctx, p, el, itemProps);
      if (val !== undefined) {
        if (p.targetSpec === AE.SPEC_CLASS) {
          if ((val === '' || val === null) && !p.seedClasses) {
            continue;
          }
          if (p.seedClasses) {
            seedAppliedClasses(el, p.seedClasses);
          }
        }
        applyRowSpec(el, p.targetSpec, val, ctx.attrCtx);
      }
    } else if (p.kind === 'bind') {
      const el = node as HTMLElement;
      applyBind(
        el,
        p.bindAttr,
        evalItemExpr(ctx, p.rawStateKey, el, itemProps),
      );
    } else {
      wireClick(node as HTMLElement, p.clickExpr, ctx.aether?.executeAction);
    }
  }
}

/** Binds and tags one row, `fragment` being a fresh document-owned copy of
 * the template's content. */
function instantiateFromPlan(
  plan: TemplatePlan,
  fragment: DocumentFragment,
  ctx: BindingContext | null,
  itemData: any,
  itemIndex: number,
  sharedRowProps?: Record<string, any> | null,
  keyMap?: Map<string | number, HTMLElement>,
): DocumentFragment {
  const slots = resolvePlanSlots(plan, fragment) ?? [];
  const {itemVar, indexVar, keyProp} = plan;

  const roots = fragment.children;
  for (let i = 0; i < roots.length; i++) {
    const child = roots[i] as HTMLElement;
    tagItemRootElement(
      child,
      itemData,
      itemIndex,
      itemVar,
      indexVar,
      keyProp,
      roots.length === 1 && keyMap && keyMap.size > 0 ? keyMap : undefined,
    );
    if (roots.length === 1) {
      (child as any).__aeItemBindings = slots;
    }
  }

  if (ctx) {
    const rowProps = sharedRowProps
      ? updateRowProps(sharedRowProps, itemVar, indexVar, itemData, itemIndex)
      : makeRowProps(ctx, itemVar, indexVar, itemData, itemIndex);
    applyItemBindings(slots, rowProps, ctx);
  }
  return fragment;
}

/// Builds rows `start` to `end - 1` of `items` into one fragment. The plan,
/// the runtime context and the adopted prototype are shared by every row, so
/// per-row work is just the clone and its bindings.
function instantiateItemRange(
  templateEl: HTMLTemplateElement,
  items: any[],
  start: number,
  end: number,
  keyMap?: Map<string | number, HTMLElement>,
): DocumentFragment {
  const out = document.createDocumentFragment();
  if (start >= end) return out;
  const plan = getTemplatePlan(templateEl);
  const ctx = getBindingContext();
  const {itemVar, indexVar, keyProp} = plan;
  const sharedRowProps = ctx
    ? makeRowProps(ctx, itemVar, indexVar, undefined, 0)
    : null;
  if (plan.singleRootIdx >= 0 && plan.protoRoot) {
    const protoRoot = plan.protoRoot;
    const cursorNodes = new Array<Node>(plan.maxRelDepth + 1);
    const populateKeyMap = Boolean(keyMap && keyMap.size > 0);
    for (let i = start; i < end; i++) {
      const child = protoRoot.cloneNode(true) as HTMLElement;
      const itemData = items[i];
      (child as any).__aeItemIndex = i;
      if (itemVar) (child as any)[AE.EXPANDO_ITEM_AS] = itemVar;
      if (indexVar) (child as any)[AE.EXPANDO_ITEM_INDEX_AS] = indexVar;
      (child as any)[AE.EXPANDO_ITEM_DATA] = itemData;
      if (populateKeyMap && keyMap) {
        const itemKey = extractItemKey(itemData, keyProp);
        (child as any).__aeItemKey = itemKey;
        if (itemKey !== null) {
          keyMap.set(itemKey, child);
        }
      }
      if (ctx && sharedRowProps) {
        applyPlanDirect(
          plan,
          child,
          updateRowProps(sharedRowProps, itemVar, indexVar, itemData, i),
          ctx,
          cursorNodes,
        );
      } else if (plan.hasClickSlots) {
        resolvePlanSlots(plan, child, plan.singleRootIdx);
      }
      out.appendChild(child);
    }
    return out;
  }
  const proto = document.importNode(templateEl.content, true);
  for (let i = start; i < end; i++) {
    const clone = proto.cloneNode(true) as DocumentFragment;
    out.appendChild(
      instantiateFromPlan(
        plan,
        clone,
        ctx,
        items[i],
        i,
        sharedRowProps,
        keyMap,
      ),
    );
  }
  return out;
}

export function instantiateItemTemplate(
  templateEl: HTMLTemplateElement,
  itemData: any,
  itemIndex: number,
  rangeId: string,
): DocumentFragment {
  return instantiateFromPlan(
    getTemplatePlan(templateEl),
    document.importNode(templateEl.content, true),
    getBindingContext(),
    itemData,
    itemIndex,
  );
}

export function getItemElementsInRange(boundary: RangeBoundary): HTMLElement[] {
  const items: HTMLElement[] = [];
  let curr: Node | null = boundary.start?.nextSibling ?? null;
  while (curr && curr !== boundary.end) {
    if (curr.nodeType === Node.ELEMENT_NODE) {
      items.push(curr as HTMLElement);
    }
    curr = curr.nextSibling;
  }
  if (!boundary.ssrSeeded) {
    boundary.ssrSeeded = true;
    const tpl = boundary.templateEl;
    if (tpl && tpl.content.children.length === 1 && items.length > 0) {
      const plan = getTemplatePlan(tpl);
      const {itemVar, indexVar, keyProp} = plan;
      const visible = boundary.ssrItems ?? currentVisibleItems(boundary);
      boundary.keyMap?.clear();
      for (let i = 0; i < items.length; i++) {
        const row = items[i] as unknown as Record<string, unknown>;
        if (row.__aeItemIndex === undefined) row.__aeItemIndex = i;
        if (itemVar && row[AE.EXPANDO_ITEM_AS] === undefined) {
          row[AE.EXPANDO_ITEM_AS] = itemVar;
        }
        if (indexVar && row[AE.EXPANDO_ITEM_INDEX_AS] === undefined) {
          row[AE.EXPANDO_ITEM_INDEX_AS] = indexVar;
        }
        if (row[AE.EXPANDO_ITEM_DATA] === undefined && i < visible.length) {
          const itemData = visible[i];
          row[AE.EXPANDO_ITEM_DATA] = itemData;
          row.__aeItemKey = extractItemKey(itemData, keyProp);
        }
      }
    }
    boundary.ssrItems = undefined;
  }
  return items;
}

/**
 * Resolves a possibly-namespaced state key.
 *
 * Keys are authored with dots — `sys.search_query`, `cart.line_items` — but a
 * flat key that literally contains a dot is also legal, so that spelling is
 * tried first and an app relying on it keeps working. Only then is the key
 * walked as a path.
 */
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

export function updateArrayRange(
  rangeId: string,
  itemsArray: any[],
  initFn?: Function,
): void {
  const activeRegistry = (window as any).Aether?._rangeRegistry;
  if (!activeRegistry) return;

  const stateKey = rangeId.split(':')[0].replace(/^state\./, '');
  const unprefixedKey = stateKey.replace(
    /^(?:storage|session|entity_sets)\./,
    '',
  );
  const entry =
    activeRegistry.get(rangeId) ||
    activeRegistry.get(stateKey) ||
    (unprefixedKey !== stateKey
      ? activeRegistry.get(unprefixedKey)
      : activeRegistry.get(`storage.${stateKey}`) ||
        activeRegistry.get(`session.${stateKey}`));
  if (!entry) return;

  const boundaries: RangeBoundary[] = Array.isArray(entry) ? entry : [entry];

  for (const boundary of boundaries) {
    if (!boundary?.start || !boundary.end) continue;
    const rangeKey = (boundary as any).id || rangeId || stateKey;
    const templateEl =
      boundary.templateEl ||
      findRangeTemplate(boundary.start, rangeKey, stateKey);
    if (!templateEl) continue;

    const visibleItems =
      Array.isArray(itemsArray) && rangePatchingPlugin.applyItemFilter
        ? rangePatchingPlugin.applyItemFilter(itemsArray, templateEl)
        : itemsArray;

    const targetLen = rangePatchingPlugin.prepareRangeUpdate
      ? rangePatchingPlugin.prepareRangeUpdate(
          boundary,
          templateEl,
          visibleItems,
          rangeKey,
        )
      : Array.isArray(visibleItems)
        ? visibleItems.length
        : 0;
    if (targetLen < 0) continue;

    if (!Array.isArray(visibleItems) || targetLen === 0) {
      const range = document.createRange();
      range.setStartAfter(boundary.start!);
      range.setEndBefore(boundary.end!);
      range.deleteContents();
      boundary.keyMap?.clear();
    } else if (templateEl.content.children.length === 1) {
      const existingItems = getItemElementsInRange(boundary);
      const ctx = getBindingContext();
      const plan = getTemplatePlan(templateEl);
      const keyMap = (boundary.keyMap ??= new Map<
        string | number,
        HTMLElement
      >());
      if (plan.equalityKeyStateKeys.size > 0) {
        const lastMap = (boundary.lastExternalValues ??= new Map<
          string,
          unknown
        >());
        for (const extKey of plan.equalityKeyStateKeys) {
          lastMap.set(extKey, readStateKey(extKey));
        }
      }

      if (existingItems.length === 0) {
        keyMap.clear();
        boundary.end.parentNode?.insertBefore(
          instantiateItemRange(templateEl, visibleItems, 0, targetLen, keyMap),
          boundary.end,
        );
      } else {
        const firstNewKey = extractItemKey(visibleItems[0], plan.keyProp);
        if (firstNewKey !== null) {
          reconcileKeyedRange(
            boundary,
            templateEl,
            plan,
            ctx,
            existingItems,
            visibleItems,
            targetLen,
            keyMap,
          );
        } else {
          const commonLen = Math.min(existingItems.length, targetLen);
          const sharedRowProps =
            ctx && commonLen > 0
              ? makeRowProps(ctx, plan.itemVar, plan.indexVar, undefined, 0)
              : null;

          for (let i = 0; i < commonLen; i++) {
            updateItemElementInPlace(
              existingItems[i],
              templateEl,
              visibleItems[i],
              i,
              boundary.start,
              ctx,
              plan,
              sharedRowProps,
              keyMap,
            );
          }

          if (targetLen > existingItems.length) {
            boundary.end.parentNode?.insertBefore(
              instantiateItemRange(
                templateEl,
                visibleItems,
                existingItems.length,
                targetLen,
                keyMap,
              ),
              boundary.end,
            );
          } else if (targetLen < existingItems.length) {
            const lastKept = existingItems[targetLen - 1];
            while (
              lastKept.nextSibling &&
              lastKept.nextSibling !== boundary.end
            ) {
              lastKept.parentNode?.removeChild(lastKept.nextSibling);
            }
          }
        }
      }
    } else {
      const range = document.createRange();
      range.setStartAfter(boundary.start!);
      range.setEndBefore(boundary.end!);
      range.deleteContents();
      boundary.keyMap?.clear();
      range.insertNode(
        instantiateItemRange(templateEl, visibleItems, 0, targetLen),
      );
    }

    rangePatchingPlugin.updateEmptyState?.(
      rangeKey,
      !Array.isArray(visibleItems) || visibleItems.length === 0,
      boundary,
    );
    boundary.onWindowChange?.(boundary);
  }
}

/**
 * Marks the entries of a longest strictly increasing subsequence of `seq`,
 * ignoring negative entries (rows with no old match), in O(n log n).
 */
export function longestIncreasingRun(seq: Int32Array): Uint8Array {
  const n = seq.length;
  const marks = new Uint8Array(n);
  // tails[l] = index in `seq` of the smallest tail of an increasing run of
  // length l + 1; prev[i] = the entry before `i` in its best run.
  const tails = new Int32Array(n);
  const prev = new Int32Array(n);
  let len = 0;
  for (let i = 0; i < n; i++) {
    const v = seq[i];
    if (v < 0) continue;
    let lo = 0;
    let hi = len;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (seq[tails[mid]] < v) lo = mid + 1;
      else hi = mid;
    }
    prev[i] = lo > 0 ? tails[lo - 1] : -1;
    tails[lo] = i;
    if (lo === len) len++;
  }
  for (let i = len > 0 ? tails[len - 1] : -1; i >= 0; i = prev[i]) {
    marks[i] = 1;
  }
  return marks;
}

function reconcileKeyedRange(
  boundary: RangeBoundary,
  templateEl: HTMLTemplateElement,
  plan: TemplatePlan,
  ctx: BindingContext | null,
  existingItems: HTMLElement[],
  visibleItems: any[],
  targetLen: number,
  keyMap: Map<string | number, HTMLElement>,
): void {
  const parent = boundary.end?.parentNode;
  if (!parent) return;

  const getOldKey = (idx: number): string | number | null => {
    const el = existingItems[idx] as any;
    if (el.__aeItemKey !== undefined) {
      return el.__aeItemKey as string | number | null;
    }
    const k = extractItemKey(el[AE.EXPANDO_ITEM_DATA], plan.keyProp);
    el.__aeItemKey = k;
    return k;
  };

  const sharedRowProps = ctx
    ? makeRowProps(ctx, plan.itemVar, plan.indexVar, undefined, 0)
    : null;
  const patchOld = (
    el: HTMLElement,
    idx: number,
    key: string | number | null,
  ) =>
    updateItemElementInPlace(
      el,
      templateEl,
      visibleItems[idx],
      idx,
      boundary.start,
      ctx,
      plan,
      sharedRowProps,
      keyMap,
      key,
    );

  let oldStartIdx = 0;
  let oldEndIdx = existingItems.length - 1;
  let newStartIdx = 0;
  let newEndIdx = targetLen - 1;
  let suffixHeadNode: Node = boundary.end!;

  while (oldStartIdx <= oldEndIdx && newStartIdx <= newEndIdx) {
    const oldStartEl = existingItems[oldStartIdx] as any;
    const newStartItem = visibleItems[newStartIdx];
    if (
      newStartItem !== undefined &&
      oldStartEl[AE.EXPANDO_ITEM_DATA] === newStartItem &&
      (!plan.indexVar || oldStartEl.__aeItemIndex === newStartIdx)
    ) {
      if (oldStartEl.__aeItemIndex !== newStartIdx) {
        oldStartEl.__aeItemIndex = newStartIdx;
      }
      oldStartIdx++;
      newStartIdx++;
      continue;
    }

    const oldStartKey = getOldKey(oldStartIdx);
    const newStartKey = extractItemKey(newStartItem, plan.keyProp);
    if (oldStartKey !== null && oldStartKey === newStartKey) {
      patchOld(existingItems[oldStartIdx], newStartIdx, newStartKey);
      oldStartIdx++;
      newStartIdx++;
      continue;
    }

    const oldEndEl = existingItems[oldEndIdx] as any;
    const newEndItem = visibleItems[newEndIdx];
    if (
      newEndItem !== undefined &&
      oldEndEl[AE.EXPANDO_ITEM_DATA] === newEndItem &&
      (!plan.indexVar || oldEndEl.__aeItemIndex === newEndIdx)
    ) {
      if (oldEndEl.__aeItemIndex !== newEndIdx) {
        oldEndEl.__aeItemIndex = newEndIdx;
      }
      suffixHeadNode = existingItems[oldEndIdx];
      oldEndIdx--;
      newEndIdx--;
      continue;
    }

    const oldEndKey = getOldKey(oldEndIdx);
    const newEndKey = extractItemKey(newEndItem, plan.keyProp);
    if (oldEndKey !== null && oldEndKey === newEndKey) {
      patchOld(existingItems[oldEndIdx], newEndIdx, newEndKey);
      suffixHeadNode = existingItems[oldEndIdx];
      oldEndIdx--;
      newEndIdx--;
      continue;
    }

    if (
      oldStartKey !== null &&
      oldEndKey !== null &&
      oldStartKey === newEndKey &&
      oldEndKey === newStartKey
    ) {
      const startEl = existingItems[oldStartIdx];
      const endEl = existingItems[oldEndIdx];
      const afterEnd = endEl.nextSibling;
      parent.insertBefore(endEl, startEl);
      parent.insertBefore(startEl, afterEnd);
      patchOld(endEl, newStartIdx, newStartKey);
      patchOld(startEl, newEndIdx, newEndKey);
      suffixHeadNode = startEl;
      oldStartIdx++;
      newStartIdx++;
      oldEndIdx--;
      newEndIdx--;
      continue;
    }

    if (oldStartKey !== null && oldStartKey === newEndKey) {
      const startEl = existingItems[oldStartIdx];
      parent.insertBefore(startEl, existingItems[oldEndIdx].nextSibling);
      patchOld(startEl, newEndIdx, newEndKey);
      suffixHeadNode = startEl;
      oldStartIdx++;
      newEndIdx--;
      continue;
    }

    if (oldEndKey !== null && oldEndKey === newStartKey) {
      const endEl = existingItems[oldEndIdx];
      parent.insertBefore(endEl, existingItems[oldStartIdx]);
      patchOld(endEl, newStartIdx, newStartKey);
      oldEndIdx--;
      newStartIdx++;
      continue;
    }

    break;
  }

  if (oldStartIdx > oldEndIdx) {
    if (newStartIdx <= newEndIdx) {
      parent.insertBefore(
        instantiateItemRange(
          templateEl,
          visibleItems,
          newStartIdx,
          newEndIdx + 1,
          keyMap,
        ),
        suffixHeadNode,
      );
    }
    return;
  }

  const dropOld = (i: number): void => {
    const el = existingItems[i];
    if (keyMap.size > 0) {
      const k = getOldKey(i);
      if (k !== null && keyMap.get(k) === el) keyMap.delete(k);
    }
    parent.removeChild(el);
  };

  if (newStartIdx > newEndIdx) {
    for (let i = oldStartIdx; i <= oldEndIdx; i++) dropOld(i);
    return;
  }

  const oldIdxByKey = new Map<string | number, number>();
  for (let i = oldStartIdx; i <= oldEndIdx; i++) {
    const k = getOldKey(i);
    if (k !== null) oldIdxByKey.set(k, i);
  }

  const newSpan = newEndIdx - newStartIdx + 1;
  const newKeys = new Array<string | number | null>(newSpan);
  let reuseCount = 0;
  for (let offset = 0; offset < newSpan; offset++) {
    const k = extractItemKey(visibleItems[newStartIdx + offset], plan.keyProp);
    newKeys[offset] = k;
    if (k !== null && oldIdxByKey.has(k)) {
      reuseCount++;
    }
  }

  const activeEl =
    typeof document !== 'undefined' &&
    document.activeElement &&
    document.activeElement !== document.body &&
    parent.contains(document.activeElement)
      ? document.activeElement
      : null;

  if (reuseCount === 0 && !plan.recyclable) {
    // No old row survives and rows hold state their bindings do not own:
    // replace the range outright, as a keyed list must, in one batch.
    if (
      keyMap.size > 0 &&
      oldStartIdx === 0 &&
      oldEndIdx === existingItems.length - 1
    ) {
      keyMap.clear();
    }
    for (let i = oldStartIdx; i <= oldEndIdx; i++) dropOld(i);
    parent.insertBefore(
      instantiateItemRange(
        templateEl,
        visibleItems,
        newStartIdx,
        newEndIdx + 1,
        keyMap,
      ),
      suffixHeadNode,
    );
    return;
  }

  if (reuseCount === 0 && !activeEl) {
    const oldSpan = oldEndIdx - oldStartIdx + 1;
    const commonSpan = Math.min(oldSpan, newSpan);
    if (
      keyMap.size > 0 &&
      oldStartIdx === 0 &&
      oldEndIdx === existingItems.length - 1
    ) {
      keyMap.clear();
    }
    for (let offset = 0; offset < commonSpan; offset++) {
      patchOld(
        existingItems[oldStartIdx + offset],
        newStartIdx + offset,
        newKeys[offset],
      );
    }
    if (newSpan > oldSpan) {
      parent.insertBefore(
        instantiateItemRange(
          templateEl,
          visibleItems,
          newStartIdx + commonSpan,
          newEndIdx + 1,
          keyMap,
        ),
        suffixHeadNode,
      );
    } else if (oldSpan > newSpan) {
      for (let i = oldStartIdx + commonSpan; i <= oldEndIdx; i++) dropOld(i);
    }
    return;
  }

  const usedOld = new Uint8Array(existingItems.length);
  const matchedOldIndices = new Int32Array(newSpan);
  for (let offset = 0; offset < newSpan; offset++) {
    const k = newKeys[offset];
    const matchedOldIdx = k !== null ? oldIdxByKey.get(k) : undefined;
    if (matchedOldIdx !== undefined && !usedOld[matchedOldIdx]) {
      usedOld[matchedOldIdx] = 1;
      matchedOldIndices[offset] = matchedOldIdx;
    } else {
      matchedOldIndices[offset] = -1;
    }
  }
  // Rows whose old positions already run in the new order stay where they
  // are; only the others move. Keeping the longest such run makes the number
  // of DOM moves minimal, so moving one row far (plus any other change) costs
  // one `insertBefore`, not one for every row it passed.
  const stays = longestIncreasingRun(matchedOldIndices);

  let recycleCursor = oldEndIdx;
  let refNode: Node = suffixHeadNode;

  for (let offset = newSpan - 1; offset >= 0; offset--) {
    const i = newStartIdx + offset;
    const itemData = visibleItems[i];
    const k = newKeys[offset];
    let targetOldIdx = matchedOldIndices[offset];
    if (targetOldIdx < 0 && plan.recyclable) {
      while (recycleCursor >= oldStartIdx) {
        const candidateIdx = recycleCursor--;
        if (
          !usedOld[candidateIdx] &&
          (!activeEl || !existingItems[candidateIdx].contains(activeEl))
        ) {
          usedOld[candidateIdx] = 1;
          targetOldIdx = candidateIdx;
          break;
        }
      }
    }
    if (targetOldIdx >= 0) {
      const el = existingItems[targetOldIdx];
      if (!stays[offset] && el.nextSibling !== refNode) {
        parent.insertBefore(el, refNode);
      }
      patchOld(el, i, k);
      refNode = el;
    } else {
      const frag = instantiateItemRange(
        templateEl,
        visibleItems,
        i,
        i + 1,
        keyMap,
      );
      const newEl = frag.firstElementChild as HTMLElement | null;
      parent.insertBefore(frag, refNode);
      if (newEl) refNode = newEl;
    }
  }

  for (let i = oldStartIdx; i <= oldEndIdx; i++) {
    if (!usedOld[i]) dropOld(i);
  }
}

/** The rows of `boundary`'s list that pass its filter, from live state. */
function currentVisibleItems(boundary: RangeBoundary): any[] {
  const tpl = boundary.templateEl;
  const items = readStateKey(boundary.stateKey ?? '');
  if (!tpl || !Array.isArray(items)) return [];
  return rangePatchingPlugin.applyItemFilter
    ? rangePatchingPlugin.applyItemFilter(items, tpl)
    : items;
}

function allBoundaries(): RangeBoundary[] {
  const out: RangeBoundary[] = [];
  for (const entry of getRangeRegistry().values()) {
    for (const b of Array.isArray(entry) ? entry : [entry]) {
      if (b?.start?.isConnected) out.push(b);
    }
  }
  return out;
}

function findBoundaryForRow(rowEl: Element): RangeBoundary | undefined {
  const boundaries = (
    rowEl.parentNode as {__aeBoundaries?: RangeBoundary[]} | null
  )?.__aeBoundaries;
  if (!boundaries?.length) return undefined;
  if (
    boundaries.length === 1 &&
    !boundaries[0].start?.previousElementSibling?.previousElementSibling &&
    !boundaries[0].end?.nextElementSibling
  ) {
    return boundaries[0];
  }
  for (const b of boundaries) {
    if (
      b.start &&
      b.end &&
      b.start.compareDocumentPosition(rowEl) &
        Node.DOCUMENT_POSITION_FOLLOWING &&
      b.end.compareDocumentPosition(rowEl) & Node.DOCUMENT_POSITION_PRECEDING
    ) {
      return b;
    }
  }
  return undefined;
}

function findItemRow(node: Node | null): HTMLElement | null {
  for (
    let cur = (
      node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement
    ) as HTMLElement | null;
    cur;
    cur = cur.parentElement
  ) {
    if (
      (cur as unknown as {__aeItemIndex?: unknown}).__aeItemIndex !==
        undefined ||
      cur.hasAttribute(AE.ATTR_ITEM) ||
      (cur.tagName !== 'TEMPLATE' && findBoundaryForRow(cur))
    ) {
      return cur;
    }
  }
  return null;
}

function resolveRepeaterClick(
  target: HTMLElement | null,
  fallback: HTMLElement | null,
): HTMLElement | null {
  if (!target) return fallback;
  const rowEl = findItemRow(target);
  if (!rowEl || (fallback && rowEl.contains(fallback))) return fallback;
  const tplRoot =
    findBoundaryForRow(rowEl)?.templateEl?.content.firstElementChild;
  if (!tplRoot) return fallback;
  const path: number[] = [];
  for (
    let cur: HTMLElement | null = target;
    cur && cur !== rowEl;
    cur = cur.parentElement
  ) {
    let idx = 0;
    for (let p = cur.previousElementSibling; p; p = p.previousElementSibling) {
      idx++;
    }
    path.push(idx);
  }
  let rCur: HTMLElement = rowEl;
  let tCur: Element | null = tplRoot;
  let hit: HTMLElement | null = null;
  for (let i = path.length; i >= 0 && tCur; i--) {
    const click = tCur.getAttribute(AE.ATTR_CLICK);
    const to = tCur.getAttribute(AE.ATTR_TO);
    if (click) rCur.setAttribute(AE.ATTR_CLICK, click);
    if (to) rCur.setAttribute(AE.ATTR_TO, to);
    if (click || to) hit = rCur;
    if (i > 0) {
      const step = path[i - 1];
      rCur = rCur.children[step] as HTMLElement;
      tCur = tCur.children[step] ?? null;
    }
  }
  return hit ?? fallback;
}

/**
 * The list index a server-rendered row stands for, NaN when it has none.
 */
function ssrItemIndex(el: Element): number {
  const raw = el.getAttribute(AE.ATTR_ITEM);
  if (raw !== null && raw !== '') return Number(raw);
  if (raw === null && !findBoundaryForRow(el)) return Number.NaN;
  let steps = 1;
  for (let n = el.previousSibling; n; n = n.previousSibling) {
    if (n.nodeType === Node.COMMENT_NODE) {
      const d = (n as Comment).data;
      if (d.startsWith(AE.ATTR_R + ':') || d.startsWith(AE.ATTR_RS)) break;
      continue;
    }
    if (n.nodeType !== Node.ELEMENT_NODE) continue;
    const seeded = (n as unknown as {__aeItemIndex?: unknown}).__aeItemIndex;
    if (typeof seeded === 'number') return seeded + steps;
    const prev = (n as Element).getAttribute(AE.ATTR_ITEM);
    if (prev !== null && prev !== '') return Number(prev) + steps;
    steps++;
  }
  return steps - 1;
}

/**
 * The first server-rendered element of `boundary` that stands for list index
 * `index` (see `ssrItemIndex`), walking the range once.
 */
function ssrRowAt(boundary: RangeBoundary, index: number): HTMLElement | null {
  let at = -1;
  for (
    let n = boundary.start?.nextSibling ?? null;
    n && n !== boundary.end;
    n = n.nextSibling
  ) {
    if (n.nodeType !== Node.ELEMENT_NODE) continue;
    const raw = (n as Element).getAttribute(AE.ATTR_ITEM);
    at = raw !== null && raw !== '' ? Number(raw) : at + 1;
    if (at === index) return n as HTMLElement;
  }
  return null;
}

/** Lazily seeds expandos for a single SSR-rendered row when interacted with. */
export function seedHydratedItem(itemEl: HTMLElement): void {
  const rowRec = itemEl as unknown as Record<string, unknown>;
  if (rowRec[AE.EXPANDO_ITEM_DATA] !== undefined) return;
  const boundary = findBoundaryForRow(itemEl);
  if (!boundary?.templateEl) return;
  const seededIdx = rowRec.__aeItemIndex;
  const idx = typeof seededIdx === 'number' ? seededIdx : ssrItemIndex(itemEl);
  if (!Number.isFinite(idx) || idx < 0) return;
  const plan = getTemplatePlan(boundary.templateEl);
  const {itemVar, indexVar, keyProp} = plan;
  rowRec.__aeItemIndex = idx;
  if (itemVar) rowRec[AE.EXPANDO_ITEM_AS] = itemVar;
  if (indexVar) rowRec[AE.EXPANDO_ITEM_INDEX_AS] = indexVar;
  const visible = boundary.ssrItems ?? currentVisibleItems(boundary);
  if (idx < visible.length) {
    const itemData = visible[idx];
    rowRec[AE.EXPANDO_ITEM_DATA] = itemData;
    const itemKey = extractItemKey(itemData, keyProp);
    rowRec.__aeItemKey = itemKey;
    if (itemKey !== null) {
      const keyMap = (boundary.keyMap ??= new Map<
        string | number,
        HTMLElement
      >());
      keyMap.set(itemKey, itemEl);
    }
  }
}

/**
 * Snapshots initial SSR range state without walking DOM row elements;
 * row expandos are seeded lazily on interaction or range reconciliation.
 */
function seedHydratedRanges(): void {
  const liveState =
    (window as any).Aether?._liveState ?? (window as any).Aether?.state;
  for (const b of allBoundaries()) {
    const tpl = b.templateEl;
    if (!tpl || tpl.content.children.length !== 1 || b.ssrSeeded) continue;
    const visible = currentVisibleItems(b);
    if (visible.length > 0 && !b.ssrItems) b.ssrItems = visible.slice();
    if (liveState && typeof liveState === 'object') {
      const lastMap = (b.lastExternalValues ??= new Map<string, unknown>());
      for (const [k, v] of Object.entries(liveState)) {
        if (!Array.isArray(v) && !lastMap.has(k)) lastMap.set(k, v);
      }
    }
  }
}

function rebindRowElement(
  rowEl: HTMLElement,
  plan: TemplatePlan,
  ctx: BindingContext,
  sharedRowProps: Record<string, any>,
): void {
  const rowRec = rowEl as unknown as Record<string, unknown>;
  if (rowRec[AE.EXPANDO_ITEM_DATA] === undefined) {
    seedHydratedItem(rowEl);
  }
  const itemData = rowRec[AE.EXPANDO_ITEM_DATA];
  const seededIdx = (rowEl as any).__aeItemIndex;
  const itemIndex =
    typeof seededIdx === 'number' ? seededIdx : ssrItemIndex(rowEl) || 0;
  let slots = (rowEl as any).__aeItemBindings as ItemBindingSlot[] | undefined;
  if (!slots) {
    slots =
      (plan.singleRootIdx >= 0
        ? resolvePlanSlots(plan, rowEl, plan.singleRootIdx)
        : null) ?? [];
    (rowEl as any).__aeItemBindings = slots;
  }
  applyItemBindings(
    slots,
    updateRowProps(
      sharedRowProps,
      plan.itemVar,
      plan.indexVar,
      itemData,
      itemIndex,
    ),
    ctx,
  );
}

/**
 * Re-evaluates repeater row bindings that depend on an external scalar state
 * key (`stateKey`). When the binding is an equality test against the row's key
 * (`row.id == selected_id`), only the previous and next matching rows are
 * updated via `boundary.keyMap` ($O(1)$).
 */
export function updateRangesForStateKey(
  stateKey: string,
  nextValue?: unknown,
): void {
  if (!stateKey) return;
  const normalizedKey = stateKey
    .replace(/^state\./, '')
    .replace(/^props\./, '')
    .split('.')[0];
  if (!normalizedKey) return;

  let ctx: BindingContext | null | undefined;
  for (const b of allBoundaries()) {
    const tpl = b.templateEl;
    if (!tpl || tpl.content.children.length !== 1) continue;
    const plan = getTemplatePlan(tpl);
    if (!plan.externalKeys.has(normalizedKey)) continue;

    if (ctx === undefined) ctx = getBindingContext();
    if (!ctx) return;
    const sharedRowProps = makeRowProps(
      ctx,
      plan.itemVar,
      plan.indexVar,
      undefined,
      0,
    );

    if (plan.equalityKeyStateKeys.has(normalizedKey)) {
      const lastMap = (b.lastExternalValues ??= new Map<string, unknown>());
      const prevVal = lastMap.get(normalizedKey);
      const currVal =
        nextValue !== undefined ? nextValue : readStateKey(normalizedKey);
      lastMap.set(normalizedKey, currVal);
      if (prevVal !== undefined && Object.is(prevVal, currVal)) continue;

      const toKey = (v: unknown) =>
        v == null
          ? null
          : typeof v === 'string' || typeof v === 'number'
            ? v
            : String(v);
      const prevKey = toKey(prevVal);
      const nextKey = toKey(currVal);

      const resolveRowByKey = (
        targetKey: string | number | null,
      ): HTMLElement | undefined => {
        if (targetKey === null) return undefined;
        let keyMap = b.keyMap;
        if (b.ssrSeeded && (!keyMap || keyMap.size === 0)) {
          keyMap = b.keyMap ??= new Map<string | number, HTMLElement>();
          for (
            let n = b.start?.nextSibling ?? null;
            n && n !== b.end;
            n = n.nextSibling
          ) {
            if (n.nodeType === Node.ELEMENT_NODE) {
              const el = n as HTMLElement;
              const rec = el as any;
              const k =
                rec.__aeItemKey !== undefined
                  ? (rec.__aeItemKey as string | number | null)
                  : extractItemKey(rec[AE.EXPANDO_ITEM_DATA], plan.keyProp);
              rec.__aeItemKey = k;
              if (k !== null) {
                keyMap.set(k, el);
              }
            }
          }
        }
        const cached =
          keyMap?.get(targetKey) ??
          (typeof targetKey === 'number'
            ? keyMap?.get(String(targetKey))
            : typeof targetKey === 'string' && targetKey !== ''
              ? keyMap?.get(Number(targetKey))
              : undefined);
        if (cached && cached.isConnected) return cached;
        if (!b.ssrSeeded) {
          const targetStr = String(targetKey);
          const visible = b.ssrItems ?? currentVisibleItems(b);
          const limit =
            b.windowSize !== undefined
              ? Math.min(visible.length, b.windowSize)
              : visible.length;
          for (let i = 0; i < limit; i++) {
            const k = extractItemKey(visible[i], plan.keyProp);
            if (k !== null && (k === targetKey || String(k) === targetStr)) {
              const el = ssrRowAt(b, i);
              if (el) {
                seedHydratedItem(el);
                return el;
              }
              break;
            }
          }
        }
        return undefined;
      };

      if (prevKey !== null && prevKey !== nextKey) {
        const prevEl = resolveRowByKey(prevKey);
        if (prevEl && prevEl.isConnected) {
          rebindRowElement(prevEl, plan, ctx, sharedRowProps);
        }
      }
      if (nextKey !== null) {
        const nextEl = resolveRowByKey(nextKey);
        if (nextEl && nextEl.isConnected) {
          rebindRowElement(nextEl, plan, ctx, sharedRowProps);
        }
      }
      continue;
    }

    const rows = getItemElementsInRange(b);
    for (let i = 0; i < rows.length; i++) {
      rebindRowElement(rows[i], plan, ctx, sharedRowProps);
    }
  }
}

/**
 * The props a binding or handler evaluated outside a row update reads inside
 * the list row `element` is in: the row's loop variables (`ae-as`,
 * `ae-index-as`) as own properties over `stateObj`. Undefined outside a row.
 * The kernel's `evalExpr` calls it as `Aether._itemScope`.
 */
function itemScope(
  element: Node,
  stateObj: Record<string, unknown>,
): Record<string, unknown> | undefined {
  const itemEl = findItemRow(element);
  if (!itemEl) return undefined;
  const rec = itemEl as unknown as Record<string, unknown>;
  if (rec[AE.EXPANDO_ITEM_DATA] === undefined) seedHydratedItem(itemEl);
  const itemIdx =
    typeof rec.__aeItemIndex === 'number'
      ? rec.__aeItemIndex
      : ssrItemIndex(itemEl);
  if (Number.isNaN(itemIdx)) return undefined;
  const itemVar =
    (rec[AE.EXPANDO_ITEM_AS] as string) || itemEl.getAttribute(AE.ATTR_AS);
  const indexVar =
    (rec[AE.EXPANDO_ITEM_INDEX_AS] as string) ||
    itemEl.getAttribute(AE.ATTR_INDEX_AS);
  const props = Object.create(stateObj);
  const own = (key: string, value: unknown) =>
    Object.defineProperty(props, key, {
      value,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  if (itemVar) own(itemVar, rec[AE.EXPANDO_ITEM_DATA]);
  if (indexVar) own(indexVar, itemIdx);
  return props;
}

const rangePatchingPlugin: Record<string, any> = {
  name: 'range_patching',
  claims: {
    [AE.ATTR_R]: claimRangeStart,
    [AE.ATTR_RS]: claimRangeStart,
    [`/${AE.ATTR_R}`]: claimRangeEnd,
    [AE.ATTR_RE]: claimRangeEnd,
  },
  hydrate: () => {
    pruneRangeRegistry();
    seedHydratedRanges();
  },
  seedHydratedItem,
  updateArrayRange,
  updateRangesForStateKey,
  getItemElementsInRange,
  instantiateItemRange,
  instantiateItemTemplate,
  instantiateFromPlan,
  updateItemElementInPlace,
  getTemplatePlan,
  makeRowProps,
  getBindingContext,
  currentVisibleItems,
  allBoundaries,
};

if (typeof window !== 'undefined') {
  getRangeRegistry();
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  const existing = win.AetherPlugins.range_patching;
  if (existing && typeof existing === 'object') {
    Object.assign(rangePatchingPlugin, existing, rangePatchingPlugin);
  }
  win.Aether._itemScope = itemScope;
  win.Aether._itemRow = findItemRow;
  win.Aether._resolveClick = resolveRepeaterClick;
  win.AetherPlugins.range_patching = rangePatchingPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('range_patching', rangePatchingPlugin);
  }
}
