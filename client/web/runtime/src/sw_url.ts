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
 * The one script URL every plugin registers `/_aether/sw.js` under.
 *
 * A page has a single worker registration for its scope, and registering a
 * different script URL replaces it. The notifications plugin and the offline
 * plugin both register the worker, so both must ask for the same URL, built
 * from the page's config tags: `?fg=action` when push notifications are
 * delivered to the page in the foreground (`__AE_NOTIFICATIONS__`), and
 * `offline=1` when the app enables the offline worker (`__AE_OFFLINE_CONFIG__`).
 */

import {appAssetUrl} from './app_base';
import {AE} from './constants';

/**
 * Where the worker script is served (`Service-Worker-Allowed: /`), under the
 * app's base path (app_base.ts; registered for `serviceWorkerScope()`).
 */
export const SW_SCRIPT_PATH = '/_aether/sw.js';

function readJsonTag(id: string): unknown {
  if (typeof document === 'undefined') return null;
  const text = document.getElementById(id)?.textContent;
  if (!text) return null;
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

/** Whether the page's app enables the offline worker (`offline.service_worker`). */
export function offlineWorkerEnabled(): boolean {
  const cfg = readJsonTag(AE.ID_OFFLINE_CONFIG);
  return (
    !!cfg &&
    typeof cfg === 'object' &&
    (cfg as {service_worker?: unknown}).service_worker === true
  );
}

/** Whether the page's app delivers foreground pushes to the page (`"action"`). */
export function foregroundPushAction(): boolean {
  const cfg = readJsonTag(AE.ID_NOTIFICATIONS);
  return (
    !!cfg &&
    typeof cfg === 'object' &&
    (cfg as {foreground?: unknown}).foreground === 'action'
  );
}

/**
 * The worker script URL for these options; with no argument, for the page's
 * config tags.
 */
export function serviceWorkerScriptUrl(
  options: {foregroundAction?: boolean; offline?: boolean} = {},
): string {
  const foregroundAction = options.foregroundAction ?? foregroundPushAction();
  const offline = options.offline ?? offlineWorkerEnabled();
  const params: string[] = [];
  if (foregroundAction) params.push('fg=action');
  if (offline) params.push('offline=1');
  const script = appAssetUrl(SW_SCRIPT_PATH);
  return params.length ? `${script}?${params.join('&')}` : script;
}
