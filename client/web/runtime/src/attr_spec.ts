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
 * One reading of an `ae-attr` spec, for every site that applies one.
 *
 * The SSR emits `<!--ae-attr:ID:KEY:SPEC:EXPR[:SEED]-->` before an element and
 * three places used to act on `SPEC` independently: the kernel in `aether.ts`,
 * the state plugin, and `instantiateItemTemplate` in the range-patching plugin
 * (which fills in a repeater row). They had drifted:
 *
 *   - a bare `class` replaced `el.className` in the kernel but toggled
 *     `String(value)` as a class name in the state plugin;
 *   - the repeater had no `class` branch at all, so `class=active` reached
 *     `setAttribute('class=active', …)`. `=` is not legal in an attribute
 *     name, so that threw `InvalidCharacterError` -- uncaught, out of the
 *     middle of the row's TreeWalker loop, taking every later binding in the
 *     row with it;
 *   - only the state plugin knew that a `<dialog>` is shown with `showModal()`
 *     rather than by clearing `display`.
 *
 * One function, so a fourth reading cannot be added by accident. Where the
 * three disagreed this takes the better behaviour and says so at the branch.
 *
 * This module is a leaf, like `constants.ts`: `evalExpr` and the custom
 * attribute handlers arrive as arguments rather than being reached for on
 * `window`, so the dispatch can be exercised on its own.
 */

import {
  AE,
  SECURITY_HANDLER_ATTRIBUTE,
  SECURITY_SAFE_URL,
  SECURITY_URL_ATTRIBUTES,
} from './constants';

/** The `style_switch` plugin's API (plugins/style_switch.ts). */
interface StyleSwitchApi {
  toggle(el: Element, cls: string, force?: boolean): boolean;
  setClasses(el: Element, value: unknown): boolean;
  flag(el: Element, attrName: string): void;
}

/** The `style_switch` plugin, when it is loaded. */
function styleSwitch(): StyleSwitchApi | undefined {
  return typeof window !== 'undefined'
    ? (window as any).AetherPlugins?.style_switch
    : undefined;
}

/** Whether `el` has style cases the `style_switch` plugin has yet to apply:
 * the kernel then replays the binding when the plugin registers. */
function awaitsStyleSwitch(el: Element): boolean {
  return !styleSwitch() && el.hasAttribute('ae-sw');
}

/**
 * The classes a `class` spec has put on an element, so that the next value can
 * take exactly those back.
 *
 * Whole-string assignment is not an option: an element carries classes from
 * the layout (`ae-col`), from animations, from the frozen background registry
 * and from `class_selectors`, none of which the expression knows about, and
 * all of which `el.className = …` would erase. Tracking what was added is what
 * makes `class_expr` a delta over those rather than a replacement for them.
 */
const appliedClasses = new WeakMap<Element, string[]>();

/**
 * The HTML attributes whose meaning is their presence, so that a `false` has
 * to take them off rather than be written out.
 *
 * `aria-*` is deliberately absent: those carry the literal text "true" or
 * "false", and an empty value is not valid for them.
 */
const HTML_BOOLEAN_ATTRIBUTE =
  /^(?:allowfullscreen|async|autofocus|autoplay|checked|controls|default|defer|disabled|formnovalidate|inert|ismap|itemscope|loop|multiple|muted|nomodule|novalidate|open|playsinline|readonly|required|reversed|selected)$/i;

/** The classes in `list`, in order, without blanks. */
function splitClasses(list: string): string[] {
  return list.split(/\s+/).filter((c) => c !== '');
}

/**
 * Records that `list` is already on `el` as the work of a `class` spec.
 *
 * The server painted the initial value into `class="…"` so the first frame is
 * right, and says in the comment which names that added. Without being told,
 * the first update would have nothing to take back and would leave the initial
 * value behind: a theme going light to dark would end up carrying both
 * `studio-theme-light` and `studio-theme-dark`.
 *
 * The seed is what the server *added*, not what the expression evaluated to.
 * A name the expression shares with a static selector was already on the
 * element, was not added, and must never be removed.
 */
export function hasAppliedClasses(el: Element): boolean {
  return appliedClasses.has(el);
}

export function seedAppliedClasses(el: Element, list: string): void {
  if (!appliedClasses.has(el)) {
    const classes = splitClasses(list);
    if (classes.length > 0) {
      appliedClasses.set(el, classes);
    }
  }
}

/**
 * Puts the class list `value` on `el`, and takes off the one before it.
 *
 * Only ever touches names this element's own class spec has added.
 */
export function applyClassList(el: Element, value: unknown): void {
  const next = value == null || value === '' ? [] : splitClasses(String(value));
  const prev = appliedClasses.get(el);
  if (prev) {
    for (const c of prev) {
      if (!next.includes(c)) el.classList.remove(c);
    }
  }
  for (const c of next) el.classList.add(c);
  if (next.length > 0) {
    appliedClasses.set(el, next);
  } else if (prev) {
    appliedClasses.delete(el);
  }
}

/** What `applyAttrSpec` needs that it cannot reach as a leaf module. */
export interface AttrSpecContext {
  /**
   * Looked up by spec name; a match takes the value instead of this file. A
   * `run.<binding_id>.<field>` spec is looked up as `run.` (`SPEC_RUN_PREFIX`).
   */
  attributeHandlers?: Record<
    string,
    (el: HTMLElement, value: unknown, evalExpr?: unknown, spec?: string) => void
  >;
  /** Passed through to a custom handler, which may want to evaluate more. */
  evalExpr?: unknown;
  /**
   * Puts a bound URL (`src`, `href`, ...) under the app's base path, as the
   * SSR did the first value (the common plugin's `resolveBoundUrl`). Unset,
   * the value is written as it is.
   */
  resolveUrl?: (attrName: string, url: string) => string;
}

/**
 * The style keys whose bare-number values are lengths: the `StyleField`s with
 * `length: true` in `aether_style_kv` (`protocol/style_kv/src/style_field.rs`).
 */
const LENGTH_STYLE_PROPS: ReadonlySet<string> = new Set([
  'width',
  'height',
  'minWidth',
  'minHeight',
  'maxWidth',
  'maxHeight',
  'gap',
  'padding',
  'paddingTop',
  'paddingBottom',
  'paddingLeft',
  'paddingRight',
  'margin',
  'marginTop',
  'marginBottom',
  'marginLeft',
  'marginRight',
  'top',
  'bottom',
  'left',
  'right',
  'borderWidth',
  'fontSize',
  'letterSpacing',
  'borderRadius',
]);

function isFiniteNumber(text: string): boolean {
  const trimmed = text.trim();
  return trimmed !== '' && Number.isFinite(Number(trimmed));
}

/**
 * The specs only a plugin's `attributeHandlers` entry can apply (the
 * rich_text plugin's): never written out as attributes.
 */
const HANDLER_ONLY_SPECS: ReadonlySet<string> = new Set<string>([
  AE.SPEC_RUN_PREFIX as string,
  AE.SPEC_FIT_INDICATOR as string,
  AE.SPEC_ATTRIBUTED as string,
]);

/**
 * Applies one already-evaluated `ae-attr` spec to `el`.
 *
 * `spec` is the fourth field of the comment: an attribute name, `class`,
 * `class=NAME`, one of the visibility spellings, or `style.someProperty`.
 *
 * Returns true when the spec is a plugin's whose handler is not registered
 * yet (its lazy chunk has not arrived), so the caller can replay it.
 */
export function applyAttrSpec(
  el: HTMLElement,
  spec: string,
  value: unknown,
  ctx?: AttrSpecContext,
): boolean | void {
  const handlerKey = spec.startsWith(AE.SPEC_RUN_PREFIX)
    ? AE.SPEC_RUN_PREFIX
    : spec;
  const customHandler = spec ? ctx?.attributeHandlers?.[handlerKey] : undefined;
  if (customHandler) {
    customHandler(el, value, ctx?.evalExpr, spec);
    return;
  }
  if (!spec) return;
  if (HANDLER_ONLY_SPECS.has(handlerKey)) return true;

  const eq = spec.indexOf('=');
  const rawAttrName = eq === -1 ? spec : spec.slice(0, eq);
  const expectedVal = eq === -1 ? '' : spec.slice(eq + 1);
  // The SSR writes canonical attribute names (`aria-label`, `title`, `alt`).
  const attrName = rawAttrName;

  if (attrName === AE.SPEC_CLASS) {
    if (expectedVal) {
      // `class=NAME`: one named class, on while the value is truthy. Through
      // the style cases, so a node whose styles depend on it re-resolves.
      const on = isTruthy(value);
      const sw = styleSwitch();
      if (sw) sw.toggle(el, expectedVal, on);
      else el.classList.toggle(expectedVal.replace(/^\./, ''), on);
      return awaitsStyleSwitch(el);
    } else {
      // A bare `class` is the node's `class_expr`: a whole list, added to
      // what is already there. The kernel used to assign `el.className`,
      // which erased every class the compiler had not written; the state
      // plugin used to toggle the value as a single class name, which never
      // took the previous one off. Neither is right for a list.
      applyClassList(el, value);
      // The node's app styles are atomic classes chosen by its class list.
      styleSwitch()?.setClasses(el, value);
      return awaitsStyleSwitch(el);
    }
  }

  if (
    attrName === AE.SPEC_VISIBLE_KEY ||
    (attrName === 'open' &&
      (el.tagName === 'DIALOG' || el.getAttribute(AE.ATTR_DRAWER) === 'true'))
  ) {
    applyVisibility(el, value);
    return;
  }

  if (attrName.startsWith(AE.SPEC_STYLE_PREFIX)) {
    const prop = attrName.slice(AE.SPEC_STYLE_PREFIX.length);
    let cssVal = value == null ? '' : String(value);
    // A bare number for a length property is pixels, as SSR renders it
    // (`css_override_value`) and React assigns it. CSSOM drops a unitless
    // length, which would leave the previous value on the element.
    if (
      LENGTH_STYLE_PROPS.has(prop) &&
      cssVal !== '0' &&
      isFiniteNumber(cssVal)
    ) {
      cssVal += 'px';
    }
    // Style specs are emitted camelCase (`style.backgroundColor`), which is
    // what CSSOM assignment wants and what `setProperty` silently ignores.
    // A custom property (`--x`) is the one case that has to go the other way,
    // and it is never camelCase, so the two cannot be confused.
    if (prop.startsWith('--')) {
      el.style.setProperty(prop, cssVal);
    } else {
      (el.style as unknown as Record<string, string>)[prop] = cssVal;
    }
    return;
  }

  if (SECURITY_HANDLER_ATTRIBUTE.test(attrName)) {
    // `onclick` and friends are never written from a binding, whatever the
    // comment asks for.
    return;
  }

  const lowerAttr = attrName.toLowerCase();
  if (
    lowerAttr === 'srcdoc' ||
    (el.localName === 'script' &&
      (lowerAttr === 'src' ||
        lowerAttr === 'href' ||
        lowerAttr === 'xlink:href'))
  ) {
    // `srcdoc` belongs to `plugins/iframe.ts` (registered on
    // `attributeHandlers.srcdoc` and wrapped with `trustedAttrValue`), and
    // script URLs are never bound through `ae-attr` in the kernel.
    console.debug(
      '[Aether] Refusing unbound Trusted Types attribute sink:',
      attrName,
    );
    return;
  }

  // An HTML boolean attribute means what it means by being present: writing
  // `disabled="false"` disables the control. Only the repeater path got this
  // right, and only by treating *every* boolean that way -- which is wrong in
  // the other direction for `aria-expanded`, where the text "false" is the
  // whole point. Presence for the attributes that work that way, text for the
  // rest.
  if (typeof value === 'boolean' && HTML_BOOLEAN_ATTRIBUTE.test(attrName)) {
    if (value) {
      el.setAttribute(attrName, '');
    } else {
      el.removeAttribute(attrName);
    }
    styleSwitch()?.flag(el, attrName);
    return;
  }

  let strVal =
    typeof value === 'object' && value !== null
      ? JSON.stringify(value)
      : String(value ?? '');
  if (SECURITY_URL_ATTRIBUTES.test(attrName)) {
    const resolveUrl = ctx?.resolveUrl;
    if (!SECURITY_SAFE_URL.test(strVal)) strVal = AE.SECURITY_URL_INVALID;
    else if (resolveUrl) strVal = resolveUrl(attrName, strVal);
  }
  // An empty value does not clear an attribute that is already there: a
  // binding that momentarily evaluates to nothing should not strip markup the
  // server rendered.
  if (strVal !== '' || !el.hasAttribute(attrName)) {
    if (el.getAttribute(attrName) !== strVal) {
      el.setAttribute(attrName, strVal);
    }
  }
  // A semantic flag (`disabled`, `aria-checked`, ...) picks the node's style case.
  styleSwitch()?.flag(el, attrName);
}

/**
 * Whether `value` counts as on.
 *
 * The strings `"false"` and `"0"` are off. An expression that reaches a
 * template row arrives as text, so a `visibleKey` bound to a boolean would
 * otherwise be permanently visible -- non-empty strings are all truthy in
 * JavaScript. The repeater already read it this way; the other two sites now
 * agree with it.
 */
function isTruthy(value: unknown): boolean {
  return Boolean(value) && value !== 'false' && value !== '0';
}

/** Shows or hides `el`, opening a `<dialog>` properly rather than unhiding it. */
function applyVisibility(el: HTMLElement, value: unknown): void {
  const on = isTruthy(value);
  if (el.tagName === 'DIALOG') {
    const dialog = el as HTMLDialogElement;
    if (on !== Boolean(dialog.open)) {
      try {
        if (on) {
          if (
            dialog.getAttribute(AE.ATTR_MODAL) === 'false' &&
            typeof dialog.show === 'function'
          ) {
            dialog.show();
          } else {
            dialog.showModal();
          }
        } else {
          dialog.close();
        }
      } catch {
        if (on) dialog.setAttribute('open', '');
        else dialog.removeAttribute('open');
      }
      if (typeof window !== 'undefined') {
        (window as any).Aether?.overlays?.notifyDialogState?.(dialog);
      }
    }
    return;
  }
  // The transitions plugin (a lazy chunk, on pages with `ae-tx`) replays the
  // `@starting-style` mount transition when `display: none` is lifted, cancels
  // a running exit, and retains an exiting node (STATE_SEMANTICS.md §17.4).
  const tx =
    typeof window !== 'undefined'
      ? (window as any).AetherPlugins?.transitions
      : undefined;
  if (on) {
    const wasHidden = el.style.display === 'none';
    el.style.display = '';
    tx?.shown(el, wasHidden);
  } else if (el.style.display !== 'none' && !tx?.unmount(el)) {
    el.style.display = 'none';
  }
}
