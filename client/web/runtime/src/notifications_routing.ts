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
 * Pure, DOM-free notification payload parsing, route validation, VAPID key
 * decoding, and tap deduplication shared by `src/plugins/notifications.ts` and
 * `src/sw.ts` (`STATE_SEMANTICS.md` §25).
 *
 * Mirrors `aether_common::notifications` (`common/src/notifications.rs`) and
 * passes `conformance/testdata/notifications_tap_routing_corpus.json`.
 */

/** Default push token registration endpoint (`STATE_SEMANTICS.md` §24). */
export const DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT =
  '/_aether/api/v1/push/register';
/** Default push token unregistration endpoint (`STATE_SEMANTICS.md` §24). */
export const DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT =
  '/_aether/api/v1/push/unregister';
/** Maximum number of recently tapped notification IDs retained for deduplication. */
export const MAX_TRACKED_NOTIFICATION_IDS = 128;

const ROUTE_TRIM_RE = /^[ \t\n\r\x0b\x0c]+|[ \t\n\r\x0b\x0c]+$/g;
const ROUTE_CONTROL_RE = /[\x00-\x1f\x7f\\]/;
const ROUTE_EXTENSIONS = [
  '.tsx',
  '.jsx',
  '.kt',
  '.kts',
  '.html',
  '.htm',
  '.md',
  '.json',
  '.pb',
];

function stripRouteExtensions(name: string): string {
  let stem = name;
  for (;;) {
    const ext = ROUTE_EXTENSIONS.find((e) => stem.endsWith(e));
    if (ext === undefined) return stem;
    stem = stem.slice(0, -ext.length);
  }
}

/**
 * Canonical route key without leading slash (`'index'` for `/`), or `null` when
 * `route` is malformed, contains empty segments (`//`), traverses above root,
 * or carries control/double-encoded bytes. Mirrors `aether_common::route::route_trust_key`.
 */
export function routeTrustKey(route: string): string | null {
  const trimmed = String(route ?? '').replace(ROUTE_TRIM_RE, '');
  if (ROUTE_CONTROL_RE.test(trimmed)) return null;
  const cut = trimmed.search(/[?#]/);
  let body = cut === -1 ? trimmed : trimmed.slice(0, cut);
  if (body.startsWith('/')) body = body.slice(1);
  if (body.endsWith('/')) body = body.slice(0, -1);

  const segments: string[] = [];
  if (body !== '') {
    for (const raw of body.split('/')) {
      if (raw === '') return null;
      let seg: string;
      try {
        seg = raw.includes('%') ? decodeURIComponent(raw) : raw;
      } catch {
        return null;
      }
      if (ROUTE_CONTROL_RE.test(seg) || /[/%?#]/.test(seg)) return null;
      if (seg === '.') continue;
      if (seg === '..') {
        if (segments.length === 0) return null;
        segments.pop();
        continue;
      }
      segments.push(seg);
    }
  }
  if (segments.length > 0) {
    const last = segments.length - 1;
    const stem = stripRouteExtensions(segments[last]);
    if (stem === '') return null;
    segments[last] = stem;
  }
  return segments.length === 0 ? 'index' : segments.join('/');
}

function routePatternMatches(key: string, pattern: string): boolean {
  const p = String(pattern ?? '').replace(ROUTE_TRIM_RE, '');
  if (p === '') return false;
  if (p === '*' || p === '/*') return true;
  const wildcard = p.endsWith('*');
  const patternKey = routeTrustKey(wildcard ? p.slice(0, -1) : p);
  if (patternKey === null) return false;
  return key === patternKey || (wildcard && key.startsWith(patternKey + '/'));
}

function dynamicSegmentsMatch(
  patSegs: readonly string[],
  candSegs: readonly string[],
): boolean {
  let pi = 0;
  let ci = 0;
  while (pi < patSegs.length) {
    const p = patSegs[pi];
    if (p.startsWith('[[...') && p.endsWith(']]')) {
      return pi + 1 === patSegs.length;
    }
    if (p.startsWith('[...') && p.endsWith(']')) {
      return pi + 1 === patSegs.length && ci < candSegs.length;
    }
    if (ci >= candSegs.length) {
      return false;
    }
    const isSingleParam =
      (p.startsWith('[') && p.endsWith(']') && p.length > 2) ||
      p.startsWith(':');
    if (!isSingleParam && p !== candSegs[ci]) {
      return false;
    }
    pi += 1;
    ci += 1;
  }
  return ci === candSegs.length;
}

/**
 * Checks whether canonical `candidateKey` belongs to `allowedRoutes` (exact
 * route, prefix wildcard `docs/*`, dynamic segment `[id]` / `:id`, or catch-all
 * `[...slug]` / `[[...slug]]`). Never allows bare `*` or `/*`.
 */
export function isAppRouteAllowed(
  candidateKey: string,
  allowedRoutes: readonly string[],
): boolean {
  if (
    !candidateKey ||
    !Array.isArray(allowedRoutes) ||
    allowedRoutes.length === 0
  ) {
    return false;
  }
  const candSegs = candidateKey.split('/').filter((s) => s.length > 0);
  for (const rawPattern of allowedRoutes) {
    if (typeof rawPattern !== 'string') continue;
    const pat = rawPattern.trim();
    if (!pat) continue;
    if (pat.includes('*')) {
      if (
        pat !== '*' &&
        pat !== '/*' &&
        routePatternMatches(candidateKey, pat)
      ) {
        return true;
      }
      continue;
    }
    if (!pat.includes('[') && !pat.includes(':')) {
      const patKey = routeTrustKey(pat);
      if (patKey !== null && patKey === candidateKey) {
        return true;
      }
      continue;
    }
    let clean = pat.replace(/^\/+|\/+$/g, '');
    for (const ext of ROUTE_EXTENSIONS) {
      if (clean.endsWith(ext)) {
        clean = clean.slice(0, -ext.length);
        break;
      }
    }
    const patSegs = clean.split('/').filter((s) => s.length > 0);
    if (patSegs.length > 1 && patSegs[patSegs.length - 1] === 'index') {
      if (dynamicSegmentsMatch(patSegs.slice(0, -1), candSegs)) {
        return true;
      }
    }
    if (patSegs.length === 0) {
      patSegs.push('index');
    }
    if (dynamicSegmentsMatch(patSegs, candSegs)) {
      return true;
    }
  }
  return false;
}

/** Parsed `aether` push notification payload (`STATE_SEMANTICS.md` §24). */
export interface NotificationPayload {
  id: string;
  route: string;
  params: Record<string, string>;
  channel: string;
  title: string;
  body: string;
}

/** Canonical navigation target resolved from a notification payload. */
export interface ResolvedNotificationRoute {
  route: string;
  params: Record<string, string>;
  fullRoute: string;
}

/** Outcome of evaluating a notification tap against `allowedRoutes` and deduplication state. */
export type NotificationTapDecision =
  | {decision: 'cold_start'; target: ResolvedNotificationRoute}
  | {decision: 'warm_navigate'; target: ResolvedNotificationRoute}
  | {decision: 'ignored_duplicate'}
  | {decision: 'ignored_route'};

function scalarStringField(val: unknown): string {
  if (val === undefined || val === null) return '';
  if (typeof val === 'string') return val.trim();
  throw new Error('expected string field in aether payload');
}

function extractApsAlert(aps: unknown): {title?: string; body?: string} {
  if (!aps || typeof aps !== 'object' || Array.isArray(aps)) return {};
  const alert = (aps as Record<string, unknown>).alert;
  if (typeof alert === 'string') return {body: alert};
  if (alert && typeof alert === 'object' && !Array.isArray(alert)) {
    const obj = alert as Record<string, unknown>;
    return {
      title: typeof obj.title === 'string' ? obj.title : undefined,
      body: typeof obj.body === 'string' ? obj.body : undefined,
    };
  }
  return {};
}

function firstNonEmpty(candidates: ReadonlyArray<string | undefined>): string {
  for (const c of candidates) {
    if (typeof c === 'string' && c.length > 0) return c;
  }
  return '';
}

/**
 * Parses a push payload from a JSON string or decoded object. Supports:
 * 1. Standard envelope `{title, body, aether: {route, params, channel, id}}`
 * 2. Stringified `aether` JSON map `{aether: "{\"route\":\"/watch\"}"}`
 * 3. Direct inner `aether` object `{route, params, id}`
 */
export function parseNotificationPayload(
  input: string | unknown,
): NotificationPayload {
  const val = typeof input === 'string' ? JSON.parse(input) : input;
  if (!val || typeof val !== 'object' || Array.isArray(val)) {
    throw new Error('notification payload must be a JSON object');
  }
  const obj = val as Record<string, unknown>;
  let aetherObj: Record<string, unknown>;
  const rawAether = obj.aether;
  if (rawAether === undefined || rawAether === null) {
    aetherObj = obj;
  } else if (typeof rawAether === 'string') {
    const parsedInner = JSON.parse(rawAether);
    if (
      !parsedInner ||
      typeof parsedInner !== 'object' ||
      Array.isArray(parsedInner)
    ) {
      throw new Error('stringified aether field must decode to a JSON object');
    }
    aetherObj = parsedInner as Record<string, unknown>;
  } else if (typeof rawAether === 'object' && !Array.isArray(rawAether)) {
    aetherObj = rawAether as Record<string, unknown>;
  } else {
    throw new Error('aether field must be an object or JSON string');
  }

  const id = scalarStringField(aetherObj.id);
  const route = scalarStringField(aetherObj.route);
  const channel = scalarStringField(aetherObj.channel);

  const rawParams = aetherObj.params;
  const unsortedParams: Array<[string, string]> = [];
  if (rawParams === undefined || rawParams === null) {
    // Empty params.
  } else if (typeof rawParams === 'string' && rawParams.trim() === '') {
    // Empty stringified params.
  } else if (typeof rawParams === 'object' && !Array.isArray(rawParams)) {
    for (const [rawKey, rawVal] of Object.entries(
      rawParams as Record<string, unknown>,
    )) {
      const key = rawKey.trim();
      if (!key || rawVal === null || rawVal === undefined) continue;
      if (typeof rawVal === 'string') {
        unsortedParams.push([key, rawVal]);
      } else if (typeof rawVal === 'boolean' || typeof rawVal === 'number') {
        if (typeof rawVal === 'number' && !Number.isFinite(rawVal)) {
          throw new Error(`aether.params.${key} must be finite`);
        }
        unsortedParams.push([key, String(rawVal)]);
      } else {
        throw new Error(
          `aether.params.${key} must be a string, number, boolean, or null`,
        );
      }
    }
  } else {
    throw new Error('aether.params must be a JSON object');
  }

  unsortedParams.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const params: Record<string, string> = {};
  for (const [k, v] of unsortedParams) {
    params[k] = v;
  }

  const aps = extractApsAlert(obj.aps);
  const title = firstNonEmpty([
    typeof obj.title === 'string' ? obj.title : undefined,
    aps.title,
    typeof aetherObj.title === 'string' ? aetherObj.title : undefined,
  ]);
  const body = firstNonEmpty([
    typeof obj.body === 'string' ? obj.body : undefined,
    aps.body,
    typeof aetherObj.body === 'string' ? aetherObj.body : undefined,
  ]);

  return {id, route, params, channel, title, body};
}

function percentEncodeQueryComponent(s: string): string {
  const bytes = new TextEncoder().encode(s);
  const hex = '0123456789ABCDEF';
  let out = '';
  for (let i = 0; i < bytes.length; i++) {
    const b = bytes[i];
    const isUnreserved =
      (b >= 0x30 && b <= 0x39) ||
      (b >= 0x41 && b <= 0x5a) ||
      (b >= 0x61 && b <= 0x7a) ||
      b === 0x2d ||
      b === 0x5f ||
      b === 0x2e ||
      b === 0x7e;
    if (isUnreserved) {
      out += String.fromCharCode(b);
    } else {
      out += '%' + hex[(b >> 4) & 0x0f] + hex[b & 0x0f];
    }
  }
  return out;
}

function hexValue(code: number): number {
  if (code >= 0x30 && code <= 0x39) return code - 0x30;
  if (code >= 0x41 && code <= 0x46) return code - 0x41 + 10;
  if (code >= 0x61 && code <= 0x66) return code - 0x61 + 10;
  return -1;
}

function percentDecodeQueryComponent(s: string): string | null {
  const inputBytes = new TextEncoder().encode(s);
  const out = new Uint8Array(inputBytes.length);
  let writeIdx = 0;
  let i = 0;
  while (i < inputBytes.length) {
    const b = inputBytes[i];
    if (b === 0x2b) {
      out[writeIdx++] = 0x20;
      i += 1;
    } else if (b === 0x25) {
      if (i + 2 >= inputBytes.length) return null;
      const hi = hexValue(inputBytes[i + 1]);
      const lo = hexValue(inputBytes[i + 2]);
      if (hi < 0 || lo < 0) return null;
      out[writeIdx++] = (hi << 4) | lo;
      i += 3;
    } else {
      out[writeIdx++] = b;
      i += 1;
    }
  }
  try {
    return new TextDecoder('utf-8', {fatal: true}).decode(
      out.subarray(0, writeIdx),
    );
  } catch {
    return null;
  }
}

/**
 * Resolves and validates `payload.route` + `payload.params` against
 * `allowedRoutes` (`STATE_SEMANTICS.md` §25 Rule 3). Fails closed when
 * `allowedRoutes` is empty or does not match the canonical route key.
 */
export function resolveNotificationRoute(
  payload: NotificationPayload,
  allowedRoutes: readonly string[],
): ResolvedNotificationRoute | null {
  const raw = String(payload.route ?? '').trim();
  if (
    !raw ||
    !raw.startsWith('/') ||
    raw.startsWith('//') ||
    raw.includes('#')
  ) {
    return null;
  }
  const qIdx = raw.indexOf('?');
  const rawPath = qIdx >= 0 ? raw.slice(0, qIdx) : raw;
  const rawQuery = qIdx >= 0 ? raw.slice(qIdx + 1) : null;

  const candidateKey = routeTrustKey(rawPath);
  if (candidateKey === null) return null;
  if (!isAppRouteAllowed(candidateKey, allowedRoutes)) {
    return null;
  }

  const mergedMap = new Map<string, string>();
  if (rawQuery !== null) {
    for (const pair of rawQuery.split('&')) {
      if (!pair) continue;
      const eqIdx = pair.indexOf('=');
      const k = eqIdx >= 0 ? pair.slice(0, eqIdx) : pair;
      const v = eqIdx >= 0 ? pair.slice(eqIdx + 1) : '';
      const dk = percentDecodeQueryComponent(k);
      const dv = percentDecodeQueryComponent(v);
      if (dk === null || dv === null) return null;
      if (dk.length > 0) {
        mergedMap.set(dk, dv);
      }
    }
  }
  for (const [k, v] of Object.entries(payload.params ?? {})) {
    if (k.length > 0) {
      mergedMap.set(k, v);
    }
  }

  const sortedKeys = Array.from(mergedMap.keys()).sort((a, b) =>
    a < b ? -1 : a > b ? 1 : 0,
  );
  const params: Record<string, string> = {};
  const encodedPairs: string[] = [];
  for (const k of sortedKeys) {
    const v = mergedMap.get(k)!;
    params[k] = v;
    encodedPairs.push(
      `${percentEncodeQueryComponent(k)}=${percentEncodeQueryComponent(v)}`,
    );
  }

  const route = candidateKey === 'index' ? '/' : `/${candidateKey}`;
  const fullRoute =
    encodedPairs.length === 0 ? route : `${route}?${encodedPairs.join('&')}`;
  return {route, params, fullRoute};
}

/** Bounded FIFO tracker suppressing duplicate notification taps with the same `id`. */
export class NotificationTapDeduper {
  private readonly seenIds: string[] = [];

  evaluateTap(
    payload: NotificationPayload,
    allowedRoutes: readonly string[],
    coldStart: boolean,
  ): NotificationTapDecision {
    const id = String(payload.id ?? '').trim();
    if (id.length > 0 && this.seenIds.includes(id)) {
      return {decision: 'ignored_duplicate'};
    }
    const target = resolveNotificationRoute(payload, allowedRoutes);
    if (target === null) {
      return {decision: 'ignored_route'};
    }
    if (id.length > 0) {
      if (this.seenIds.length >= MAX_TRACKED_NOTIFICATION_IDS) {
        this.seenIds.shift();
      }
      this.seenIds.push(id);
    }
    return coldStart
      ? {decision: 'cold_start', target}
      : {decision: 'warm_navigate', target};
  }

  clear(): void {
    this.seenIds.length = 0;
  }
}

const B64_ALPHABET =
  'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

/** Decodes a base64url VAPID public key string into a `Uint8Array<ArrayBuffer>`. */
export function decodeVapidPublicKey(
  vapidPublicKey: string,
): Uint8Array<ArrayBuffer> {
  const trimmed = String(vapidPublicKey ?? '')
    .trim()
    .replace(/=+$/g, '');
  if (!trimmed || !/^[A-Za-z0-9\-_]+$/.test(trimmed)) {
    throw new Error('Invalid base64url VAPID public key');
  }
  const std = trimmed.replace(/-/g, '+').replace(/_/g, '/');
  const padLen = (4 - (std.length % 4)) % 4;
  const padded = std + '='.repeat(padLen);

  const outLen = (padded.length / 4) * 3 - padLen;
  const bytes = new Uint8Array(new ArrayBuffer(outLen));
  let writeIdx = 0;
  for (let i = 0; i < padded.length; i += 4) {
    const c0 = B64_ALPHABET.indexOf(padded[i]);
    const c1 = B64_ALPHABET.indexOf(padded[i + 1]);
    const c2 = padded[i + 2] === '=' ? 0 : B64_ALPHABET.indexOf(padded[i + 2]);
    const c3 = padded[i + 3] === '=' ? 0 : B64_ALPHABET.indexOf(padded[i + 3]);
    if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) {
      throw new Error('Invalid base64url character in VAPID public key');
    }
    const triplet = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
    if (writeIdx < outLen) bytes[writeIdx++] = (triplet >> 16) & 0xff;
    if (writeIdx < outLen) bytes[writeIdx++] = (triplet >> 8) & 0xff;
    if (writeIdx < outLen) bytes[writeIdx++] = triplet & 0xff;
  }
  return bytes;
}

/** Parsed page policy from `<script id="__AE_NOTIFICATIONS__" type="application/json">`. */
export interface WebNotificationsPagePolicy {
  registerEndpoint: string;
  unregisterEndpoint: string;
  foreground: 'banner' | 'action';
  vapidPublicKey: string;
  routes: string[];
}

/** Parses `#__AE_NOTIFICATIONS__` JSON text; returns `null` when absent or invalid. */
export function parseNotificationsPagePolicy(
  json: string | null | undefined,
): WebNotificationsPagePolicy | null {
  if (!json) return null;
  try {
    const raw = JSON.parse(json);
    if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
    const obj = raw as Record<string, unknown>;
    const registerEndpoint =
      typeof obj.register_endpoint === 'string' &&
      obj.register_endpoint.trim().length > 0
        ? obj.register_endpoint.trim()
        : DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT;
    const unregisterEndpoint =
      typeof obj.unregister_endpoint === 'string' &&
      obj.unregister_endpoint.trim().length > 0
        ? obj.unregister_endpoint.trim()
        : DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT;
    const foreground = obj.foreground === 'action' ? 'action' : 'banner';
    const vapidPublicKey =
      typeof obj.vapid_public_key === 'string'
        ? obj.vapid_public_key.trim()
        : '';
    const routes = Array.isArray(obj.routes)
      ? obj.routes.filter((r): r is string => typeof r === 'string')
      : [];
    return {
      registerEndpoint,
      unregisterEndpoint,
      foreground,
      vapidPublicKey,
      routes,
    };
  } catch {
    return null;
  }
}
