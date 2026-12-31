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

// client/web/runtime/src/plugins/style_switch.ts
//
// Style cases (`ae-sw`, see ../style_switch.ts): swaps a node's atomic
// classes when its class list or a semantic flag changes. `attr_spec.ts`
// calls `toggle` / `setClasses` / `flag` for `class` bindings and flag
// attribute writes; `Aether.toggleClass` serves `TOGGLE_CLASS`. The SSR
// preloads this chunk only on pages with an `ae-sw` node
// (`required_plugins`); a class or flag binding applied before it arrived is
// replayed when it registers.

import {
  installStyleSwitchListeners,
  refreshStyleSwitch,
  refreshWaitingStyleSwitches,
  setStyleSwitchClasses,
  STYLE_FLAG_ATTRIBUTE,
  toggleStyleClass,
} from '../style_switch';

const styleSwitchPlugin = {
  name: 'style_switch',
  toggle: toggleStyleClass,
  setClasses: setStyleSwitchClasses,
  /** A write of attribute `attrName` on `el`: re-picks its case for a flag. */
  flag(el: Element, attrName: string): void {
    if (STYLE_FLAG_ATTRIBUTE.test(attrName)) refreshStyleSwitch(el);
  },
  /** Rows bound before this chunk arrived; the kernel replays the rest. */
  hydrate(root: ParentNode): void {
    refreshWaitingStyleSwitches(root);
  },
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  // `TOGGLE_CLASS`: through the element's style cases.
  win.Aether.toggleClass = (id: string, cls: string, force?: boolean) => {
    const el = document.getElementById(id);
    return el ? toggleStyleClass(el, cls, force) : undefined;
  };
  installStyleSwitchListeners(document);
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.style_switch = styleSwitchPlugin;
  win.Aether.registerPlugin?.('style_switch', styleSwitchPlugin);
}
