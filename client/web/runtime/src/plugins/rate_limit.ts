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

// client/web/runtime/src/plugins/rate_limit.ts
//
// An element's `ae-debounce` / `ae-throttle` (`Action.debounce_ms` /
// `throttle_ms`): published as `Aether.runRateLimited`, which the kernel's
// click and navigation dispatch and the actions plugin call before running an
// action. One set of timers, so the kernel and the plugins agree. The SSR
// preloads this chunk only on pages with such an element (`required_plugins`);
// without it, actions run unthrottled.

import {AE} from '../constants';

const debounceTimers = new Map<string, ReturnType<typeof setTimeout>>();
const throttleTimes = new Map<string, number>();

/**
 * Applies `el`'s `ae-debounce` / `ae-throttle` to `fn`. Returns true when the
 * call was absorbed (debounced for later, or throttled away) and false when
 * the caller should run it now.
 */
export function runRateLimited(
  el: HTMLElement | undefined,
  fallbackKey: string,
  eventType: string,
  fn: () => void,
): boolean {
  if (!el) return false;
  const key = (el.id || fallbackKey) + ':' + eventType;
  const debounceMs = Number(
    el.getAttribute?.(AE.ATTR_DEBOUNCE) ?? el.getAttribute?.('data-debounce'),
  );
  if (debounceMs > 0) {
    clearTimeout(debounceTimers.get(key));
    debounceTimers.set(
      key,
      setTimeout(() => {
        debounceTimers.delete(key);
        fn();
      }, debounceMs),
    );
    return true;
  }
  const throttleMs = Number(
    el.getAttribute?.(AE.ATTR_THROTTLE) ?? el.getAttribute?.('data-throttle'),
  );
  if (throttleMs > 0) {
    const now = Date.now();
    if (now - (throttleTimes.get(key) || 0) < throttleMs) return true;
    throttleTimes.set(key, now);
  }
  return false;
}

const rateLimitPlugin = {name: 'rate_limit', runRateLimited};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.runRateLimited = runRateLimited;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.rate_limit = rateLimitPlugin;
  win.Aether.registerPlugin?.('rate_limit', rateLimitPlugin);
}
