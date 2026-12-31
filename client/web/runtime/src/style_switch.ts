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
 * Style cases on web (Aether v2).
 *
 * The SSR resolves every node's app styles at compile time, with the same
 * cascade the native `StyleTable` is built from, and renders them as atomic
 * classes; the app's class rules are not in the page's stylesheet. A node
 * whose class list or semantic flags can change at runtime (a `className`
 * expression, a `TOGGLE_CLASS` target, a bound `disabled` / `checked` /
 * `selected` / `aria-invalid`) carries every reachable case in `ae-sw`:
 *
 *     {"s": static classes, "d": the class expression's initial value,
 *      "t": the `class=NAME` bindings initially on,
 *      "k": the current case key, "c": {case key: atomic classes}}
 *
 * The key is the one native clients compute (`style_switch_key`): the sorted
 * class list, `|`, then the active flags in the order
 * `disabled checked selected invalid`. This module keeps the element's
 * logical class list, recomputes the key when it or a flag changes and swaps
 * the atomic classes.
 *
 * A leaf, like `constants.ts`: `attr_spec.ts` and `aether.ts` call in.
 */

/** The attribute carrying a node's style cases (`html::ATTR_STYLE_SWITCH`). */
export const ATTR_STYLE_SWITCH = "ae-sw";

interface SwitchState {
  statics: string[];
  dynamic: string[];
  /** Classes a `TOGGLE_CLASS` or `class=NAME` binding has set on or off. */
  toggles: Map<string, boolean>;
  cases: Record<string, string>;
  /** The classes some case lists; the others take no part in the key. */
  known: Set<string>;
  applied: string[];
}

const states = new WeakMap<Element, SwitchState | null>();

function splitClasses(list: unknown): string[] {
  if (list == null) return [];
  return String(list)
    .split(/\s+/)
    .map((c) => (c.startsWith(".") ? c.slice(1) : c))
    .filter((c) => c !== "");
}

function stateOf(el: Element): SwitchState | null {
  const known = states.get(el);
  if (known !== undefined) return known;
  let state: SwitchState | null = null;
  const raw = el.getAttribute?.(ATTR_STYLE_SWITCH);
  if (raw) {
    try {
      const spec = JSON.parse(raw);
      const cases: Record<string, string> =
        spec && typeof spec.c === "object" && spec.c !== null ? spec.c : {};
      state = {
        statics: splitClasses(spec.s),
        dynamic: splitClasses(spec.d),
        toggles: new Map(splitClasses(spec.t).map((c) => [c, true] as [string, boolean])),
        cases,
        known: new Set(
          Object.keys(cases).flatMap((k) => k.split("|")[0].split(" ").filter((c) => c !== "")),
        ),
        applied: splitClasses(cases[String(spec.k)] ?? ""),
      };
    } catch {
      state = null;
    }
  }
  states.set(el, state);
  const waiting = waitingOf(el);
  if (state && waiting) {
    delete (el as any).__aeSw;
    for (const [spec, value] of waiting) {
      if (spec === "class") state.dynamic = splitClasses(value);
      else if (spec.startsWith("class=")) {
        state.toggles.set(splitClasses(spec.slice(6))[0], isOn(value));
      }
    }
  }
  return state;
}

/** Row bindings applied to `el` before this module loaded, by spec
 * (`applyRowSpec` in plugins/range_patching.ts). */
function waitingOf(el: Element): Map<string, unknown> | undefined {
  return (el as any).__aeSw;
}

/** A `class=NAME` value counts as on as in attr_spec.ts (`isTruthy`). */
function isOn(value: unknown): boolean {
  return Boolean(value) && value !== "false" && value !== "0";
}

/** Picks the case of every row node bound before this module loaded. */
export function refreshWaitingStyleSwitches(root: ParentNode): void {
  root.querySelectorAll(`[${ATTR_STYLE_SWITCH}]`).forEach((el) => {
    if (waitingOf(el)) refreshStyleSwitch(el);
  });
}

/** The active semantic flags of `el`, in key order. */
function flagsOf(el: Element): string {
  const e = el as unknown as Record<string, unknown>;
  const aria = (name: string) => el.getAttribute(name) === "true";
  const out: string[] = [];
  if (e["disabled"] === true || aria("aria-disabled")) out.push("disabled");
  if (e["checked"] === true || aria("aria-checked")) out.push("checked");
  // A pressed toggle (a pressable chip) is selected: its `:selected` style.
  if (e["selected"] === true || aria("aria-selected") || aria("aria-pressed")) {
    out.push("selected");
  }
  if (aria("aria-invalid")) out.push("invalid");
  return out.join(" ");
}

function classSet(state: SwitchState): Set<string> {
  const set = new Set([...state.statics, ...state.dynamic]);
  for (const [cls, on] of state.toggles) {
    if (on) set.add(cls);
    else set.delete(cls);
  }
  return set;
}

/** Byte order, like the compiler's `BTreeSet<&str>`. */
function sortedKey(classes: Iterable<string>, flags: string): string {
  const list = Array.from(classes).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  return `${list.join(" ")}|${flags}`;
}

/** Swaps `el`'s atomic classes to its current case. */
export function refreshStyleSwitch(el: Element | null | undefined): void {
  if (!el) return;
  const state = stateOf(el);
  if (!state) return;
  const flags = flagsOf(el);
  // A class no case lists (one no rule names, so the compiler did not
  // enumerate it) takes no part in the key; a class list no case matches
  // leaves the static classes' case, as on native clients.
  const live = Array.from(classSet(state)).filter((c) => state.known.has(c));
  const next =
    state.cases[sortedKey(live, flags)] ??
    state.cases[sortedKey(state.statics, flags)];
  if (next === undefined) return;
  const nextList = splitClasses(next);
  for (const c of state.applied) {
    if (!nextList.includes(c)) el.classList.remove(c);
  }
  for (const c of nextList) el.classList.add(c);
  state.applied = nextList;
}

/**
 * The class expression's new value. Returns whether `el` has style cases
 * (the caller still puts the names on the element for web-only CSS).
 */
export function setStyleSwitchClasses(el: Element, value: unknown): boolean {
  const state = stateOf(el);
  if (!state) return false;
  state.dynamic = splitClasses(value);
  refreshStyleSwitch(el);
  return true;
}

/**
 * Turns the class `cls` on or off (flips it without `force`), the way
 * `TOGGLE_CLASS` and a `class=NAME` binding do. Whether a class is on is the
 * element's logical class list, not `classList`: an authored class whose
 * styles are atomic classes is not on the element at all. Returns the new
 * state.
 */
export function toggleStyleClass(el: Element, cls: string, force?: boolean): boolean {
  const name = cls.startsWith(".") ? cls.slice(1) : cls;
  const state = stateOf(el);
  if (!state) return el.classList.toggle(name, force);
  const current = state.toggles.has(name)
    ? Boolean(state.toggles.get(name))
    : classSet(state).has(name);
  const on = force === undefined ? !current : force;
  state.toggles.set(name, on);
  el.classList.toggle(name, on);
  refreshStyleSwitch(el);
  return on;
}

/** The attributes whose writes can change a style case. */
export const STYLE_FLAG_ATTRIBUTE =
  /^(?:disabled|checked|selected|aria-disabled|aria-checked|aria-selected|aria-pressed|aria-invalid)$/;

/**
 * Re-evaluates a control's case when the user changes it (a checkbox's
 * `checked`), since no binding writes that.
 */
export function installStyleSwitchListeners(doc: Document): void {
  doc.addEventListener(
    "change",
    (e) => {
      const target = e.target as Element | null;
      if (target?.hasAttribute?.(ATTR_STYLE_SWITCH)) refreshStyleSwitch(target);
    },
    true,
  );
}
