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

// The one mapping between an app route and the URL its page
// lives at: a port of `aether_common::route_url` (common/src/route_url.rs),
// which the bundler and the native client core use. Both are tested against
// tools/testing/testdata/route_url_vectors.json.
//
// The bundler writes each route's page as `<route>.html` (web) and
// `<route>.pb` (native), the root route as `index.*` and a directory route
// (`/docs/`) as `docs/index.*`, under the app's `base_path`. Shared rules:
// - Left exactly as given: an empty target, `#anchor`, `?query`-only, a URL
//   with a scheme, `//host`, and anything with a backslash or control byte.
// - A target without a leading `/` is app-root-relative.
// - `?query` and `#hash` are carried over.
// - Idempotent: a target already under `base_path` is treated as resolved.

/** Which page of a route a client fetches. */
export type RouteFormat = 'html' | 'pb';

/** How the address bar shows a route (`sys.url_style`). */
export type UrlStyle = 'clean' | 'html';

/** `ROUTE_EXTENSIONS` in common/src/route.rs, same order. */
const ROUTE_EXTENSIONS = [
  '.tsx',
  '.jsx',
  '.kt',
  '.kts',
  '.dart',
  '.html',
  '.htm',
  '.md',
  '.json',
  '.pb',
];

const ROUTE_TRIM_RE = /^[ \t\n\r\x0b\x0c]+|[ \t\n\r\x0b\x0c]+$/g;
const SCHEME_RE = /^[a-zA-Z][a-zA-Z0-9+.-]*:/;
const CONTROL_RE = /[\\\x00-\x1f\x7f]/;

/** `"html"` is `html`; anything else is `clean`. */
export function parseUrlStyle(raw: unknown): UrlStyle {
  return typeof raw === 'string' &&
    raw.replace(ROUTE_TRIM_RE, '').toLowerCase() === 'html'
    ? 'html'
    : 'clean';
}

/** `normalize_base_path`: a leading `/`, no trailing `/`, `''` at the root. */
export function normalizeBasePath(raw: unknown): string {
  const trimmed = String(raw ?? '')
    .replace(ROUTE_TRIM_RE, '')
    .replace(/^\/+|\/+$/g, '');
  return trimmed ? `/${trimmed}` : '';
}

function isPassthrough(target: string): boolean {
  return (
    target === '' ||
    target[0] === '#' ||
    target[0] === '?' ||
    target.startsWith('//') ||
    SCHEME_RE.test(target) ||
    CONTROL_RE.test(target)
  );
}

function splitSuffix(target: string): [string, string] {
  const i = target.search(/[?#]/);
  return i === -1 ? [target, ''] : [target.slice(0, i), target.slice(i)];
}

function rooted(path: string): string {
  return path.startsWith('/') ? path : `/${path}`;
}

function stripBase(path: string, base: string): string | null {
  if (!base || !path.startsWith(base)) return null;
  const rest = path.slice(base.length);
  return rest === '' || rest[0] === '/' ? rest : null;
}

function stripRouteExtension(path: string): string {
  for (const ext of ROUTE_EXTENSIONS) {
    if (path.endsWith(ext)) {
      const stripped = path.slice(0, -ext.length);
      if (stripped && !stripped.endsWith('/')) return stripped;
    }
  }
  return path;
}

/** Dot segments collapsed (`%2e` counts as `.`), repeated slashes removed. */
function collapseSegments(path: string): string {
  const trailingSlash = path.length > 1 && path.endsWith('/');
  const out: string[] = [];
  for (const seg of path.split('/')) {
    const dots = seg.length <= 6 ? seg.toLowerCase().replace(/%2e/g, '.') : '';
    if (seg === '' || dots === '.') continue;
    if (dots === '..') {
      out.pop();
      continue;
    }
    out.push(seg);
  }
  let joined = `/${out.join('/')}`;
  if (trailingSlash && joined !== '/') joined += '/';
  return joined;
}

function appRoutePath(path: string, base: string): string {
  const rest = stripBase(path, base);
  const inner = rest === null ? path : rest === '' ? '/' : rest;
  const collapsed = collapseSegments(inner);
  return collapsed.endsWith('/') ? collapsed : stripRouteExtension(collapsed);
}

/** The file a route's page is written to under `dist/`, without extension. */
export function routeFileStem(route: string): string {
  const path = appRoutePath(
    rooted(splitSuffix(String(route ?? '').replace(ROUTE_TRIM_RE, ''))[0]),
    '',
  );
  if (path === '/') return 'index';
  if (path.endsWith('/')) return `${path.slice(1, -1)}/index`;
  return path.slice(1);
}

/** The URL of `route`'s page in `format` under `basePath`. */
export function routeUrl(
  route: string,
  basePath: string,
  format: RouteFormat,
): string {
  const target = String(route ?? '').replace(ROUTE_TRIM_RE, '');
  if (isPassthrough(target)) return route;
  const base = normalizeBasePath(basePath);
  const [path, suffix] = splitSuffix(target);
  const stem = routeFileStem(appRoutePath(rooted(path), base));
  return `${base}/${stem}.${format}${suffix}`;
}

/** What the address bar shows for `route` under `basePath` in `style`. */
export function displayUrl(
  route: string,
  basePath: string,
  style: UrlStyle,
): string {
  const target = String(route ?? '').replace(ROUTE_TRIM_RE, '');
  if (isPassthrough(target)) return route;
  if (style === 'html') return routeUrl(route, basePath, 'html');
  const base = normalizeBasePath(basePath);
  const [path, suffix] = splitSuffix(target);
  return `${base}${appRoutePath(rooted(path), base)}${suffix}`;
}

/** The canonical route a page URL path names (inverse of the two above). */
export function urlRoute(urlPath: string, basePath: string): string {
  const target = String(urlPath ?? '').replace(ROUTE_TRIM_RE, '');
  if (isPassthrough(target)) return urlPath;
  const path = appRoutePath(
    rooted(splitSuffix(target)[0]),
    normalizeBasePath(basePath),
  );
  return path.length > 1 ? path.replace(/\/+$/, '') : path;
}

/** The URL of an app asset (app-root-relative) under `basePath`. */
export function assetUrl(path: string, basePath: string): string {
  const target = String(path ?? '').replace(ROUTE_TRIM_RE, '');
  if (isPassthrough(target)) return path;
  const base = normalizeBasePath(basePath);
  const [p, suffix] = splitSuffix(target);
  const collapsed = collapseSegments(rooted(p));
  return stripBase(collapsed, base) !== null
    ? `${collapsed}${suffix}`
    : `${base}${collapsed}${suffix}`;
}
