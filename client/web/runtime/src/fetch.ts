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
 * `Aether.fetch`: `fetch` with the Aether client headers the server reads
 * (`X-Aether-Platform`, the SDK and app versions). Not part of the kernel:
 * every plugin that talks to the server (rpc, actions, entities, spa,
 * route_cache) installs it, so a page without them never ships it. Imports
 * only `auth.ts` (itself a leaf over `constants.ts`); the offline plugin wraps
 * whatever is installed.
 */

import {
  type AetherAuthInit,
  clearCachedCredentials,
  installAetherAuth,
  registerCredentialProvider,
  sendWithCredentials,
} from './auth';

/**
 * `init.aetherAuth` says what the request is (a server action, a route, ...)
 * so the user's credentials can go along where the page's policy allows
 * (`auth.ts`, STATE_SEMANTICS.md §22); requests without it carry none.
 */
export async function aetherFetch(
  input: RequestInfo | URL,
  init?: RequestInit & {
    enableOfflineFallback?: boolean;
    aetherAuth?: AetherAuthInit;
  },
): Promise<Response> {
  const u = typeof input === 'string' ? input.trim() : input;
  if (!u || u === 'undefined') {
    return new Response(JSON.stringify({error: 'Invalid URL: undefined'}), {
      status: 400,
      headers: {'Content-Type': 'application/json'},
    });
  }
  const {aetherAuth, ...rest} = init ?? {};
  const reqInit: RequestInit = {...rest};
  const reqHeaders: Record<string, string> = {
    'X-Aether-Platform': 'web',
    'X-Aether-Client-SDK-Version': '2.0.0',
    'X-Aether-App-Version': (window as any).Aether?.appVersion ?? '1.0.0',
  };
  if (reqInit.headers) {
    new Headers(reqInit.headers).forEach((v, k) => {
      reqHeaders[k] = v;
    });
  }
  reqInit.headers = reqHeaders;
  if (aetherAuth) {
    return sendWithCredentials(
      (i, r) => fetch(i, r),
      input,
      reqInit,
      aetherAuth,
    );
  }
  return fetch(input, reqInit);
}

/** Installs `Aether.fetch` unless a plugin already did (or wrapped it). */
export function installAetherFetch(): void {
  if (typeof window === 'undefined') return;
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.fetch ??= aetherFetch;
  win.Aether.registerCredentialProvider ??= registerCredentialProvider;
  win.Aether.clearCachedCredentials ??= clearCachedCredentials;
  installAetherAuth();
}
