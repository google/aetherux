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

// Where this page's app lives: its `base_path` (`sys.base_path`) and URL style
// (`sys.url_style`), and root-absolute app URLs under it. Small and DOM-light
// so every chunk that builds a URL (plugins, the offline and push worker
// registration) can share it without the common plugin.

import {
  assetUrl,
  normalizeBasePath,
  parseUrlStyle,
  type UrlStyle,
} from './route_url';

function aetherSys(): {basePath?: unknown; urlStyle?: unknown} | undefined {
  return (
    window as unknown as {
      Aether?: {sys?: {basePath?: unknown; urlStyle?: unknown}};
    }
  ).Aether?.sys;
}

/**
 * The app's `base_path` for URLs this page builds (`sys.base_path` from
 * `__AE_SYSTEM__`): where its routes and assets live on its server or static
 * host. Applied only while the page itself is under it, so a server that also
 * answers the app at the root (AetherUX's `/_aether` showcase) keeps root links
 * at the root. A page that predates `sys.base_path` and is served under
 * `/_aether` keeps that base, as before.
 */
export function appBasePath(): string {
  if (typeof window === 'undefined') return '';
  const pathname = window.location?.pathname || '';
  const under = (base: string) =>
    !!base && (pathname === base || pathname.startsWith(`${base}/`));
  const sys = aetherSys();
  if (sys && typeof sys.basePath === 'string') {
    const base = normalizeBasePath(sys.basePath);
    return under(base) ? base : '';
  }
  return under('/_aether') ? '/_aether' : '';
}

/** How the address bar shows routes (`sys.url_style`): `html` or `clean`. */
export function appUrlStyle(): UrlStyle {
  if (typeof window === 'undefined') return 'clean';
  return parseUrlStyle(aetherSys()?.urlStyle);
}

/** A root-absolute app asset URL (`/_aether/...`, `/images/...`) under [appBasePath]. */
export function appAssetUrl(path: string): string {
  const base = appBasePath();
  return base && path.startsWith('/') && !path.startsWith('//')
    ? assetUrl(path, base)
    : path;
}

/**
 * The scope the app's service worker (`<base>/_aether/sw.js`) controls: the
 * app's base path, or the whole origin for an app at the root (and the legacy
 * `/_aether` showcase, whose server allows the worker the root).
 */
export function serviceWorkerScope(): string {
  const base = appBasePath();
  return base && base !== '/_aether' ? `${base}/` : '/';
}
