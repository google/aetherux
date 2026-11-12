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

// client/web/runtime/src/plugins/system.ts
//
// The reactive host system keys: `sys.theme`, `sys.contrast` and `sys.os`.
//
// Theme contract: `<html data-theme="light|dark">` is the one DOM source of
// truth (color_scheme.js paints it before first paint), the `sys.theme`
// state key is the reactive one, and `Aether.sys.theme` mirrors it. This
// plugin seeds the keys from the document at hydration and, as
// `Aether._applyTheme` / `Aether._applyOs` (called by the kernel and the state
// plugin when the keys change), keeps the three in step. `sys.os` accepts an
// override (`auto` / `system` clears it) that lasts the session, like
// color_scheme.js's `?os=`.
//
// The SSR preloads this chunk only on pages that read or write one of the
// keys (`required_plugins`). Without it, color_scheme.js still follows the
// device's color scheme on its own.

import {AE} from '../constants';

const win: any = typeof window !== 'undefined' ? window : {};
const OS_OVERRIDE_KEY = 'aether_os_override';

/** The canonical OS name for `raw`, or '' when it names none. */
export function normalizeOs(raw: unknown): string {
  if (!raw) return '';
  const v = String(raw).trim().toLowerCase();
  if (v === 'ios' || v === 'ipados' || v === 'iphone' || v === 'ipad')
    return 'ios';
  if (v === 'android') return 'android';
  if (v === 'macos' || v === 'mac' || v === 'darwin' || v === 'osx')
    return 'macos';
  if (v === 'windows' || v === 'win' || v === 'win32') return 'windows';
  if (v === 'chromeos' || v === 'cros') return 'chromeos';
  if (v === 'linux') return 'linux';
  return '';
}

/** The OS the browser reports. */
export function detectBrowserOs(): string {
  if (typeof navigator === 'undefined') return 'linux';
  const uad = (navigator as unknown as {userAgentData?: {platform?: string}})
    .userAgentData?.platform;
  const ua = String(
    uad || navigator.userAgent || navigator.platform || '',
  ).toLowerCase();
  const touch = navigator.maxTouchPoints > 1;
  if (/iphone|ipad|ipod|ios/.test(ua) || (ua.includes('mac') && touch))
    return 'ios';
  if (ua.includes('android')) return 'android';
  if (
    ua.includes('cros') ||
    ua.includes('chrome os') ||
    ua.includes('chromeos')
  )
    return 'chromeos';
  if (ua.includes('mac')) return 'macos';
  if (ua.includes('win')) return 'windows';
  return 'linux';
}

function sysState(): Record<string, any> | undefined {
  const live = win.Aether?._liveState;
  if (!live) return undefined;
  if (!live.sys || typeof live.sys !== 'object') live.sys = {};
  return live.sys;
}

function applyTheme(theme: string): void {
  const docEl = document.documentElement;
  const dark = theme === 'dark';
  if (win.Aether?.sys) {
    win.Aether.sys.theme = theme;
    win.Aether.sys.colorScheme = theme;
  }
  docEl.setAttribute('data-theme', theme);
  docEl.style.colorScheme = theme;
  docEl.classList.toggle('theme-dark', dark);
  docEl.classList.toggle('theme-light', !dark);
}

function setOs(os: string): void {
  if (win.Aether?.sys) win.Aether.sys.os = os;
  const live = win.Aether?._liveState;
  if (live) live[AE.KEY_SYS_OS] = os;
  const sys = sysState();
  if (sys) sys.os = os;
  document.documentElement.setAttribute('data-os', os);
}

function applyOs(next: string): void {
  const raw = String(next ?? '')
    .trim()
    .toLowerCase();
  let resolved: string;
  if (raw === 'auto' || raw === 'system') {
    try {
      sessionStorage.removeItem(OS_OVERRIDE_KEY);
    } catch (_) {}
    resolved = detectBrowserOs();
  } else {
    resolved = normalizeOs(raw);
    // Unchanged (the seeded value, applied at hydration): not an override.
    if (
      !resolved ||
      resolved === document.documentElement.getAttribute('data-os')
    ) {
      return;
    }
    try {
      sessionStorage.setItem(OS_OVERRIDE_KEY, resolved);
    } catch (_) {}
  }
  setOs(resolved);
  win.__ae_reeval_mq?.();
}

const systemPlugin = {
  name: 'system',
  /** The keys' values from the document color_scheme.js painted. */
  seedState(): Record<string, unknown> {
    const docEl = document.documentElement;
    const sysInit = win.Aether?.sys ?? {};
    const theme =
      docEl.getAttribute('data-theme') ||
      (sysInit.theme !== 'system' && sysInit.theme) ||
      'light';
    const os =
      normalizeOs(docEl.getAttribute('data-os')) ||
      normalizeOs(sysInit.os) ||
      detectBrowserOs();
    setOs(os);
    if (win.Aether?.sys) {
      win.Aether.sys.theme = theme;
      win.Aether.sys.colorScheme = theme;
    }
    return {
      [AE.KEY_SYS_THEME]: theme,
      [AE.KEY_SYS_OS]: os,
      // color_scheme.js sets `data-contrast` before first paint and mirrors
      // later changes into `sys.contrast`.
      'sys.contrast': docEl.getAttribute('data-contrast') || 'normal',
    };
  },
  normalizeOs,
  detectBrowserOs,
};

if (typeof window !== 'undefined') {
  win.Aether = win.Aether ?? {};
  win.Aether._applyTheme = applyTheme;
  win.Aether._applyOs = applyOs;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.system = systemPlugin;
  win.Aether.registerPlugin?.('system', systemPlugin);
}
