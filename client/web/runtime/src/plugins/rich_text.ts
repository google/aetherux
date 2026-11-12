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

// client/web/runtime/src/plugins/rich_text.ts
//
// Lazy chunk for rich text the server renders but the runtime must re-render
// when its state changes:
//
//   - bound styled runs (`ae-runs`: a text slot's `styled_runs`, re-cut on
//     every new text), their `run:<binding_id>:<field>` bindings
//     (`data-ae-run`, spec `run.`) and a truncation indicator's bound text
//     (spec `fit-i`);
//   - dynamic attributed strings (`__ae_attributed`, spec `attributed`,
//     attributed.ts), including the ones the server left for the client to
//     lay out (`ae-attributed-partial`);
//   - an attributed run's tap (`ae-cmdref`: its command-table key(s)).
//
// The SSR preloads it only on pages with such a node (`required_plugins`).
// The kernel reaches it through generic hooks: `renderText` (the rich host
// of a text slot), `afterState` (the partial renders, after the hydration
// pass applied state) and `Aether.attributeHandlers` (the three specs). A
// binding that changed before this chunk arrived is replayed by the kernel
// when it registers (`hydrateLatePlugin`).

import {renderAttributed, safeImageUrl} from '../attributed';
import {AE} from '../constants';

const win: any = typeof window !== 'undefined' ? window : {};
let evalExpr:
  | ((expr: string, state?: unknown, el?: Node) => unknown)
  | undefined;

const styledRunTags = new Set([
  'strong',
  'b',
  'em',
  'i',
  'u',
  's',
  'del',
  'ins',
  'code',
  'mark',
  'small',
  'sub',
  'sup',
  'kbd',
  'samp',
  'var',
  'q',
  'a',
  'span',
]);
const styledRunActionAttrs = new Set<string>([
  String(AE.ATTR_CLICK),
  String(AE.ATTR_PRESS),
  String(AE.ATTR_ONCE),
  String(AE.ATTR_DEBOUNCE),
  String(AE.ATTR_THROTTLE),
  String(AE.ATTR_PREVENT),
  String(AE.ATTR_STOP),
  'role',
  'tabindex',
]);

/** The latest value of each `run:` binding (`run.<id>.<field>`) of a text element. */
const runBindingValues = new WeakMap<Element, Map<string, unknown>>();

/** Writes a `run:` binding's value into a run element (`StyledRun.binding_id`). */
function setRunField(el: HTMLElement, field: string, value: unknown): void {
  const raw = value == null ? '' : String(value).trim();
  const unset = raw === '' || raw === 'null' || raw === 'undefined';
  if (field === 'color') {
    el.style.color = unset ? '' : raw;
  } else if (field === 'fontSize') {
    const n = Number(raw);
    el.style.fontSize = !unset && Number.isFinite(n) && n > 0 ? `${n}px` : '';
  } else if (field === 'attachmentUrl') {
    const img = el.querySelector('img');
    if (!img) return;
    img.setAttribute('src', safeImageUrl(raw));
  }
}

/** Applies `values` (see `runBindingValues`) to the run elements directly under `root`. */
function applyRunValues(
  root: ParentNode,
  values: Map<string, unknown> | undefined,
  only?: string,
): void {
  if (!values) return;
  for (const child of Array.from(root.childNodes)) {
    const id = (child as Element).getAttribute?.(AE.ATTR_RUN);
    if (!id) continue;
    for (const [key, v] of values) {
      if (only !== undefined && key !== only) continue;
      const dot = key.lastIndexOf('.');
      if (key.slice(0, dot) === id) {
        setRunField(child as HTMLElement, key.slice(dot + 1), v);
      }
    }
  }
}

/**
 * Renders `text` with the runs of `runsJson` (by default `host`'s `ae-runs`) into `host`, a
 * bound text element or a truncation indicator. `values` are the text element's `run:`
 * binding values, applied over the runs' server-rendered ones.
 */
function renderStyledRuns(
  host: Element | DocumentFragment,
  text: string,
  runsJson?: string | null,
  values?: Map<string, unknown>,
): void {
  let runs: Array<{
    s: number;
    l: number;
    t: string;
    c?: string;
    h?: string;
    st?: string;
    a?: Record<string, string>;
    i?: {u?: string; w?: number; h?: number; v?: string; alt?: string};
    r?: string;
  }> = [];
  try {
    const parsed = JSON.parse(
      runsJson ?? (host as Element).getAttribute?.(AE.ATTR_RUNS) ?? '[]',
    );
    if (Array.isArray(parsed)) runs = parsed;
  } catch (_) {}
  if (!values && host.nodeType === Node.ELEMENT_NODE) {
    values = runBindingValues.get(host as Element);
  }
  const total = text.length;
  const isLowSurrogate = (i: number) =>
    i > 0 && i < total && (text.charCodeAt(i) & 0xfc00) === 0xdc00;
  const frag = document.createDocumentFragment();
  let cursor = 0;
  for (const run of runs) {
    if (!run || !Number.isFinite(run.s) || !Number.isFinite(run.l)) continue;
    const rawStart = Math.trunc(run.s);
    const rawEnd = run.l > 0 ? rawStart + Math.trunc(run.l) : total;
    let start = Math.max(0, Math.min(rawStart, total));
    let end = Math.max(start, Math.min(rawEnd, total));
    if (isLowSurrogate(start)) start -= 1;
    if (end > start && isLowSurrogate(end)) end += 1;
    const actualStart = Math.max(start, cursor);
    if (end <= actualStart) continue;
    if (actualStart > cursor) {
      frag.appendChild(
        document.createTextNode(text.slice(cursor, actualStart)),
      );
    }
    const tag = styledRunTags.has(run.t) ? run.t : 'span';
    const el = document.createElement(tag);
    if (typeof run.c === 'string' && run.c) el.className = run.c;
    if (tag === 'a' && typeof run.h === 'string' && run.h) {
      const safe =
        /^(?:[a-z][a-z0-9+.-]*:)/i.test(run.h) &&
        !/^(?:https?|mailto|tel):/i.test(run.h)
          ? ''
          : run.h;
      if (safe) el.setAttribute('href', safe);
    }
    if (typeof run.st === 'string' && run.st) {
      el.setAttribute('style', run.st);
    }
    if (run.a && typeof run.a === 'object') {
      for (const [k, v] of Object.entries(run.a)) {
        if (styledRunActionAttrs.has(k) && typeof v === 'string') {
          el.setAttribute(k, v);
        }
      }
    }
    const slice = text.slice(actualStart, end);
    if (run.i && typeof run.i === 'object') {
      // An inline image stands in for the first U+FFFC the run covers (as the SSR renders it).
      const img = document.createElement('img');
      const src = typeof run.i.u === 'string' ? run.i.u : '';
      img.setAttribute('src', safeImageUrl(src));
      for (const [attr, dim] of [
        ['width', run.i.w],
        ['height', run.i.h],
      ] as const) {
        if (typeof dim === 'number' && Number.isFinite(dim) && dim >= 0) {
          img.setAttribute(attr, String(dim));
          img.style[attr] = `${dim}px`;
        }
      }
      img.style.verticalAlign =
        typeof run.i.v === 'string' ? run.i.v : 'text-bottom';
      img.alt = typeof run.i.alt === 'string' ? run.i.alt : '';
      img.loading = 'lazy';
      img.decoding = 'async';
      const at = slice.indexOf('\uFFFC');
      if (at < 0) {
        el.append(slice, img);
      } else {
        el.append(slice.slice(0, at), img, slice.slice(at + 1));
      }
    } else {
      el.textContent = slice;
    }
    if (typeof run.r === 'string' && run.r) el.setAttribute(AE.ATTR_RUN, run.r);
    frag.appendChild(el);
    cursor = end;
  }
  if (cursor < total) {
    frag.appendChild(document.createTextNode(text.slice(cursor, total)));
  }
  applyRunValues(frag, values);
  host.replaceChildren(frag);
}

/**
 * `run.<binding_id>.<field>` (`AE.SPEC_RUN_PREFIX`): a `run:` binding of the text element
 * `host`. Rewrites its runs with that binding id, in the page and in what the text_fit
 * chunk keeps (the uncut content and the truncation indicator), and remembers the value for
 * the next re-render of bound runs.
 */
function applyRunBinding(
  host: HTMLElement,
  value: unknown,
  _evalExpr?: unknown,
  spec = '',
): void {
  const key = spec.slice(AE.SPEC_RUN_PREFIX.length);
  if (key.lastIndexOf('.') <= 0) return;
  let values = runBindingValues.get(host);
  if (!values) runBindingValues.set(host, (values = new Map()));
  values.set(key, value);
  const edit = (root: ParentNode) => applyRunValues(root, values, key);
  edit(host);
  for (const child of Array.from(host.children)) {
    if (child.tagName === 'TEMPLATE') {
      edit((child as HTMLTemplateElement).content);
    }
  }
  win.AetherPlugins?.text_fit?.editFitContent?.(host, edit);
}

/**
 * `fit-i` (`AE.SPEC_FIT_INDICATOR`): the bound text of `host`'s truncation indicator,
 * re-rendered with the indicator's runs (the template's `ae-runs`).
 */
function applyIndicatorText(host: HTMLElement, value: unknown): void {
  const text = value == null ? '' : String(value);
  const render = (frag: DocumentFragment, runs: string | null) =>
    renderStyledRuns(frag, text, runs ?? '[]', runBindingValues.get(host));
  if (win.AetherPlugins?.text_fit?.setFitIndicator?.(host, render)) return;
  for (const child of Array.from(host.children)) {
    if (
      child.tagName === 'TEMPLATE' &&
      child.hasAttribute(AE.ATTR_FIT_INDICATOR)
    ) {
      render(
        (child as HTMLTemplateElement).content,
        child.getAttribute(AE.ATTR_RUNS),
      );
    }
  }
}

/** Renders the attributed strings under `root` the server left partial. */
function renderPartialAttributed(root: ParentNode): void {
  // An attributed string the server could not lay out in full (a run list
  // computed by a `map`, `ae-attributed-partial`) renders now.
  const partial = root.querySelectorAll?.(`[${AE.ATTR_ATTRIBUTED_PARTIAL}]`);
  if (!partial || !evalExpr) return;
  for (let i = 0; i < partial.length; i++) {
    const el = partial[i] as HTMLElement;
    if (el.closest('template')) continue;
    el.removeAttribute(AE.ATTR_ATTRIBUTED_PARTIAL);
    const hash = el.getAttribute(AE.ATTR_ATTRIBUTED_EXPR) || '';
    if (hash) renderAttributed(el, evalExpr(hash, undefined, el));
  }
}

/** An attributed run's tap: its command-table key(s) (`ae-cmdref`). */
function onCommandRunClick(e: Event): void {
  const cmdEl = (e.target as HTMLElement | null)?.closest?.(
    `[${AE.ATTR_COMMANDS_REF}]`,
  ) as HTMLElement | null;
  if (!cmdEl) return;
  // Also tells the kernel's delegated click handler, which runs next, that
  // the tap is handled (no ancestor `ae-click` / navigation).
  e.preventDefault();
  let keys: unknown = null;
  try {
    keys = JSON.parse(cmdEl.getAttribute(AE.ATTR_COMMANDS_REF) || 'null');
  } catch (_) {}
  const run = win.Aether?.runCommandsRef;
  if (typeof run === 'function') run(keys, e);
  else console.warn('[Aether] commands_ref: the actions plugin is not loaded');
}

/** A command run that is not an <a> (`role="link"`) activates on Enter, as a link does. */
function onCommandRunKey(e: KeyboardEvent): void {
  const el = e.target as HTMLElement | null;
  if (
    e.key === 'Enter' &&
    el?.getAttribute?.('role') === 'link' &&
    el.hasAttribute(AE.ATTR_COMMANDS_REF) &&
    el.tagName !== 'A'
  ) {
    e.preventDefault();
    el.click();
  }
}

const richTextPlugin = {
  name: 'rich_text',
  init(ctx?: {evalExpr?: typeof evalExpr}) {
    if (typeof ctx?.evalExpr === 'function') evalExpr = ctx.evalExpr;
  },
  /** A text slot's rich host with bound styled runs re-renders its runs. */
  renderText(host: HTMLElement, text: string): boolean {
    if (!host.hasAttribute(AE.ATTR_RUNS)) return false;
    renderStyledRuns(host, text);
    return true;
  },
  afterState(root: ParentNode) {
    renderPartialAttributed(root);
  },
  renderStyledRuns,
};

if (typeof window !== 'undefined') {
  win.Aether = win.Aether ?? {};
  const handlers = (win.Aether.attributeHandlers ??= {});
  handlers[AE.SPEC_RUN_PREFIX] ??= applyRunBinding;
  handlers[AE.SPEC_FIT_INDICATOR] ??= applyIndicatorText;
  handlers[AE.SPEC_ATTRIBUTED] ??= renderAttributed;
  // Window capture runs before the kernel's document capture listener.
  window.addEventListener('click', onCommandRunClick, true);
  window.addEventListener('keydown', onCommandRunKey, true);
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.rich_text = richTextPlugin;
  if (win.Aether.registerPlugin) {
    win.Aether.registerPlugin('rich_text', richTextPlugin);
  }
}
