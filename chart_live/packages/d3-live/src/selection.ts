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

/** Virtual-SVG Selection & data-join engine (`select`, `selectAll`, `join`, `axis*`). */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {SafeMap} from './safe-collections';
import {type EventHandlerFn, matchesSelector, VDocument, VNode} from './vdom';

export class EnterPlaceholder {
  readonly ownerDocument: VDocument;
  readonly _parent: VNode;
  __data__: unknown;
  _next: VNode | null = null;

  constructor(parent: VNode, datum: unknown) {
    this.ownerDocument = parent.ownerDocument;
    this._parent = parent;
    this.__data__ = datum;
  }

  appendChild(child: VNode): VNode {
    return this._parent.insertBefore(child, this._next);
  }

  insertBefore(child: VNode, ref: VNode | null): VNode {
    return this._parent.insertBefore(child, ref ?? this._next);
  }

  querySelector(selector: string): VNode | null {
    return this._parent.querySelector(selector);
  }

  querySelectorAll(selector: string): VNode[] {
    return this._parent.querySelectorAll(selector);
  }
}

export type GroupList = Array<VNode | EnterPlaceholder | null | undefined>;

type TransitionFactoryHook = (sel: Selection, name?: string) => unknown;
let transitionHook: TransitionFactoryHook | null = null;

export function registerTransitionHook(hook: TransitionFactoryHook, interrupt?: (node: VNode, name?: string) => void): void {
  transitionHook = hook;
  if (interrupt) interruptHook = interrupt;
}

let interruptHook: ((node: VNode, name?: string) => void) | null = null;

let activeDefaultDoc: VDocument | null = null;

export function setActiveDocument(doc: VDocument | null): void {
  activeDefaultDoc = doc;
}

export function getActiveDocument(): VDocument {
  if (!activeDefaultDoc) {
    activeDefaultDoc = new VDocument(360, 240);
  }
  return activeDefaultDoc;
}

export class Selection {
  readonly _groups: GroupList[];
  readonly _parents: VNode[];
  private _enterGroups: GroupList[] | null = null;
  private _exitGroups: GroupList[] | null = null;

  constructor(groups: GroupList[], parents: VNode[]) {
    this._groups = groups;
    this._parents = parents;
  }

  select(
    selectorOrFn:
      | string
      | ((
          this: VNode,
          d: unknown,
          i: number,
          group: GroupList,
        ) => VNode | null),
  ): Selection {
    const fn =
      typeof selectorOrFn === 'function'
        ? selectorOrFn
        : function selectByCss(this: VNode): VNode | null {
            return this.querySelector(selectorOrFn);
          };
    const subGroups: GroupList[] = new Array(this._groups.length);
    for (let j = 0; j < this._groups.length; j++) {
      const grp = this._groups[j];
      const out: GroupList = new Array(grp.length);
      for (let i = 0; i < grp.length; i++) {
        const slot = grp[i];
        if (slot instanceof VNode) {
          const found = fn.call(slot, slot.__data__, i, grp);
          if (found) {
            if (slot.__data__ !== undefined && found.__data__ === undefined) {
              found.__data__ = slot.__data__;
            }
            out[i] = found;
          }
        }
      }
      subGroups[j] = out;
    }
    return new Selection(subGroups, this._parents);
  }

  selectAll(
    selectorOrFn?:
      | string
      | null
      | ((
          this: VNode,
          d: unknown,
          i: number,
          group: GroupList,
        ) => Iterable<VNode>),
  ): Selection {
    const subGroups: GroupList[] = [];
    const parents: VNode[] = [];
    const fn =
      selectorOrFn == null
        ? () => []
        : typeof selectorOrFn === 'function'
          ? selectorOrFn
          : function selectAllByCss(this: VNode): VNode[] {
              return this.querySelectorAll(selectorOrFn);
            };
    for (const grp of this._groups) {
      for (let i = 0; i < grp.length; i++) {
        const slot = grp[i];
        if (slot instanceof VNode) {
          subGroups.push(Array.from(fn.call(slot, slot.__data__, i, grp)));
          parents.push(slot);
        }
      }
    }
    return new Selection(subGroups, parents);
  }

  selectChild(
    match?:
      | string
      | ((child: VNode, i: number, children: readonly VNode[]) => boolean),
  ): Selection {
    return this.select(function findDirectChild(this: VNode) {
      for (let i = 0; i < this.children.length; i++) {
        const ch = this.children[i];
        if (!match) return ch;
        if (
          typeof match === 'string'
            ? matchesSelector(ch, match)
            : match(ch, i, this.children)
        ) {
          return ch;
        }
      }
      return null;
    });
  }

  selectChildren(
    match?:
      | string
      | ((child: VNode, i: number, children: readonly VNode[]) => boolean),
  ): Selection {
    return this.selectAll(function findDirectChildren(this: VNode) {
      if (!match) return this.children.slice();
      return this.children.filter((ch, i) =>
        typeof match === 'string'
          ? matchesSelector(ch, match)
          : match(ch, i, this.children),
      );
    });
  }

  filter(
    match:
      | string
      | ((this: VNode, d: unknown, i: number, group: GroupList) => boolean),
  ): Selection {
    const pred =
      typeof match === 'function'
        ? match
        : function filterCss(this: VNode): boolean {
            return matchesSelector(this, match);
          };
    const subGroups: GroupList[] = this._groups.map((grp) => {
      const kept: GroupList = [];
      for (let i = 0; i < grp.length; i++) {
        const slot = grp[i];
        if (slot instanceof VNode && pred.call(slot, slot.__data__, i, grp)) {
          kept.push(slot);
        }
      }
      return kept;
    });
    return new Selection(subGroups, this._parents);
  }

  data(
    values?:
      | Iterable<unknown>
      | ((
          this: VNode,
          d: unknown,
          i: number,
          parents: VNode[],
        ) => Iterable<unknown>),
    keyFn?: (
      this: VNode | VNode[],
      d: unknown,
      i: number,
      arr: unknown[],
    ) => unknown,
  ): Selection | unknown[] {
    if (values === undefined) {
      return this.nodes().map((n) => n.__data__);
    }
    const bindValues = typeof values === 'function' ? values : () => values;
    const m = this._parents.length;
    const updateGroups: GroupList[] = new Array(m);
    const enterGroups: GroupList[] = new Array(m);
    const exitGroups: GroupList[] = new Array(m);

    for (let j = 0; j < m; j++) {
      const parent = this._parents[j];
      const group = this._groups[j];
      const dataArr = Array.from(
        bindValues.call(parent, parent.__data__, j, this._parents),
      );
      const dataLen = dataArr.length;
      const groupLen = group.length;
      const enter: GroupList = new Array(dataLen);
      const update: GroupList = new Array(dataLen);
      const exit: GroupList = new Array(groupLen);

      if (keyFn) {
        const nodeByKey = new SafeMap<string, VNode>();
        const keyVals = new Array<string>(groupLen);
        for (let i = 0; i < groupLen; i++) {
          const slot = group[i];
          if (slot instanceof VNode) {
            const k = `$${String(keyFn.call(slot, slot.__data__, i, group as unknown[]))}`;
            if (nodeByKey.has(k)) {
              exit[i] = slot;
            } else {
              nodeByKey.set(k, slot);
            }
            keyVals[i] = k;
          }
        }
        for (let i = 0; i < dataLen; i++) {
          const k = `$${String(keyFn.call(parent, dataArr[i], i, dataArr))}`;
          const existing = nodeByKey.get(k);
          if (existing) {
            update[i] = existing;
            existing.__data__ = dataArr[i];
            nodeByKey.delete(k);
          } else {
            enter[i] = new EnterPlaceholder(parent, dataArr[i]);
          }
        }
        for (let i = 0; i < groupLen; i++) {
          const slot = group[i];
          if (slot instanceof VNode && nodeByKey.get(keyVals[i]) === slot) {
            exit[i] = slot;
          }
        }
      } else {
        const shared = Math.min(groupLen, dataLen);
        for (let i = 0; i < shared; i++) {
          const slot = group[i];
          if (slot instanceof VNode) {
            update[i] = slot;
            slot.__data__ = dataArr[i];
          } else {
            enter[i] = new EnterPlaceholder(parent, dataArr[i]);
          }
        }
        for (let i = shared; i < dataLen; i++) {
          enter[i] = new EnterPlaceholder(parent, dataArr[i]);
        }
        for (let i = shared; i < groupLen; i++) {
          exit[i] = group[i];
        }
      }

      // Wire `_next` sibling anchors so entered nodes insert in data order.
      let nextNode: VNode | null = null;
      for (let i = dataLen - 1; i >= 0; i--) {
        const uSlot = update[i];
        if (uSlot instanceof VNode) nextNode = uSlot;
        const eSlot = enter[i];
        if (eSlot instanceof EnterPlaceholder) {
          eSlot._next = nextNode;
        }
      }

      updateGroups[j] = update;
      enterGroups[j] = enter;
      exitGroups[j] = exit;
    }

    const updated = new Selection(updateGroups, this._parents);
    updated._enterGroups = enterGroups;
    updated._exitGroups = exitGroups;
    return updated;
  }

  enter(): Selection {
    return new Selection(
      this._enterGroups ?? this._groups.map((g) => new Array(g.length)),
      this._parents,
    );
  }

  exit(): Selection {
    return new Selection(
      this._exitGroups ?? this._groups.map((g) => new Array(g.length)),
      this._parents,
    );
  }

  join(
    onEnter: string | ((enter: Selection) => Selection | unknown),
    onUpdate?: (update: Selection) => Selection | unknown,
    onExit?: (exit: Selection) => void,
  ): Selection {
    let enterSel = this.enter();
    let updateSel: Selection = this;
    const exitSel = this.exit();

    if (typeof onEnter === 'string') {
      enterSel = enterSel.append(onEnter);
    } else {
      const res = onEnter(enterSel);
      if (res instanceof Selection) enterSel = res;
      else if (
        res &&
        typeof (res as {selection?: () => Selection}).selection === 'function'
      ) {
        enterSel = (res as {selection: () => Selection}).selection();
      }
    }

    if (onUpdate) {
      const res = onUpdate(updateSel);
      if (res instanceof Selection) updateSel = res;
      else if (
        res &&
        typeof (res as {selection?: () => Selection}).selection === 'function'
      ) {
        updateSel = (res as {selection: () => Selection}).selection();
      }
    }

    if (onExit) {
      onExit(exitSel);
    } else {
      exitSel.remove();
    }

    return enterSel.merge(updateSel).order();
  }

  merge(other: Selection | {selection(): Selection}): Selection {
    const target = other instanceof Selection ? other : other.selection();
    const m = Math.max(this._groups.length, target._groups.length);
    const merged: GroupList[] = new Array(m);
    for (let j = 0; j < m; j++) {
      const g0 = this._groups[j] ?? [];
      const g1 = target._groups[j] ?? [];
      const len = Math.max(g0.length, g1.length);
      const row: GroupList = new Array(len);
      for (let i = 0; i < len; i++) {
        row[i] = g0[i] ?? g1[i];
      }
      merged[j] = row;
    }
    return new Selection(merged, this._parents);
  }

  order(): this {
    for (const group of this._groups) {
      let next: VNode | null = null;
      for (let i = group.length - 1; i >= 0; i--) {
        const slot = group[i];
        if (slot instanceof VNode) {
          if (
            next &&
            next.parentNode === slot.parentNode &&
            slot.nextSibling !== next
          ) {
            slot.parentNode?.insertBefore(slot, next);
          }
          next = slot;
        }
      }
    }
    return this;
  }

  sort(
    compare: (a: unknown, b: unknown) => number = (a, b) =>
      Number(a) < Number(b) ? -1 : Number(a) > Number(b) ? 1 : 0,
  ): Selection {
    const sortedGroups: GroupList[] = this._groups.map((grp) => {
      const indexed: Array<{slot: VNode; index: number}> = [];
      for (let i = 0; i < grp.length; i++) {
        const s = grp[i];
        if (s instanceof VNode) indexed.push({slot: s, index: i});
      }
      indexed.sort(
        (a, b) =>
          compare(a.slot.__data__, b.slot.__data__) || a.index - b.index,
      );
      const row: GroupList = new Array(grp.length);
      for (let k = 0; k < indexed.length; k++) row[k] = indexed[k].slot;
      return row;
    });
    return new Selection(sortedGroups, this._parents).order();
  }

  raise(): this {
    return this.each(function raiseNode(this: VNode) {
      if (this.parentNode && this.parentNode.lastChild !== this) {
        this.parentNode.appendChild(this);
      }
    });
  }

  lower(): this {
    return this.each(function lowerNode(this: VNode) {
      if (this.parentNode && this.parentNode.firstChild !== this) {
        this.parentNode.insertBefore(this, this.parentNode.firstChild);
      }
    });
  }

  append(
    tagOrCreator:
      | string
      | ((
          this: VNode | EnterPlaceholder,
          d: unknown,
          i: number,
          group: GroupList,
        ) => VNode),
  ): Selection {
    const createFn =
      typeof tagOrCreator === 'function'
        ? tagOrCreator
        : function makeTag(this: VNode | EnterPlaceholder) {
            return this.ownerDocument.createElement(tagOrCreator);
          };
    const nextGroups: GroupList[] = this._groups.map((grp) =>
      grp.map((slot, i) => {
        if (!slot) return undefined;
        const child = createFn.call(slot, slot.__data__, i, grp);
        if (slot.__data__ !== undefined && child.__data__ === undefined) {
          child.__data__ = slot.__data__;
        }
        return slot.appendChild(child);
      }),
    );
    return new Selection(nextGroups, this._parents);
  }

  insert(
    tagOrCreator:
      | string
      | ((
          this: VNode | EnterPlaceholder,
          d: unknown,
          i: number,
          group: GroupList,
        ) => VNode),
    before?:
      | string
      | ((
          this: VNode | EnterPlaceholder,
          d: unknown,
          i: number,
          group: GroupList,
        ) => VNode | null),
  ): Selection {
    const createFn =
      typeof tagOrCreator === 'function'
        ? tagOrCreator
        : function makeTag(this: VNode | EnterPlaceholder) {
            return this.ownerDocument.createElement(tagOrCreator);
          };
    const refFn =
      before == null
        ? () => null
        : typeof before === 'function'
          ? before
          : function findBefore(this: VNode | EnterPlaceholder) {
              return this.querySelector(before);
            };
    const nextGroups: GroupList[] = this._groups.map((grp) =>
      grp.map((slot, i) => {
        if (!slot) return undefined;
        const child = createFn.call(slot, slot.__data__, i, grp);
        if (slot.__data__ !== undefined && child.__data__ === undefined) {
          child.__data__ = slot.__data__;
        }
        const ref = refFn.call(slot, slot.__data__, i, grp);
        return slot.insertBefore(child, ref);
      }),
    );
    return new Selection(nextGroups, this._parents);
  }

  remove(): this {
    return this.each(function removeSelf(this: VNode) {
      this.remove();
    });
  }

  clone(deep = false): Selection {
    return this.select(function cloneSelf(this: VNode) {
      const c = this.cloneNode(deep);
      return this.parentNode
        ? this.parentNode.insertBefore(c, this.nextSibling)
        : c;
    });
  }

  attr(name: string): string | null;
  attr(
    name: string,
    value:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): this;
  attr(
    name: string,
    value?:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): string | null | this {
    if (arguments.length < 2) {
      const first = this.node();
      return first ? first.getAttribute(name) : null;
    }
    if (value == null) {
      return this.each(function unsetAttr(this: VNode) {
        this.removeAttribute(name);
      });
    }
    if (typeof value === 'function') {
      const fn = value as (
        this: VNode,
        d: unknown,
        i: number,
        group: GroupList,
      ) => unknown;
      return this.each(function evalAttr(this: VNode, d, i, g) {
        const res = fn.call(this, d, i, g);
        if (res == null) this.removeAttribute(name);
        else this.setAttribute(name, res);
      });
    }
    return this.each(function constAttr(this: VNode) {
      this.setAttribute(name, value);
    });
  }

  style(name: string): string;
  style(
    name: string,
    value:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
    priority?: string,
  ): this;
  style(
    name: string,
    value?:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): string | this {
    if (arguments.length < 2) {
      const first = this.node();
      return first ? first.getStyle(name) : '';
    }
    if (value == null) {
      return this.each(function unsetStyle(this: VNode) {
        this.setStyle(name, null);
      });
    }
    if (typeof value === 'function') {
      const fn = value as (
        this: VNode,
        d: unknown,
        i: number,
        group: GroupList,
      ) => unknown;
      return this.each(function evalStyle(this: VNode, d, i, g) {
        this.setStyle(name, fn.call(this, d, i, g));
      });
    }
    return this.each(function constStyle(this: VNode) {
      this.setStyle(name, value);
    });
  }

  classed(names: string): boolean;
  classed(
    names: string,
    value:
      | boolean
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): this;
  classed(
    names: string,
    value?:
      | boolean
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): boolean | this {
    const tokens = String(names).trim().split(/\s+/).filter(Boolean);
    if (arguments.length < 2) {
      const first = this.node();
      if (!first) return false;
      return tokens.every((t) => first.classSet.has(t));
    }
    return this.each(function toggleClasses(this: VNode, d, i, g) {
      const on = Boolean(
        typeof value === 'function' ? value.call(this, d, i, g) : value,
      );
      for (const t of tokens) {
        if (on) this.classSet.add(t);
        else this.classSet.delete(t);
      }
      this.ownerDocument.markAttrDirty(this);
    });
  }

  property(name: string): unknown;
  property(
    name: string,
    value:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): this;
  property(
    name: string,
    value?:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): unknown | this {
    if (arguments.length < 2) {
      const first = this.node();
      return first ? first.properties.get(name) : undefined;
    }
    return this.each(function assignProp(this: VNode, d, i, g) {
      const v =
        typeof value === 'function'
          ? (
              value as (
                this: VNode,
                d: unknown,
                i: number,
                g: GroupList,
              ) => unknown
            ).call(this, d, i, g)
          : value;
      if (v == null) this.properties.delete(name);
      else this.properties.set(name, v);
    });
  }

  text(): string;
  text(
    value:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): this;
  text(
    value?:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): string | this {
    if (arguments.length === 0) {
      const first = this.node();
      return first ? first.collectText() : '';
    }
    if (value == null) {
      return this.each(function clearText(this: VNode) {
        this.setText('');
      });
    }
    if (typeof value === 'function') {
      const fn = value as (
        this: VNode,
        d: unknown,
        i: number,
        group: GroupList,
      ) => unknown;
      return this.each(function evalText(this: VNode, d, i, g) {
        this.setText(fn.call(this, d, i, g));
      });
    }
    return this.each(function constText(this: VNode) {
      this.setText(value);
    });
  }

  html(): string;
  html(
    value:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): this;
  html(
    value?:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): string | this {
    if (arguments.length === 0) {
      const first = this.node();
      return first ? first.collectText() : '';
    }
    return this.each(function setHtml(this: VNode, d, i, g) {
      const raw =
        typeof value === 'function'
          ? (
              value as (
                this: VNode,
                d: unknown,
                i: number,
                g: GroupList,
              ) => unknown
            ).call(this, d, i, g)
          : value;
      if (this.isTooltipDiv) {
        // Strip markup tags safely into plain tooltip text.
        const plain = String(raw ?? '')
          .replace(/<br\s*\/?>/gi, '\n')
          .replace(/<[^>]+>/g, '')
          .trim();
        this.setText(plain);
      } else {
        this.ownerDocument.reportDiagnostic(
          'DL302',
          'error',
          'selection.html() is unsupported on SVG elements in D3-Live.',
          'Construct SVG elements with .append(...) and .text(...) instead of raw HTML markup.',
        );
      }
    });
  }

  datum(): unknown;
  datum(
    value:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): this;
  datum(
    value?:
      | unknown
      | ((this: VNode, d: unknown, i: number, group: GroupList) => unknown),
  ): unknown | this {
    if (arguments.length === 0) {
      const first = this.node();
      return first ? first.__data__ : undefined;
    }
    return this.property('__data__', value).each(function syncDatum(
      this: VNode,
    ) {
      this.__data__ = this.properties.get('__data__');
    });
  }

  on(typenames: string): EventHandlerFn | undefined;
  on(
    typenames: string,
    listener: EventHandlerFn | null,
    options?: unknown,
  ): this;
  on(
    typenames: string,
    listener?: EventHandlerFn | null,
  ): EventHandlerFn | undefined | this {
    const specs = String(typenames)
      .trim()
      .split(/\s+/)
      .filter(Boolean)
      .map((token) => {
        const dot = token.indexOf('.');
        return dot >= 0
          ? {key: token, type: token.slice(0, dot), name: token.slice(dot + 1)}
          : {key: token, type: token, name: ''};
      });

    if (arguments.length < 2) {
      const first = this.node();
      if (!first) return undefined;
      for (const sp of specs) {
        for (const [k, rec] of first.listeners) {
          if (
            k === sp.key ||
            (!sp.type && rec.name === sp.name) ||
            (rec.type === sp.type && !sp.name)
          ) {
            return rec.callback;
          }
        }
      }
      return undefined;
    }

    return this.each(function updateListeners(this: VNode) {
      for (const sp of specs) {
        if (!sp.type) {
          for (const [k, rec] of Array.from(this.listeners.entries())) {
            if (rec.name === sp.name) this.listeners.delete(k);
          }
        } else if (listener == null) {
          this.listeners.delete(sp.key);
        } else {
          this.listeners.set(sp.key, {
            type: sp.type,
            name: sp.name,
            callback: listener,
          });
        }
      }
      this.ownerDocument.markTreeDirty();
    });
  }

  dispatch(type: string, params?: {detail?: unknown; bubbles?: boolean}): this {
    return this.each(function fireCustom(this: VNode) {
      const ev = {
        type,
        target: this,
        currentTarget: this,
        detail: params?.detail,
      };
      for (const rec of this.listeners.values()) {
        if (rec.type === type) {
          rec.callback.call(this, ev, this.__data__);
        }
      }
    });
  }

  each(
    callback: (this: VNode, d: unknown, i: number, group: GroupList) => void,
  ): this {
    for (const grp of this._groups) {
      for (let i = 0; i < grp.length; i++) {
        const slot = grp[i];
        if (slot instanceof VNode) {
          callback.call(slot, slot.__data__, i, grp);
        }
      }
    }
    return this;
  }

  call(
    fn: (sel: Selection, ...args: unknown[]) => void,
    ...args: unknown[]
  ): this {
    fn(this, ...args);
    return this;
  }

  empty(): boolean {
    return this.node() === null;
  }

  nodes(): VNode[] {
    const list: VNode[] = [];
    for (const grp of this._groups) {
      for (const slot of grp) {
        if (slot instanceof VNode) list.push(slot);
      }
    }
    return list;
  }

  node(): VNode | null {
    for (const grp of this._groups) {
      for (const slot of grp) {
        if (slot instanceof VNode) return slot;
      }
    }
    return null;
  }

  size(): number {
    return this.nodes().length;
  }

  selection(): Selection {
    return this;
  }

  transition(name?: string): unknown {
    if (transitionHook) return transitionHook(this, name);
    return this;
  }

  interrupt(name?: string): this {
    return this.each(function (this: VNode) {
      interruptHook?.(this, name);
    });
  }

  *[Symbol.iterator](): IterableIterator<VNode> {
    for (const grp of this._groups) {
      for (const slot of grp) {
        if (slot instanceof VNode) yield slot;
      }
    }
  }
}

export function select(target: string | VNode | null | undefined): Selection {
  const doc = getActiveDocument();
  if (typeof target === 'string') {
    const trimmed = target.trim();
    if (trimmed === 'body') {
      return new Selection([[doc.bodyNode]], [doc.bodyNode]);
    }
    if (trimmed === 'svg') {
      return new Selection([[doc.svgRoot]], [doc.bodyNode]);
    }
    const found = doc.bodyNode.querySelector(trimmed);
    return new Selection([[found]], [doc.bodyNode]);
  }
  return new Selection(
    [[target ?? null]],
    [target?.ownerDocument?.bodyNode ?? doc.bodyNode],
  );
}

export function selectAll(target?: string | Iterable<VNode> | null): Selection {
  const doc = getActiveDocument();
  if (target == null) return new Selection([[]], [doc.bodyNode]);
  if (typeof target === 'string') {
    return new Selection(
      [doc.bodyNode.querySelectorAll(target)],
      [doc.bodyNode],
    );
  }
  return new Selection([Array.from(target)], [doc.bodyNode]);
}

export function create(tagName: string): Selection {
  const doc = getActiveDocument();
  if (tagName.toLowerCase().replace(/^svg:/, '') === 'svg') {
    const subDoc = new VDocument(360, 240, doc.maxNodes);
    return new Selection([[subDoc.svgRoot]], [subDoc.bodyNode]);
  }
  const el = doc.createElement(tagName);
  return new Selection([[el]], [doc.bodyNode]);
}

export function selection(): Selection {
  const doc = getActiveDocument();
  return new Selection([[doc.svgRoot]], [doc.bodyNode]);
}
// `d3.selection.prototype.myMethod = ...` extends every selection, as in D3.
selection.prototype = Selection.prototype;

export {axisBottom, axisLeft, axisRight, axisTop} from './axis';

// ------------------------------------------------------------------ selection utilities

export const namespaces: Record<string, string> = {
  svg: 'http://www.w3.org/2000/svg',
  xhtml: 'http://www.w3.org/1999/xhtml',
  xlink: 'http://www.w3.org/1999/xlink',
  xml: 'http://www.w3.org/XML/1998/namespace',
  xmlns: 'http://www.w3.org/2000/xmlns/',
};

/** `d3.namespace("svg:text")` -> {space, local}; a name without a known prefix is returned as is. */
export function namespace(name: string): string | {space: string; local: string} {
  let local = name + '';
  let prefix = local;
  const i = prefix.indexOf(':');
  if (i >= 0 && (prefix = local.slice(0, i)) !== 'xmlns') local = local.slice(i + 1);
  return Object.prototype.hasOwnProperty.call(namespaces, prefix) ? {space: namespaces[prefix], local} : local;
}

/** `d3.creator(name)`: a function creating that element in `this`'s document. */
export function creator(name: string): (this: VNode | EnterPlaceholder) => VNode {
  const n = namespace(name);
  const tag = typeof n === 'string' ? n : n.local;
  return function (this: VNode | EnterPlaceholder) {
    return this.ownerDocument.createElement(tag);
  };
}

export function matcher(selector: string): (this: VNode) => boolean {
  return function (this: VNode) {
    return this.matches(selector);
  };
}

export function selector(sel: string | null | undefined): (this: VNode) => VNode | null | undefined {
  return sel == null
    ? () => undefined
    : function (this: VNode) {
        return this.querySelector(sel);
      };
}

export function selectorAll(sel: string | null | undefined): (this: VNode) => VNode[] {
  return sel == null
    ? () => []
    : function (this: VNode) {
        return this.querySelectorAll(sel);
      };
}

/** `d3.style(node, name)`: the inline value, else the presentation attribute. */
export function style(node: VNode, name: string): string {
  return node.getStyle(name) || node.getAttribute(name) || '';
}

/** `d3.window(node)`: the (virtual) window that owns `node`. */
export function window(node: VNode | {defaultView?: unknown}): unknown {
  const doc = (node as VNode).ownerDocument as unknown as {defaultView?: unknown} | undefined;
  return (doc && doc.defaultView) || (node as {defaultView?: unknown}).defaultView || null;
}

let nextLocalId = 0;

/** `d3.local()`: per-element values inherited by descendants. */
export class Local<T = unknown> {
  readonly _: string = '@' + (++nextLocalId).toString(36);

  get(node: VNode): T | undefined {
    const id = this._;
    for (let n: VNode | null = node; n; n = n.parentNode) {
      if (n.properties.has(id)) return n.properties.get(id) as T;
    }
    return undefined;
  }

  set(node: VNode, value: T): T {
    node.properties.set(this._, value);
    return value;
  }

  remove(node: VNode): boolean {
    return node.properties.delete(this._);
  }

  toString(): string {
    return this._;
  }
}

export function local<T = unknown>(): Local<T> {
  return new Local<T>();
}
