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

/** Virtual SVG document arena, CSS selector engine, diagnostics, and retained `D3Scene` serializer. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {
  escapeXmlText,
  formatCoord,
  normalizeCssProp,
  parseLeadingFloat,
  round3,
} from './numfmt';
import {outlineLength, pointAlong, shapeOutline} from './geometry';
import {SafeMap, SafeSet} from './safe-collections';

export interface D3Diagnostic {
  readonly code: string;
  readonly severity: 'error' | 'warning';
  readonly message: string;
  readonly hint?: string;
}

export interface D3PickRegion {
  readonly id: string;
  readonly nodeId: string;
  readonly kind: string;
  readonly label: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly polygon: readonly number[];
  readonly strokeSlop: number;
  readonly tooltip?: string;
  readonly events: readonly string[];
  readonly datum?: unknown;
  /** An edge's source id (`kind == 'edge'`), from `data-from` or the datum's `source`. */
  readonly from?: string;
  /** An edge's target id (`kind == 'edge'`), from `data-to` or the datum's `target`. */
  readonly to?: string;
}

export interface D3BehaviorEntry {
  readonly kind: 'zoom' | 'drag' | 'brush';
  readonly targetNodeId: string;
  readonly transformGroupId?: string;
  readonly scaleExtent?: readonly [number, number];
  readonly translateExtent?: ReadonlyArray<readonly [number, number]>;
  readonly brushAxis?: 'xy' | 'x' | 'y';
  readonly brushExtent?: ReadonlyArray<readonly [number, number]>;
  readonly selection?:
    | readonly number[]
    | ReadonlyArray<readonly [number, number]>
    | null;
  readonly zoomTransform?: {
    readonly k: number;
    readonly x: number;
    readonly y: number;
  };
}

export interface D3TweenEntry {
  readonly targetId: string;
  readonly kind: 'attr' | 'style' | 'text';
  readonly name: string;
  readonly from: string;
  readonly to: string;
  readonly durationMs: number;
  readonly delayMs: number;
  readonly ease: string;
}

export interface D3TooltipOverlay {
  readonly visible: boolean;
  readonly text: string;
  readonly x: number;
  readonly y: number;
}

export interface D3SceneNode {
  readonly tag: string;
  readonly id: string;
  readonly viewBox?: string;
  readonly attrs: Readonly<Record<string, string | number>>;
  readonly text?: string;
  readonly children: readonly D3SceneNode[];
}

export interface D3NodePatch {
  readonly id: string;
  readonly attrs?: Readonly<Record<string, string | number | null>>;
  readonly text?: string;
}

export interface D3Scene {
  readonly sceneId: string;
  readonly width: number;
  readonly height: number;
  readonly viewBox: string;
  readonly tree: D3SceneNode;
  readonly picks: readonly D3PickRegion[];
  readonly behaviors: readonly D3BehaviorEntry[];
  readonly tweens: readonly D3TweenEntry[];
  readonly tooltip: D3TooltipOverlay | null;
  readonly hasTimers: boolean;
  readonly measuredText: boolean;
  /** How many elements have bound data (`selection.data()` / `datum()`), for lint `DL407`. */
  readonly boundNodes: number;
}

export interface HostBridge2D {
  version?: number;
  now?(): number;
  log?(level: string, msg: string): void;
  charge?(units: number): void;
  measureText?(text: string, font?: string): number | {width: number};
  lowerScene?(spec: unknown): {
    bytes: Uint8Array;
    chunks: number;
    reencodedChunks: number;
    cost: number;
    truncated: boolean;
  };
  pointInPath?(
    dOrCoords: string | Float64Array | readonly number[],
    x: number,
    y: number,
    fillRule?: string,
  ): boolean;
}

export function getHostBridge(): HostBridge2D | undefined {
  const g = globalThis as Record<string, unknown>;
  const h = g['__aether_host__'];
  return h !== null && typeof h === 'object' ? (h as HostBridge2D) : undefined;
}

export type EventHandlerFn = (
  this: VNode,
  event: unknown,
  datum: unknown,
) => void;

export interface ListenerRecord {
  readonly type: string;
  readonly name: string;
  readonly callback: EventHandlerFn;
}

const DISALLOWED_TAGS = new SafeSet([
  'script',
  'foreignobject',
  'iframe',
  'object',
  'embed',
]);

const PRESENTATION_STYLE_KEYS = new SafeSet([
  'fill',
  'fill-opacity',
  'fill-rule',
  'stroke',
  'stroke-width',
  'stroke-opacity',
  'stroke-dasharray',
  'stroke-dashoffset',
  'stroke-linecap',
  'stroke-linejoin',
  'opacity',
  'font-size',
  'font-family',
  'font-weight',
  'font-style',
  'text-anchor',
  'dominant-baseline',
  'pointer-events',
  'stop-color',
  'stop-opacity',
  'clip-path',
  'display',
  'visibility',
]);

export class VNode {
  readonly tag: string;
  readonly ownerDocument: VDocument;
  readonly internalId: string;
  authorId = '';
  parentNode: VNode | null = null;
  readonly children: VNode[] = [];
  readonly attrs = new SafeMap<string, string>();
  readonly inlineStyles = new SafeMap<string, string>();
  readonly classSet = new SafeSet<string>();
  readonly properties = new SafeMap<string, unknown>();
  readonly listeners = new SafeMap<string, ListenerRecord>();
  textValue = '';
  __data__: unknown = undefined;
  readonly isTooltipDiv: boolean;

  constructor(
    doc: VDocument,
    tag: string,
    internalId: string,
    isTooltipDiv = false,
  ) {
    this.ownerDocument = doc;
    this.tag = tag;
    this.internalId = internalId;
    this.isTooltipDiv = isTooltipDiv;
  }

  get id(): string {
    return this.authorId || this.internalId;
  }

  set id(val: string) {
    this.setAttribute('id', val);
  }

  get childNodes(): readonly VNode[] {
    return this.children;
  }

  get firstChild(): VNode | null {
    return this.children[0] ?? null;
  }

  get lastChild(): VNode | null {
    return this.children[this.children.length - 1] ?? null;
  }

  get nextSibling(): VNode | null {
    if (!this.parentNode) return null;
    const idx = this.parentNode.children.indexOf(this);
    return idx >= 0 && idx + 1 < this.parentNode.children.length
      ? this.parentNode.children[idx + 1]
      : null;
  }

  get previousSibling(): VNode | null {
    if (!this.parentNode) return null;
    const idx = this.parentNode.children.indexOf(this);
    return idx > 0 ? this.parentNode.children[idx - 1] : null;
  }

  setAttribute(name: string, rawValue: unknown): void {
    if (rawValue == null || rawValue === false) {
      this.removeAttribute(name);
      return;
    }
    // Like the DOM, attributes keep the full value; SVG output rounds (compactNumbers).
    const str = String(rawValue);
    if (
      (typeof rawValue === 'number'
        ? !Number.isFinite(rawValue)
        : /^(d|points|transform|[xy][12]?|c[xy]|r[xy]?|width|height)$/.test(name) &&
          /NaN|Infinity/.test(str)) &&
      !this.ownerDocument.diagnostics.some((d) => d.code === 'DL404')
    ) {
      this.ownerDocument.reportDiagnostic(
        'DL404',
        'warning',
        `Attribute "${name}" was set to a non-finite value (${String(rawValue).slice(0, 24)}).`,
        'Guard against undefined datum fields, string numbers (+d.value), and zero-span scale domains.',
      );
    }
    if (
      (name === 'href' || name === 'xlink:href') &&
      /^\s*javascript:/i.test(str)
    ) {
      this.ownerDocument.reportDiagnostic(
        'DL303',
        'error',
        'Executable href URLs are forbidden in D3-Live scenes.',
        'Use .on("click", ...) or emit(...) instead of javascript: links.',
      );
      return;
    }
    if (name === 'id') {
      this.authorId = str;
    } else if (name === 'class') {
      this.classSet.clear();
      for (const token of str.split(/\s+/)) {
        if (token) this.classSet.add(token);
      }
    } else if (name === 'style') {
      for (const decl of str.split(';')) {
        const colon = decl.indexOf(':');
        if (colon > 0) {
          const k = normalizeCssProp(decl.slice(0, colon).trim());
          const v = decl.slice(colon + 1).trim();
          if (k) this.inlineStyles.set(k, v);
        }
      }
    }
    this.attrs.set(name, str);
    this.ownerDocument.markAttrDirty(this);
  }

  getAttribute(name: string): string | null {
    if (name === 'class') {
      return this.classSet.size > 0
        ? Array.from(this.classSet).join(' ')
        : null;
    }
    if (name === 'style') {
      if (this.inlineStyles.size === 0) return null;
      return Array.from(this.inlineStyles).map(([k, v]) => `${k}: ${v};`).join(' ');
    }
    return this.attrs.get(name) ?? null;
  }

  removeAttribute(name: string): void {
    if (name === 'id') this.authorId = '';
    if (name === 'class') this.classSet.clear();
    if (name === 'style') this.inlineStyles.clear();
    this.attrs.delete(name);
    this.ownerDocument.markAttrDirty(this);
  }

  setStyle(prop: string, rawValue: unknown): void {
    const key = normalizeCssProp(prop);
    if (rawValue == null || rawValue === '') {
      this.inlineStyles.delete(key);
    } else {
      this.inlineStyles.set(key, String(rawValue));
    }
    this.ownerDocument.markAttrDirty(this);
  }

  getStyle(prop: string): string {
    return this.inlineStyles.get(normalizeCssProp(prop)) ?? '';
  }

  setText(rawValue: unknown): void {
    const next = rawValue == null ? '' : String(rawValue);
    this.children.length = 0;
    this.textValue = next;
    this.ownerDocument.markTextDirty(this);
  }

  appendChild(child: VNode): VNode {
    if (child.parentNode) {
      child.remove();
    }
    child.parentNode = this;
    this.children.push(child);
    this.ownerDocument.markTreeDirty();
    return child;
  }

  insertBefore(child: VNode, ref: VNode | null): VNode {
    if (!ref) return this.appendChild(child);
    if (child.parentNode) child.remove();
    const idx = this.children.indexOf(ref);
    child.parentNode = this;
    if (idx < 0) this.children.push(child);
    else this.children.splice(idx, 0, child);
    this.ownerDocument.markTreeDirty();
    return child;
  }

  remove(): void {
    if (!this.parentNode) return;
    const siblings = this.parentNode.children;
    const idx = siblings.indexOf(this);
    if (idx >= 0) siblings.splice(idx, 1);
    this.parentNode = null;
    this.ownerDocument.markTreeDirty();
  }

  cloneNode(deep = false): VNode {
    const copy = this.ownerDocument.createElement(this.tag);
    for (const [k, v] of this.attrs) {
      if (k !== 'id') copy.setAttribute(k, v);
    }
    for (const [k, v] of this.inlineStyles) copy.inlineStyles.set(k, v);
    for (const c of this.classSet) copy.classSet.add(c);
    copy.textValue = this.textValue;
    copy.__data__ = this.__data__;
    if (deep) {
      for (const ch of this.children) copy.appendChild(ch.cloneNode(true));
    }
    return copy;
  }

  getComputedTextLength(): number {
    const fs = parseFontSizePx(
      this.inlineStyles.get('font-size') ?? this.attrs.get('font-size'),
      11,
    );
    const ff =
      this.inlineStyles.get('font-family') ??
      this.attrs.get('font-family') ??
      'sans-serif';
    return this.ownerDocument.measureTextWidth(this.collectText(), fs, ff);
  }

  getBBox(): {x: number; y: number; width: number; height: number} {
    this.ownerDocument.measuredText = true;
    const local = computeLocalBounds(this, 12);
    return {
      x: round3(local.x),
      y: round3(local.y),
      width: round3(local.width),
      height: round3(local.height),
    };
  }

  collectText(): string {
    if (this.children.length === 0) return this.textValue;
    let acc = this.textValue;
    for (const ch of this.children) {
      if (ch.tag !== 'title') acc += ch.collectText();
    }
    return acc;
  }

  querySelector(selector: string): VNode | null {
    const parsed = parseSelectorList(selector);
    if (parsed.length === 0) return null;
    const visit = (parent: VNode): VNode | null => {
      for (const ch of parent.children) {
        if (matchesSelectorList(ch, parsed)) return ch;
        const sub = visit(ch);
        if (sub) return sub;
      }
      return null;
    };
    return visit(this);
  }

  querySelectorAll(selector: string): VNode[] {
    const parsed = parseSelectorList(selector);
    if (parsed.length === 0) return [];
    const results: VNode[] = [];
    const visit = (parent: VNode): void => {
      for (const ch of parent.children) {
        if (matchesSelectorList(ch, parsed)) results.push(ch);
        visit(ch);
      }
    };
    visit(this);
    return results;
  }

  // ------------------------------------------------------------------ DOM Element compatibility
  // The subset of the DOM `Element` / `SVGElement` API that chart code reaches for.

  readonly nodeType = 1;

  get tagName(): string {
    return this.tag;
  }

  get nodeName(): string {
    return this.tag;
  }

  get localName(): string {
    return this.tag.toLowerCase();
  }

  get namespaceURI(): string {
    return this.tag === 'div' || this.tag === 'body' || this.tag === 'span'
      ? 'http://www.w3.org/1999/xhtml'
      : 'http://www.w3.org/2000/svg';
  }

  get parentElement(): VNode | null {
    return this.parentNode;
  }

  get firstElementChild(): VNode | null {
    return this.firstChild;
  }

  get lastElementChild(): VNode | null {
    return this.lastChild;
  }

  get nextElementSibling(): VNode | null {
    return this.nextSibling;
  }

  get previousElementSibling(): VNode | null {
    return this.previousSibling;
  }

  get childElementCount(): number {
    return this.children.length;
  }

  get isConnected(): boolean {
    let n: VNode | null = this;
    while (n) {
      if (n === this.ownerDocument.bodyNode) return true;
      n = n.parentNode;
    }
    return false;
  }

  get ownerSVGElement(): VNode | null {
    let n = this.parentNode;
    while (n && n.tag !== 'svg') n = n.parentNode;
    return n;
  }

  /** `[{name, value}]` in DOM order: id, class, style, then the rest. */
  get attributes(): Array<{name: string; value: string}> {
    const out: Array<{name: string; value: string}> = [];
    for (const name of this.getAttributeNames()) {
      out.push({name, value: this.getAttribute(name) ?? ''});
    }
    return out;
  }

  getAttributeNames(): string[] {
    const names: string[] = [];
    for (const k of this.attrs.keys()) {
      if (k === 'class' || k === 'style') continue;
      names.push(k);
    }
    if (this.classSet.size) names.push('class');
    if (this.inlineStyles.size) names.push('style');
    return names;
  }

  hasAttribute(name: string): boolean {
    return this.getAttribute(name) !== null;
  }

  setAttributeNS(_ns: string | null, name: string, value: unknown): void {
    this.setAttribute(name, value);
  }

  getAttributeNS(_ns: string | null, name: string): string | null {
    return this.getAttribute(name);
  }

  removeAttributeNS(_ns: string | null, name: string): void {
    this.removeAttribute(name);
  }

  hasAttributeNS(_ns: string | null, name: string): boolean {
    return this.hasAttribute(name);
  }

  toggleAttribute(name: string, force?: boolean): boolean {
    const on = force ?? !this.hasAttribute(name);
    if (on) this.setAttribute(name, '');
    else this.removeAttribute(name);
    return on;
  }

  get textContent(): string {
    return this.collectText();
  }

  set textContent(v: string) {
    this.setText(v);
  }

  get innerText(): string {
    return this.collectText();
  }

  set innerText(v: string) {
    this.setText(v);
  }

  get className(): string {
    return Array.from(this.classSet).join(' ');
  }

  set className(v: string) {
    this.setAttribute('class', v);
  }

  /** A `DOMTokenList` over the class attribute. */
  get classList(): {
    add: (...t: string[]) => void;
    remove: (...t: string[]) => void;
    toggle: (t: string, force?: boolean) => boolean;
    contains: (t: string) => boolean;
    replace: (a: string, b: string) => boolean;
    item: (i: number) => string | null;
    readonly length: number;
    readonly value: string;
    toString: () => string;
  } {
    const node = this;
    const touch = () => node.ownerDocument.markAttrDirty(node);
    return {
      add: (...t) => { for (const x of t) node.classSet.add(String(x)); touch(); },
      remove: (...t) => { for (const x of t) node.classSet.delete(String(x)); touch(); },
      toggle: (t, force) => {
        const on = force ?? !node.classSet.has(t);
        if (on) node.classSet.add(t); else node.classSet.delete(t);
        touch();
        return on;
      },
      contains: (t) => node.classSet.has(t),
      replace: (a, b) => {
        if (!node.classSet.has(a)) return false;
        node.classSet.delete(a);
        node.classSet.add(b);
        touch();
        return true;
      },
      item: (i) => Array.from(node.classSet)[i] ?? null,
      get length() { return node.classSet.size; },
      get value() { return node.className; },
      toString: () => node.className,
    };
  }

  /** A `CSSStyleDeclaration` over inline styles (`setProperty`, `fill`, `strokeWidth`, ...). */
  get style(): Record<string, unknown> {
    const node = this;
    const api: Record<string, unknown> = {
      setProperty: (k: string, v: unknown, _priority?: string) => node.setStyle(k, v),
      getPropertyValue: (k: string) => node.getStyle(k),
      getPropertyPriority: () => '',
      removeProperty: (k: string) => {
        const old = node.getStyle(k);
        node.setStyle(k, null);
        return old;
      },
      item: (i: number) => Array.from(node.inlineStyles.keys())[i] ?? '',
    };
    const kebab = (k: string) => k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());
    return new Proxy(api, {
      get(target, key) {
        if (typeof key !== 'string') return undefined;
        if (key in target) return target[key];
        if (key === 'length') return node.inlineStyles.size;
        if (key === 'cssText') return node.getAttribute('style') ?? '';
        return node.getStyle(kebab(key));
      },
      set(target, key, value) {
        if (typeof key !== 'string') return false;
        if (key === 'cssText') {
          node.inlineStyles.clear();
          node.setAttribute('style', value);
        } else {
          node.setStyle(kebab(key), value);
        }
        return true;
      },
    });
  }

  /** `data-*` attributes as camelCase properties. */
  get dataset(): Record<string, string | undefined> {
    const node = this;
    const attr = (k: string) => 'data-' + k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());
    return new Proxy({}, {
      get: (_t, k) => (typeof k === 'string' ? node.getAttribute(attr(k)) ?? undefined : undefined),
      set: (_t, k, v) => { if (typeof k === 'string') node.setAttribute(attr(k), String(v)); return true; },
      deleteProperty: (_t, k) => { if (typeof k === 'string') node.removeAttribute(attr(k)); return true; },
    });
  }

  removeChild(child: VNode): VNode {
    if (child.parentNode === this) child.remove();
    return child;
  }

  replaceChild(next: VNode, old: VNode): VNode {
    if (old.parentNode === this) {
      this.insertBefore(next, old);
      old.remove();
    }
    return old;
  }

  replaceWith(...nodes: VNode[]): void {
    const parent = this.parentNode;
    if (!parent) return;
    for (const n of nodes) parent.insertBefore(n, this);
    this.remove();
  }

  append(...nodes: VNode[]): void {
    for (const n of nodes) this.appendChild(n);
  }

  prepend(...nodes: VNode[]): void {
    const first = this.firstChild;
    for (const n of nodes) this.insertBefore(n, first);
  }

  before(...nodes: VNode[]): void {
    for (const n of nodes) this.parentNode?.insertBefore(n, this);
  }

  after(...nodes: VNode[]): void {
    const next = this.nextSibling;
    for (const n of nodes) this.parentNode?.insertBefore(n, next);
  }

  contains(other: VNode | null): boolean {
    for (let n = other; n; n = n.parentNode) if (n === this) return true;
    return false;
  }

  matches(selector: string): boolean {
    return matchesSelector(this, selector);
  }

  closest(selector: string): VNode | null {
    for (let n: VNode | null = this; n; n = n.parentNode) if (matchesSelector(n, selector)) return n;
    return null;
  }

  getElementsByTagName(tag: string): VNode[] {
    return this.querySelectorAll(tag);
  }

  getElementsByClassName(names: string): VNode[] {
    return this.querySelectorAll(names.trim().split(/\s+/).map((n) => '.' + n).join(''));
  }

  addEventListener(type: string, listener: EventHandlerFn): void {
    this.listeners.set(`${type}.__dom${this.listeners.size}`, {type, name: '__dom', callback: listener});
    this.ownerDocument.markTreeDirty();
  }

  removeEventListener(type: string, listener: EventHandlerFn): void {
    for (const [k, rec] of Array.from(this.listeners.entries())) {
      if (rec.type === type && rec.callback === listener) this.listeners.delete(k);
    }
  }

  dispatchEvent(ev: {type: string}): boolean {
    for (const rec of Array.from(this.listeners.values())) {
      if (rec.type === ev.type) rec.callback.call(this, ev, this.__data__);
    }
    return true;
  }

  getTotalLength(): number {
    return outlineLength(shapeOutline(this));
  }

  getPointAtLength(distance: number): {x: number; y: number} {
    return pointAlong(shapeOutline(this), +distance);
  }

  isPointInFill(p: {x: number; y: number}): boolean {
    const b = this.getBBox();
    return p.x >= b.x && p.x <= b.x + b.width && p.y >= b.y && p.y <= b.y + b.height;
  }

  /** Bounds in root (svg) coordinates. */
  getBoundingClientRect(): {x: number; y: number; width: number; height: number; left: number; top: number; right: number; bottom: number} {
    const b = this.getBBox();
    const m = this.getScreenCTM();
    const corners = [[b.x, b.y], [b.x + b.width, b.y], [b.x, b.y + b.height], [b.x + b.width, b.y + b.height]]
      .map(([x, y]) => [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]);
    const xs = corners.map((c) => c[0]);
    const ys = corners.map((c) => c[1]);
    const left = Math.min(...xs), top = Math.min(...ys), right = Math.max(...xs), bottom = Math.max(...ys);
    return {x: left, y: top, width: right - left, height: bottom - top, left, top, right, bottom};
  }

  /** The accumulated `transform` from the root svg to this element. */
  getScreenCTM(): {a: number; b: number; c: number; d: number; e: number; f: number; inverse: () => {a: number; b: number; c: number; d: number; e: number; f: number}} {
    let m: Affine2D = [1, 0, 0, 1, 0, 0] as const;
    const chain: VNode[] = [];
    for (let n: VNode | null = this; n && n.tag !== 'svg'; n = n.parentNode) chain.unshift(n);
    for (const n of chain) m = mulAffine(m, parseTransformAttr(n.getAttribute('transform')));
    const [a, b, c, d, e, f] = m;
    const inverse = () => {
      const det = a * d - b * c || 1;
      return {a: d / det, b: -b / det, c: -c / det, d: a / det, e: (c * f - d * e) / det, f: (b * e - a * f) / det};
    };
    return {a, b, c, d, e, f, inverse};
  }

  getCTM(): ReturnType<VNode['getScreenCTM']> {
    return this.getScreenCTM();
  }

  /** Read-only serialized markup (writing HTML is blocked: use `.text()` and elements). */
  get outerHTML(): string {
    return serializeVNodeToSvgXml(this, 0, 0, false);
  }

  focus(): void {}

  blur(): void {}

  setPointerCapture(): void {}

  releasePointerCapture(): void {}

  hasPointerCapture(): boolean {
    return false;
  }
}

export class VDocument {
  readonly svgRoot: VNode;
  readonly bodyNode: VNode;
  readonly maxNodes: number;
  readonly diagnostics: D3Diagnostic[] = [];
  readonly behaviors = new SafeMap<string, D3BehaviorEntry>();
  readonly tweens: D3TweenEntry[] = [];
  hasTimers = false;
  measuredText = false;
  /** The script's virtual `window` (see env.ts). */
  defaultView: unknown = null;

  private seq = 0;
  private nodeCount = 0;
  private treeMutated = true;
  private readonly dirtyAttrs = new SafeSet<VNode>();
  private readonly dirtyText = new SafeSet<VNode>();
  private limitTripped = false;

  constructor(width: number, height: number, maxNodes = 10000) {
    this.maxNodes = maxNodes;
    this.bodyNode = new VNode(this, 'body', 'd3-body');
    this.svgRoot = new VNode(this, 'svg', 'd3-svg');
    this.svgRoot.setAttribute('width', width);
    this.svgRoot.setAttribute('height', height);
    this.svgRoot.setAttribute(
      'viewBox',
      `0 0 ${formatCoord(width, 0)} ${formatCoord(height, 0)}`,
    );
    this.bodyNode.appendChild(this.svgRoot);
    this.clearDirtyTracking();
    this.treeMutated = true;
  }

  createElementNS(_ns: string | null, tag: string): VNode {
    return this.createElement(tag);
  }

  // DOM `Document` compatibility for scripts (`document` is this object; see env.ts).
  get body(): VNode {
    return this.bodyNode;
  }

  get documentElement(): VNode {
    return this.bodyNode;
  }

  querySelector(selector: string): VNode | null {
    return this.bodyNode.querySelector(selector);
  }

  querySelectorAll(selector: string): VNode[] {
    return this.bodyNode.querySelectorAll(selector);
  }

  getElementById(id: string): VNode | null {
    const visit = (n: VNode): VNode | null => {
      if (n.authorId === id) return n;
      for (const c of n.children) {
        const hit = visit(c);
        if (hit) return hit;
      }
      return null;
    };
    return visit(this.bodyNode);
  }

  getElementsByTagName(tag: string): VNode[] {
    return this.bodyNode.querySelectorAll(tag);
  }

  getElementsByClassName(names: string): VNode[] {
    return this.bodyNode.getElementsByClassName(names);
  }

  addEventListener(): void {}

  removeEventListener(): void {}

  createElement(rawTag: string): VNode {
    const cleanTag = String(rawTag).replace(/^svg:/i, '').trim();
    const lower = cleanTag.toLowerCase();
    if (DISALLOWED_TAGS.has(lower)) {
      this.reportDiagnostic(
        'DL303',
        'error',
        `<${cleanTag}> is not permitted in cross-platform D3-Live scenes.`,
        'Render marks with SVG <text>, <rect>, <path>, or <g> instead of HTML/script elements.',
      );
      return new VNode(this, 'g', `d3n-noop-${++this.seq}`);
    }
    this.nodeCount += 1;
    if (this.nodeCount > this.maxNodes) {
      if (!this.limitTripped) {
        this.limitTripped = true;
        this.reportDiagnostic(
          'DL201',
          'error',
          `Scene exceeded maximum virtual node count (${this.maxNodes}).`,
          'Aggregate dense series with d3.bin(), d3.contours(), or a single <path> mark.',
        );
      }
      throw new RangeError(`DL201: exceeded maxSceneNodes (${this.maxNodes})`);
    }
    const isTooltip = lower === 'div';
    return new VNode(this, cleanTag, `d3n-${++this.seq}`, isTooltip);
  }

  reportDiagnostic(
    code: string,
    severity: 'error' | 'warning',
    message: string,
    hint?: string,
  ): void {
    if (this.diagnostics.length < 32) {
      this.diagnostics.push(
        hint ? {code, severity, message, hint} : {code, severity, message},
      );
    }
  }

  markTreeDirty(): void {
    this.treeMutated = true;
  }

  markAttrDirty(node: VNode): void {
    if (!this.treeMutated) this.dirtyAttrs.add(node);
  }

  markTextDirty(node: VNode): void {
    if (!this.treeMutated) this.dirtyText.add(node);
  }

  clearDirtyTracking(): void {
    this.treeMutated = false;
    this.dirtyAttrs.clear();
    this.dirtyText.clear();
  }

  get isTreeMutated(): boolean {
    return this.treeMutated;
  }

  measureTextWidth(
    text: string,
    fontSizePx: number,
    fontFamily: string,
  ): number {
    this.measuredText = true;
    if (!text) return 0;
    const host = getHostBridge();
    if (host?.measureText) {
      const m = host.measureText(text, `${fontSizePx}px ${fontFamily}`);
      const w = typeof m === 'number' ? m : m?.width;
      if (typeof w === 'number' && Number.isFinite(w)) return w;
    }
    let units = 0;
    for (let i = 0; i < text.length; i++) {
      const code = text.charCodeAt(i);
      if ("il.,:;!|'` ".includes(text[i])) units += 0.3;
      else if ('mwMW@%'.includes(text[i])) units += 0.85;
      else if (code >= 65 && code <= 90) units += 0.68;
      else if (code > 0x2e80) units += 1.0;
      else units += 0.56;
    }
    return units * fontSizePx;
  }

  extractTooltip(): D3TooltipOverlay | null {
    for (const ch of this.bodyNode.children) {
      if (!ch.isTooltipDiv) continue;
      const opacity = ch.getStyle('opacity');
      const disp = ch.getStyle('display');
      const vis = ch.getStyle('visibility');
      const txt = ch.collectText().trim();
      const visible =
        Boolean(txt) &&
        disp !== 'none' &&
        vis !== 'hidden' &&
        (opacity === '' || parseLeadingFloat(opacity) > 0.01);
      const left =
        parseLeadingFloat(ch.getStyle('left') || ch.getAttribute('x') || '0') ||
        0;
      const top =
        parseLeadingFloat(ch.getStyle('top') || ch.getAttribute('y') || '0') ||
        0;
      return {visible, text: txt, x: round3(left), y: round3(top)};
    }
    return null;
  }

  collectIncrementalPatches(): D3NodePatch[] | null {
    if (this.treeMutated) return null;
    const patches: D3NodePatch[] = [];
    const touched = new SafeSet<VNode>([...this.dirtyAttrs, ...this.dirtyText]);
    for (const node of touched) {
      if (node.isTooltipDiv || node.tag === 'title') continue;
      const resolved = resolveSceneNodeAttrs(node, 12);
      const patch: {
        id: string;
        attrs?: Record<string, string | number>;
        text?: string;
      } = {
        id: node.id,
      };
      if (this.dirtyAttrs.has(node)) patch.attrs = resolved.attrs;
      if (this.dirtyText.has(node)) patch.text = node.collectText();
      patches.push(patch);
    }
    return patches;
  }

  toScene(
    sceneId: string,
    defaultWidth: number,
    defaultHeight: number,
  ): D3Scene {
    const w =
      parseLeadingFloat(this.svgRoot.getAttribute('width') || '') ||
      defaultWidth;
    const h =
      parseLeadingFloat(this.svgRoot.getAttribute('height') || '') ||
      defaultHeight;
    const viewBox =
      this.svgRoot.getAttribute('viewBox') ||
      `0 0 ${formatCoord(w, 0)} ${formatCoord(h, 0)}`;
    const picks: D3PickRegion[] = [];
    const identityMat: Affine2D = [1, 0, 0, 1, 0, 0];
    const tree = serializeVNodeToScene(
      this.svgRoot,
      identityMat,
      12,
      [],
      picks,
    );
    return {
      sceneId,
      width: w,
      height: h,
      viewBox,
      tree: {...tree, viewBox},
      picks,
      behaviors: Array.from(this.behaviors.values()),
      tweens: this.tweens.slice(),
      tooltip: this.extractTooltip(),
      hasTimers: this.hasTimers,
      measuredText: this.measuredText,
      boundNodes: countBound(this.svgRoot),
    };
  }

  toSvgString(defaultWidth: number, defaultHeight: number): string {
    const w =
      parseLeadingFloat(this.svgRoot.getAttribute('width') || '') ||
      defaultWidth;
    const h =
      parseLeadingFloat(this.svgRoot.getAttribute('height') || '') ||
      defaultHeight;
    return serializeVNodeToSvgXml(this.svgRoot, w, h, true);
  }
}

// =============================================================================
// CSS Selector Engine (compound selectors + `>` / ` ` combinators + `,` lists)
// =============================================================================

interface SimpleCompound {
  tag: string | null;
  id: string | null;
  classes: string[];
  attrs: Array<{key: string; val: string | null}>;
  firstChild: boolean;
  lastChild: boolean;
  negated: SimpleCompound | null;
}

interface SelectorChainStep {
  compound: SimpleCompound;
  combinatorToLeft: ' ' | '>' | null;
}

function parseCompound(token: string): SimpleCompound {
  const comp: SimpleCompound = {
    tag: null,
    id: null,
    classes: [],
    attrs: [],
    firstChild: false,
    lastChild: false,
    negated: null,
  };
  let rest = token.trim();
  const notMatch = /:not\(([^)]+)\)/.exec(rest);
  if (notMatch) {
    comp.negated = parseCompound(notMatch[1]);
    rest =
      rest.slice(0, notMatch.index) +
      rest.slice(notMatch.index + notMatch[0].length);
  }
  if (rest.includes(':first-child')) {
    comp.firstChild = true;
    rest = rest.replaceAll(':first-child', '');
  }
  if (rest.includes(':last-child')) {
    comp.lastChild = true;
    rest = rest.replaceAll(':last-child', '');
  }
  for (const attrM of rest.matchAll(
    /\[([^\]=]+)(?:=["']?([^"'\]\s]*)["']?)?\]/g,
  )) {
    comp.attrs.push({
      key: attrM[1].trim(),
      val: attrM[2] !== undefined ? attrM[2] : null,
    });
  }
  rest = rest.replace(/\[[^\]]*\]/g, '');
  const idM = /#([A-Za-z0-9_-]+)/.exec(rest);
  if (idM) {
    comp.id = idM[1];
    rest = rest.replace(idM[0], '');
  }
  for (const clsM of rest.matchAll(/\.([A-Za-z0-9_-]+)/g)) {
    comp.classes.push(clsM[1]);
  }
  rest = rest.replace(/\.[A-Za-z0-9_-]+/g, '').trim();
  if (rest && rest !== '*') {
    comp.tag = rest.replace(/^svg:/i, '').toLowerCase();
  }
  return comp;
}

function parseSelectorList(raw: string): SelectorChainStep[][] {
  if (!raw || typeof raw !== 'string') return [];
  const groups: SelectorChainStep[][] = [];
  for (const part of raw.split(',')) {
    const norm = part.trim().replace(/\s*>\s*/g, ' > ');
    if (!norm) continue;
    const tokens = norm.split(/\s+/);
    const chain: SelectorChainStep[] = [];
    let pendingComb: ' ' | '>' | null = null;
    for (const tok of tokens) {
      if (tok === '>') {
        pendingComb = '>';
        continue;
      }
      chain.push({
        compound: parseCompound(tok),
        combinatorToLeft: chain.length === 0 ? null : (pendingComb ?? ' '),
      });
      pendingComb = null;
    }
    if (chain.length > 0) groups.push(chain);
  }
  return groups;
}

function matchesCompound(node: VNode, c: SimpleCompound): boolean {
  if (c.tag && node.tag.toLowerCase() !== c.tag) return false;
  if (c.id && node.authorId !== c.id && node.internalId !== c.id) return false;
  for (const cls of c.classes) {
    if (!node.classSet.has(cls)) return false;
  }
  for (const a of c.attrs) {
    const actual = node.getAttribute(a.key);
    if (actual === null) return false;
    if (a.val !== null && actual !== a.val) return false;
  }
  if (c.firstChild && node.parentNode?.children[0] !== node) return false;
  if (
    c.lastChild &&
    node.parentNode?.children[node.parentNode.children.length - 1] !== node
  ) {
    return false;
  }
  if (c.negated && matchesCompound(node, c.negated)) return false;
  return true;
}

function matchesChain(
  node: VNode,
  chain: readonly SelectorChainStep[],
  idx: number,
): boolean {
  const step = chain[idx];
  if (!matchesCompound(node, step.compound)) return false;
  if (idx === 0) return true;
  if (step.combinatorToLeft === '>') {
    return (
      node.parentNode !== null && matchesChain(node.parentNode, chain, idx - 1)
    );
  }
  let anc = node.parentNode;
  while (anc) {
    if (matchesChain(anc, chain, idx - 1)) return true;
    anc = anc.parentNode;
  }
  return false;
}

function matchesSelectorList(
  node: VNode,
  list: ReadonlyArray<readonly SelectorChainStep[]>,
): boolean {
  for (const chain of list) {
    if (matchesChain(node, chain, chain.length - 1)) return true;
  }
  return false;
}

export function matchesSelector(node: VNode, selector: string): boolean {
  return matchesSelectorList(node, parseSelectorList(selector));
}

// =============================================================================
// Scene Resolution, Transform Matrices & Polygonal Hit Regions
// =============================================================================

type Affine2D = readonly [number, number, number, number, number, number];

function mulAffine(m1: Affine2D, m2: Affine2D): Affine2D {
  return [
    m1[0] * m2[0] + m1[2] * m2[1],
    m1[1] * m2[0] + m1[3] * m2[1],
    m1[0] * m2[2] + m1[2] * m2[3],
    m1[1] * m2[2] + m1[3] * m2[3],
    m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
    m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
  ];
}

function applyAffine(m: Affine2D, x: number, y: number): [number, number] {
  return [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
}

function parseTransformAttr(transform: string | null): Affine2D {
  let cur: Affine2D = [1, 0, 0, 1, 0, 0];
  if (!transform) return cur;
  const re = /(translate|scale|rotate|matrix)\s*\(([^)]*)\)/g;
  for (const m of transform.matchAll(re)) {
    const op = m[1];
    const v = m[2]
      .split(/[\s,]+/)
      .filter(Boolean)
      .map(Number);
    if (op === 'translate') {
      cur = mulAffine(cur, [1, 0, 0, 1, v[0] || 0, v[1] || 0]);
    } else if (op === 'scale') {
      const sx = v[0] ?? 1;
      const sy = v[1] ?? sx;
      cur = mulAffine(cur, [sx, 0, 0, sy, 0, 0]);
    } else if (op === 'rotate') {
      const rad = ((v[0] || 0) * Math.PI) / 180;
      const c = Math.cos(rad);
      const s = Math.sin(rad);
      const cx = v[1] || 0;
      const cy = v[2] || 0;
      if (cx || cy) {
        cur = mulAffine(cur, [1, 0, 0, 1, cx, cy]);
        cur = mulAffine(cur, [c, s, -s, c, 0, 0]);
        cur = mulAffine(cur, [1, 0, 0, 1, -cx, -cy]);
      } else {
        cur = mulAffine(cur, [c, s, -s, c, 0, 0]);
      }
    } else if (op === 'matrix' && v.length >= 6) {
      cur = mulAffine(cur, [v[0], v[1], v[2], v[3], v[4], v[5]]);
    }
  }
  return cur;
}

function parseFontSizePx(raw: string | undefined, fallback: number): number {
  if (!raw) return fallback;
  const trimmed = raw.trim();
  if (trimmed.endsWith('em')) {
    const f = parseLeadingFloat(trimmed);
    return Number.isFinite(f) ? f * fallback : fallback;
  }
  const n = parseLeadingFloat(trimmed);
  return Number.isFinite(n) && n > 0 ? n : fallback;
}

function parseLengthOffsetPx(
  raw: string | undefined,
  fontSizePx: number,
): number {
  if (!raw) return 0;
  const s = raw.trim();
  if (s.endsWith('em')) {
    const f = parseLeadingFloat(s);
    return Number.isFinite(f) ? f * fontSizePx : 0;
  }
  const n = parseLeadingFloat(s);
  return Number.isFinite(n) ? n : 0;
}

function resolveSceneNodeAttrs(
  node: VNode,
  inheritedFontPx: number,
): {attrs: Record<string, string | number>; fontPx: number; hidden: boolean} {
  const attrs: Record<string, string | number> = {};
  for (const [k, raw] of node.attrs) {
    const v = GEOMETRY_ATTR.test(k) ? compactNumbers(raw) : raw;
    if (
      k === 'id' ||
      k === 'class' ||
      k === 'style' ||
      k === 'dx' ||
      k === 'dy'
    ) {
      continue;
    }
    attrs[k] = v;
  }
  for (const [k, v] of node.inlineStyles) {
    if (PRESENTATION_STYLE_KEYS.has(k)) {
      attrs[k] = v;
    }
  }
  const disp = String(attrs['display'] ?? '').toLowerCase();
  const vis = String(attrs['visibility'] ?? '').toLowerCase();
  const hidden = disp === 'none' || vis === 'hidden';
  delete attrs['display'];
  delete attrs['visibility'];

  const defaultFont = node.classSet.has('tick') ? 10 : inheritedFontPx;
  const fontPx = parseFontSizePx(String(attrs['font-size'] ?? ''), defaultFont);

  if (node.tag === 'text' || node.tag === 'tspan') {
    const baseX = parseLeadingFloat(String(attrs['x'] ?? '0')) || 0;
    const baseY = parseLeadingFloat(String(attrs['y'] ?? '0')) || 0;
    const dx = parseLengthOffsetPx(
      node.attrs.get('dx') ?? node.inlineStyles.get('dx'),
      fontPx,
    );
    const dy = parseLengthOffsetPx(
      node.attrs.get('dy') ?? node.inlineStyles.get('dy'),
      fontPx,
    );
    if (dx !== 0 || attrs['x'] !== undefined) {
      attrs['x'] = round3(baseX + dx);
    }
    if (dy !== 0 || attrs['y'] !== undefined) {
      attrs['y'] = round3(baseY + dy);
    }
    if (attrs['font-size'] === undefined && defaultFont !== 12) {
      attrs['font-size'] = defaultFont;
    }
  }

  for (const numKey of [
    'x',
    'y',
    'width',
    'height',
    'x1',
    'y1',
    'x2',
    'y2',
    'cx',
    'cy',
    'r',
    'rx',
    'ry',
    'stroke-width',
    'opacity',
    'fill-opacity',
    'stroke-opacity',
  ]) {
    const cur = attrs[numKey];
    if (typeof cur === 'string' && !cur.endsWith('%')) {
      const parsed = Number(cur.replace(/px$/i, ''));
      if (Number.isFinite(parsed) && cur.trim() !== '') {
        attrs[numKey] = round3(parsed);
      }
    }
  }

  return {attrs, fontPx, hidden};
}

interface LocalShapeOutline {
  x: number;
  y: number;
  width: number;
  height: number;
  polygon: number[];
  strokeSlop: number;
}

function sampleSvgPathVertices(d: string): {
  pts: Array<[number, number]>;
  closed: boolean;
} {
  const pts: Array<[number, number]> = [];
  let closed = false;
  let cx = 0;
  let cy = 0;
  let sx = 0;
  let sy = 0;
  const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g);
  if (!tokens) return {pts, closed};
  let i = 0;
  let cmd = 'M';
  const nextNum = () => (i < tokens.length ? Number(tokens[i++]) : 0);

  while (i < tokens.length) {
    if (/^[a-zA-Z]$/.test(tokens[i])) {
      cmd = tokens[i++];
    }
    const rel = cmd === cmd.toLowerCase();
    const ox = rel ? cx : 0;
    const oy = rel ? cy : 0;
    const up = cmd.toUpperCase();
    if (up === 'M') {
      cx = ox + nextNum();
      cy = oy + nextNum();
      sx = cx;
      sy = cy;
      pts.push([cx, cy]);
      cmd = rel ? 'l' : 'L';
    } else if (up === 'L') {
      cx = ox + nextNum();
      cy = oy + nextNum();
      pts.push([cx, cy]);
    } else if (up === 'H') {
      cx = ox + nextNum();
      pts.push([cx, cy]);
    } else if (up === 'V') {
      cy = (rel ? cy : 0) + nextNum();
      pts.push([cx, cy]);
    } else if (up === 'C') {
      const x1 = ox + nextNum();
      const y1 = oy + nextNum();
      const x2 = ox + nextNum();
      const y2 = oy + nextNum();
      const x = ox + nextNum();
      const y = oy + nextNum();
      for (let s = 1; s <= 6; s++) {
        const t = s / 6;
        const u = 1 - t;
        pts.push([
          u * u * u * cx +
            3 * u * u * t * x1 +
            3 * u * t * t * x2 +
            t * t * t * x,
          u * u * u * cy +
            3 * u * u * t * y1 +
            3 * u * t * t * y2 +
            t * t * t * y,
        ]);
      }
      cx = x;
      cy = y;
    } else if (up === 'Q') {
      const x1 = ox + nextNum();
      const y1 = oy + nextNum();
      const x = ox + nextNum();
      const y = oy + nextNum();
      for (let s = 1; s <= 4; s++) {
        const t = s / 4;
        const u = 1 - t;
        pts.push([
          u * u * cx + 2 * u * t * x1 + t * t * x,
          u * u * cy + 2 * u * t * y1 + t * t * y,
        ]);
      }
      cx = x;
      cy = y;
    } else if (up === 'A') {
      const rx = Math.abs(nextNum());
      const ry = Math.abs(nextNum());
      const rot = (nextNum() * Math.PI) / 180;
      const large = nextNum() !== 0;
      const sweep = nextNum() !== 0;
      const x = ox + nextNum();
      const y = oy + nextNum();
      sampleArcPoints(pts, cx, cy, rx, ry, rot, large, sweep, x, y);
      cx = x;
      cy = y;
    } else if (up === 'Z') {
      closed = true;
      cx = sx;
      cy = sy;
    } else {
      break;
    }
  }
  return {pts, closed};
}

function sampleArcPoints(
  out: Array<[number, number]>,
  x0: number,
  y0: number,
  rxIn: number,
  ryIn: number,
  phi: number,
  largeArc: boolean,
  sweep: boolean,
  x1: number,
  y1: number,
): void {
  let rx = rxIn;
  let ry = ryIn;
  if (rx <= 0 || ry <= 0 || (x0 === x1 && y0 === y1)) {
    out.push([x1, y1]);
    return;
  }
  const cosP = Math.cos(phi);
  const sinP = Math.sin(phi);
  const dx = (x0 - x1) / 2;
  const dy = (y0 - y1) / 2;
  const x1p = cosP * dx + sinP * dy;
  const y1p = -sinP * dx + cosP * dy;
  const lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if (lam > 1) {
    const s = Math.sqrt(lam);
    rx *= s;
    ry *= s;
  }
  const num = Math.max(
    0,
    rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p,
  );
  const den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
  let coef = den === 0 ? 0 : Math.sqrt(num / den);
  if (largeArc === sweep) coef = -coef;
  const cxp = (coef * rx * y1p) / ry;
  const cyp = (-coef * ry * x1p) / rx;
  const cx = cosP * cxp - sinP * cyp + (x0 + x1) / 2;
  const cy = sinP * cxp + cosP * cyp + (y0 + y1) / 2;
  const ang = (ux: number, uy: number, vx: number, vy: number) =>
    Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
  const th1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry);
  let dth = ang(
    (x1p - cxp) / rx,
    (y1p - cyp) / ry,
    (-x1p - cxp) / rx,
    (-y1p - cyp) / ry,
  );
  if (!sweep && dth > 0) dth -= Math.PI * 2;
  else if (sweep && dth < 0) dth += Math.PI * 2;
  const steps = Math.max(4, Math.ceil((Math.abs(dth) / (Math.PI * 2)) * 24));
  for (let s = 1; s <= steps; s++) {
    const t = th1 + (dth * s) / steps;
    const ct = Math.cos(t);
    const st = Math.sin(t);
    out.push([
      cx + rx * ct * cosP - ry * st * sinP,
      cy + rx * ct * sinP + ry * st * cosP,
    ]);
  }
}

function computeLocalBounds(node: VNode, fontPx: number): LocalShapeOutline {
  const num = (k: string, def = 0) => {
    const raw = node.inlineStyles.get(k) ?? node.attrs.get(k);
    return raw !== undefined ? parseLeadingFloat(raw) || def : def;
  };
  const tag = node.tag.toLowerCase();
  if (tag === 'rect') {
    return {
      x: num('x'),
      y: num('y'),
      width: Math.max(0, num('width')),
      height: Math.max(0, num('height')),
      polygon: [],
      strokeSlop: 0,
    };
  }
  if (tag === 'circle' || tag === 'ellipse') {
    const cx = num('cx');
    const cy = num('cy');
    const rx = tag === 'circle' ? num('r') : num('rx');
    const ry = tag === 'circle' ? rx : num('ry');
    const poly: number[] = [];
    for (let k = 0; k < 16; k++) {
      const a = (k * Math.PI * 2) / 16;
      poly.push(cx + rx * Math.cos(a), cy + ry * Math.sin(a));
    }
    return {
      x: cx - rx,
      y: cy - ry,
      width: rx * 2,
      height: ry * 2,
      polygon: poly,
      strokeSlop: 0,
    };
  }
  if (tag === 'line') {
    const x1 = num('x1');
    const y1 = num('y1');
    const x2 = num('x2');
    const y2 = num('y2');
    const sw = Math.max(6, num('stroke-width', 1) / 2 + 5);
    return {
      x: Math.min(x1, x2) - sw,
      y: Math.min(y1, y2) - sw,
      width: Math.abs(x2 - x1) + sw * 2,
      height: Math.abs(y2 - y1) + sw * 2,
      polygon: [x1, y1, x2, y2],
      strokeSlop: sw,
    };
  }
  if (tag === 'polygon' || tag === 'polyline') {
    const ptsRaw = (node.attrs.get('points') ?? '')
      .trim()
      .split(/[\s,]+/)
      .filter(Boolean)
      .map(Number);
    if (ptsRaw.length < 4) {
      return {x: 0, y: 0, width: 0, height: 0, polygon: [], strokeSlop: 0};
    }
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (let i = 0; i + 1 < ptsRaw.length; i += 2) {
      minX = Math.min(minX, ptsRaw[i]);
      maxX = Math.max(maxX, ptsRaw[i]);
      minY = Math.min(minY, ptsRaw[i + 1]);
      maxY = Math.max(maxY, ptsRaw[i + 1]);
    }
    const slop =
      tag === 'polyline' ? Math.max(6, num('stroke-width', 1) / 2 + 5) : 0;
    return {
      x: minX - slop,
      y: minY - slop,
      width: maxX - minX + slop * 2,
      height: maxY - minY + slop * 2,
      polygon: ptsRaw,
      strokeSlop: slop,
    };
  }
  if (tag === 'path') {
    const d = node.attrs.get('d') ?? '';
    const {pts, closed} = sampleSvgPathVertices(d);
    if (pts.length === 0) {
      return {x: 0, y: 0, width: 0, height: 0, polygon: [], strokeSlop: 0};
    }
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    const flat: number[] = [];
    for (const [px, py] of pts) {
      minX = Math.min(minX, px);
      maxX = Math.max(maxX, px);
      minY = Math.min(minY, py);
      maxY = Math.max(maxY, py);
      flat.push(px, py);
    }
    const fillVal = (
      node.inlineStyles.get('fill') ??
      node.attrs.get('fill') ??
      ''
    ).toLowerCase();
    const isOpenStroke = !closed && fillVal === 'none';
    const slop = isOpenStroke
      ? Math.max(6, num('stroke-width', 1.5) / 2 + 5)
      : 0;
    return {
      x: minX - slop,
      y: minY - slop,
      width: maxX - minX + slop * 2,
      height: maxY - minY + slop * 2,
      polygon: flat,
      strokeSlop: slop,
    };
  }
  if (tag === 'text') {
    const txt = node.collectText();
    const fs = parseFontSizePx(
      node.inlineStyles.get('font-size') ?? node.attrs.get('font-size'),
      fontPx,
    );
    const w = node.ownerDocument.measureTextWidth(txt, fs, 'sans-serif');
    const x = num('x') + parseLengthOffsetPx(node.attrs.get('dx'), fs);
    const y = num('y') + parseLengthOffsetPx(node.attrs.get('dy'), fs);
    const anchor =
      node.inlineStyles.get('text-anchor') ??
      node.attrs.get('text-anchor') ??
      'start';
    const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
    return {
      x: left,
      y: y - fs * 0.8,
      width: w,
      height: fs * 1.1,
      polygon: [],
      strokeSlop: 0,
    };
  }
  if (node.children.length > 0) {
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const ch of node.children) {
      if (ch.tag === 'title') continue;
      const b = computeLocalBounds(ch, fontPx);
      if (b.width <= 0 && b.height <= 0) continue;
      const m = parseTransformAttr(ch.getAttribute('transform'));
      const c0 = applyAffine(m, b.x, b.y);
      const c1 = applyAffine(m, b.x + b.width, b.y + b.height);
      minX = Math.min(minX, c0[0], c1[0]);
      maxX = Math.max(maxX, c0[0], c1[0]);
      minY = Math.min(minY, c0[1], c1[1]);
      maxY = Math.max(maxY, c0[1], c1[1]);
    }
    if (Number.isFinite(minX)) {
      return {
        x: minX,
        y: minY,
        width: maxX - minX,
        height: maxY - minY,
        polygon: [],
        strokeSlop: 0,
      };
    }
  }
  return {x: 0, y: 0, width: 0, height: 0, polygon: [], strokeSlop: 0};
}

function extractTitleChild(node: VNode): string | undefined {
  for (const ch of node.children) {
    if (ch.tag.toLowerCase() === 'title') {
      const t = ch.collectText().trim();
      if (t) return t;
    }
  }
  return undefined;
}

function serializeVNodeToScene(
  node: VNode,
  parentMat: Affine2D,
  inheritedFontPx: number,
  ancestorEvents: readonly string[],
  picksOut: D3PickRegion[],
): D3SceneNode {
  const {attrs, fontPx, hidden} = resolveSceneNodeAttrs(node, inheritedFontPx);
  const localMat = parseTransformAttr(node.getAttribute('transform'));
  const worldMat = mulAffine(parentMat, localMat);

  const ownEvents: string[] = [];
  for (const rec of node.listeners.values()) {
    if (!ownEvents.includes(rec.type)) ownEvents.push(rec.type);
  }
  const effectiveEvents =
    ownEvents.length > 0
      ? Array.from(new SafeSet([...ancestorEvents, ...ownEvents]))
      : ancestorEvents;

  const titleText = extractTitleChild(node);
  const ariaLabel =
    node.getAttribute('aria-label') ??
    node.getAttribute('data-label') ??
    undefined;
  const pointerEv = String(attrs['pointer-events'] ?? '').toLowerCase();
  // Links (`{source, target}` data or `data-from`/`data-to`) are edge targets.
  const endpoints = edgeEndpoints(node);
  const isShapeTag =
    node.tag === 'rect' ||
    node.tag === 'circle' ||
    node.tag === 'ellipse' ||
    node.tag === 'path' ||
    node.tag === 'polygon' ||
    node.tag === 'polyline' ||
    node.tag === 'line';

  if (
    !hidden &&
    pointerEv !== 'none' &&
    (ownEvents.length > 0 ||
      (isShapeTag &&
        (effectiveEvents.length > 0 ||
          Boolean(node.authorId) ||
          Boolean(titleText) ||
          Boolean(ariaLabel) ||
          endpoints !== null)))
  ) {
    const local = computeLocalBounds(node, fontPx);
    if (local.width > 0 || local.height > 0) {
      const corners = [
        applyAffine(worldMat, local.x, local.y),
        applyAffine(worldMat, local.x + local.width, local.y),
        applyAffine(worldMat, local.x + local.width, local.y + local.height),
        applyAffine(worldMat, local.x, local.y + local.height),
      ];
      const xs = corners.map((c) => c[0]);
      const ys = corners.map((c) => c[1]);
      const bx = round3(Math.min(...xs));
      const by = round3(Math.min(...ys));
      const bw = round3(Math.max(...xs) - bx);
      const bh = round3(Math.max(...ys) - by);

      const hasRotationOrSkew =
        Math.abs(worldMat[1]) > 1e-6 || Math.abs(worldMat[2]) > 1e-6;
      const worldPoly: number[] = [];
      if (local.polygon.length >= 4) {
        for (let i = 0; i + 1 < local.polygon.length; i += 2) {
          const [wx, wy] = applyAffine(
            worldMat,
            local.polygon[i],
            local.polygon[i + 1],
          );
          worldPoly.push(round3(wx), round3(wy));
        }
      } else if (hasRotationOrSkew) {
        for (const [wx, wy] of corners) {
          worldPoly.push(round3(wx), round3(wy));
        }
      }

      const scaleFactor = Math.hypot(worldMat[0], worldMat[1]) || 1;
      const datumObj =
        node.__data__ !== undefined &&
        (typeof node.__data__ === 'object' ||
          typeof node.__data__ === 'number' ||
          typeof node.__data__ === 'string')
          ? sanitizeDatum(node.__data__, 0)
          : undefined;
      const kind = pickKind(node, local.strokeSlop, endpoints);
      const pickId =
        node.authorId ||
        (kind === 'edge' && endpoints
          ? `${endpoints.from}->${endpoints.to}`
          : extractDatumKey(node.__data__)) ||
        node.internalId;
      const label =
        ariaLabel ??
        titleText ??
        (kind === 'edge' && endpoints
          ? `${endpoints.from} → ${endpoints.to}`
          : pickId);

      picksOut.push({
        id: pickId,
        nodeId: node.id,
        kind,
        ...(kind === 'edge' && endpoints
          ? {from: endpoints.from, to: endpoints.to}
          : {}),
        label,
        x: bx,
        y: by,
        width: bw,
        height: bh,
        polygon: worldPoly,
        strokeSlop: round3(local.strokeSlop * scaleFactor),
        ...(titleText ? {tooltip: titleText} : {}),
        events: effectiveEvents,
        ...(datumObj !== undefined ? {datum: datumObj} : {}),
      });
    }
  }

  const childrenOut: D3SceneNode[] = [];
  if (!hidden) {
    for (const ch of node.children) {
      if (ch.tag.toLowerCase() === 'title') continue;
      const subResolved = resolveSceneNodeAttrs(ch, fontPx);
      if (subResolved.hidden) continue;
      childrenOut.push(
        serializeVNodeToScene(ch, worldMat, fontPx, effectiveEvents, picksOut),
      );
    }
  }

  const directText = node.textValue || undefined;
  return {
    tag: node.tag,
    id: node.id,
    attrs,
    ...(directText !== undefined ? {text: directText} : {}),
    children: childrenOut,
  };
}

function countBound(n: VNode): number {
  let c = n.__data__ !== undefined ? 1 : 0;
  for (const ch of n.children) c += countBound(ch);
  return c;
}

/** The id of a link endpoint: a string or number id, or a node object (`d3.forceLink`, sankey, hierarchy). */
export function endpointId(v: unknown): string | null {
  const key = extractDatumKey(v);
  if (key) return key;
  const idx = v && (v as Record<string, unknown>)['index'];
  return typeof idx === 'number' ? String(idx) : null;
}

/**
 * An edge's endpoints: `data-from` / `data-to` attributes win, then the bound
 * datum's `source` / `target` (or `from` / `to`). Null when either is missing.
 */
export function edgeEndpoints(
  node: VNode,
): {from: string; to: string} | null {
  const attrFrom = node.getAttribute('data-from');
  const attrTo = node.getAttribute('data-to');
  if (attrFrom && attrTo) return {from: attrFrom, to: attrTo};
  const rec = node.__data__ as Record<string, unknown> | undefined;
  if (!rec || typeof rec !== 'object') return null;
  const from =
    attrFrom || endpointId(rec['source']) || endpointId(rec['from']);
  const to = attrTo || endpointId(rec['target']) || endpointId(rec['to']);
  return from && to ? {from, to} : null;
}

/**
 * A pick's kind: `data-pick-kind` wins; open strokes are edges; a filled path
 * or line bound to a `{source, target}` link (sankey or chord ribbons) is an
 * edge too; groups are subgraphs; everything else is a mark.
 */
function pickKind(
  node: VNode,
  strokeSlop: number,
  endpoints: {from: string; to: string} | null,
): string {
  const explicit = node.getAttribute('data-pick-kind');
  if (explicit) return explicit;
  if (strokeSlop > 0) return 'edge';
  if (node.tag === 'g') return 'subgraph';
  if (endpoints && (node.tag === 'path' || node.tag === 'line')) return 'edge';
  return 'mark';
}

function extractDatumKey(datum: unknown): string | null {
  if (datum == null) return null;
  if (typeof datum === 'string' || typeof datum === 'number') {
    return String(datum);
  }
  if (typeof datum === 'object') {
    const rec = datum as Record<string, unknown>;
    for (const key of ['id', 'key', 'name', 'label', 'category', 'month']) {
      const val = rec[key];
      if (typeof val === 'string' || typeof val === 'number') {
        return String(val);
      }
    }
    if (rec['data'] && typeof rec['data'] === 'object') {
      return extractDatumKey(rec['data']);
    }
  }
  return null;
}

function sanitizeDatum(val: unknown, depth: number): unknown {
  if (
    val == null ||
    typeof val === 'number' ||
    typeof val === 'string' ||
    typeof val === 'boolean'
  ) {
    return typeof val === 'number' && !Number.isFinite(val) ? null : val;
  }
  if (val instanceof Date) return val.toISOString();
  if (depth >= 3) return undefined;
  if (Array.isArray(val)) {
    return val.slice(0, 16).map((item) => sanitizeDatum(item, depth + 1));
  }
  if (typeof val === 'object') {
    const out: Record<string, unknown> = {};
    let count = 0;
    for (const k of Object.keys(val as Record<string, unknown>)) {
      if (
        k === 'parent' ||
        k === 'children' ||
        k === 'source' ||
        k === 'target'
      ) {
        const sub = (val as Record<string, unknown>)[k];
        if (sub && typeof sub === 'object' && !Array.isArray(sub)) {
          const key = extractDatumKey(sub);
          if (key !== null) out[k] = key;
          continue;
        }
        continue;
      }
      const sv = sanitizeDatum((val as Record<string, unknown>)[k], depth + 1);
      if (sv !== undefined) {
        out[k] = sv;
        if (++count >= 20) break;
      }
    }
    return out;
  }
  return undefined;
}

const GEOMETRY_ATTR =
  /^(d|points|transform|x|y|x1|y1|x2|y2|cx|cy|r|rx|ry|fx|fy|width|height|dx|dy|stroke-width|font-size|offset|opacity|fill-opacity|stroke-opacity|stroke-dasharray|stroke-dashoffset|startOffset)$/;

/** Rounds numbers with more than 3 decimals (SVG output only; the DOM keeps full values). */
function compactNumbers(v: string): string {
  return v.replace(/-?\d*\.\d{4,}(?:e[-+]?\d+)?/gi, (m) => {
    const n = +m;
    if (!isFinite(n) || /e/i.test(m)) return m;
    const r = Math.round(n * 1000) / 1000;
    return String(r === 0 ? 0 : r);
  });
}

function serializeVNodeToSvgXml(
  node: VNode,
  rootW: number,
  rootH: number,
  isRoot: boolean,
): string {
  const disp = (
    node.inlineStyles.get('display') ??
    node.attrs.get('display') ??
    ''
  ).toLowerCase();
  if (disp === 'none') return '';

  let open = `<${node.tag}`;
  if (isRoot) {
    open += ' xmlns="http://www.w3.org/2000/svg"';
    if (!node.attrs.has('viewBox')) {
      open += ` viewBox="0 0 ${formatCoord(rootW, 0)} ${formatCoord(rootH, 0)}"`;
    }
  }
  if (node.authorId) {
    open += ` id="${escapeXmlText(node.authorId)}"`;
  }
  if (node.classSet.size > 0) {
    open += ` class="${escapeXmlText(Array.from(node.classSet).join(' '))}"`;
  }
  for (const [k, v] of node.attrs) {
    if (k === 'id' || k === 'class' || k === 'style') continue;
    open += ` ${k}="${escapeXmlText(v)}"`;
  }
  if (node.inlineStyles.size > 0) {
    const parts: string[] = [];
    for (const [sk, sv] of node.inlineStyles) {
      parts.push(`${sk}:${sv}`);
    }
    open += ` style="${escapeXmlText(parts.join(';'))}"`;
  }

  if (node.children.length === 0 && !node.textValue) {
    return `${open}/>`;
  }
  let inner = node.textValue ? escapeXmlText(node.textValue) : '';
  for (const ch of node.children) {
    inner += serializeVNodeToSvgXml(ch, rootW, rootH, false);
  }
  return `${open}>${inner}</${node.tag}>`;
}
