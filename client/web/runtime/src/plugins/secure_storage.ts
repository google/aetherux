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
 * `Aether.secureStorage` (write-only: `set`, `has`, `remove` — deliberately no
 * `get()`) and scoped host-side `secretHeaders` injection on `fetch()`.
 *
 * Browsers have no hardware-backed secret store without a backend or user
 * passphrase. For persistence parity with iOS Keychain and Android Keystore,
 * Web backs `Aether.secureStorage` with `localStorage` under a dedicated
 * origin-namespaced prefix, relying on same-origin isolation, CSP, strict
 * exact-match `allowedHosts`, forced `redirect: 'error'`, and no readback API.
 *
 * Opt-in plugin (`"web": { "plugins": { "secure_storage": true } }`) so apps
 * that do not store secrets pay zero bundle bytes.
 */

import {isRuntimeRouteTrusted} from './common';

const STORAGE_PREFIX = '__aether_sec__:';
const MAX_KEY_BYTES = 64;
const MAX_VALUE_BYTES = 16 * 1024;
const MAX_ALLOWED_HOSTS = 32;
const MAX_HOST_BYTES = 253;
const MAX_SECRET_HEADERS = 16;
const MAX_HEADER_NAME_BYTES = 128;
const MAX_PREFIX_BYTES = 128;

const KEY_RE = /^[A-Za-z0-9._-]{1,64}$/;
const TOKEN_RE = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]{1,128}$/;
const HOST_CHARS_RE = /^[a-z0-9.-]+$/;
const CTRL_RE = /[\r\n\0]/;

const FORBIDDEN_SECRET_HEADERS = new Set([
  'cookie',
  'host',
  'origin',
  'referer',
  'set-cookie',
  'set-cookie2',
  'connection',
  'content-length',
  'transfer-encoding',
  'keep-alive',
  'te',
  'trailer',
  'upgrade',
  'expect',
]);

export interface SecretHeaderRef {
  headerName: string;
  secretKey: string;
  prefix?: string;
}

export interface SecureStorageSetOptions {
  allowedHosts: string[];
}

export interface SecureStorageAPI {
  set(key: string, value: string, options: SecureStorageSetOptions): Promise<void>;
  has(key: string): Promise<boolean>;
  remove(key: string): Promise<void>;
}

function makeSecurityError(message: string): Error {
  const err = new Error(message);
  err.name = 'SecurityError';
  return err;
}

function utf8ByteLength(s: string): number {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      const next = s.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        n += 4;
        i++;
      } else {
        n += 3;
      }
    } else {
      n += 3;
    }
  }
  return n;
}

function isStrictLoopbackHost(host: string): boolean {
  const trimmed = host.trim().toLowerCase();
  return trimmed === '127.0.0.1' || trimmed === 'localhost' || trimmed === '::1' || trimmed === '[::1]';
}

function normalizeAllowedHost(raw: string): string | null {
  if (!raw || raw.length > MAX_HOST_BYTES) return null;
  for (let i = 0; i < raw.length; i++) {
    const c = raw.charCodeAt(i);
    if (c <= 0x20 || c >= 0x7f) return null;
    if (
      raw[i] === '*' ||
      raw[i] === '/' ||
      raw[i] === '\\' ||
      raw[i] === '?' ||
      raw[i] === '#' ||
      raw[i] === '@' ||
      raw[i] === ';' ||
      raw[i] === ',' ||
      raw[i] === '%'
    ) {
      return null;
    }
  }
  const lower = raw.toLowerCase();
  if (lower.startsWith('[') || lower.endsWith(']')) {
    if (!(lower.startsWith('[') && lower.endsWith(']'))) return null;
    return lower.slice(1, -1) === '::1' ? '::1' : null;
  }
  if (lower === '::1') return '::1';
  if (lower.includes(':') || lower.includes('[') || lower.includes(']')) return null;
  if (lower.startsWith('.') || lower.endsWith('.') || lower.includes('..')) return null;
  if (!HOST_CHARS_RE.test(lower)) return null;
  return lower;
}

function isForbiddenSecretHeader(lower: string): boolean {
  return (
    FORBIDDEN_SECRET_HEADERS.has(lower) ||
    lower.startsWith('proxy-') ||
    lower.startsWith('sec-')
  );
}

function isMcpGuestWindow(win: any): boolean {
  if (!win) return false;
  if (win.AetherPlugins?.mcp_app_guest != null) return true;
  if (!win.parent) return false;
  if (win.parent === win && win.__AE_MCP_NATIVE_HOST__ !== true) return false;
  if (win.__AE_MCP_APP__ === true) return true;
  try {
    return new URLSearchParams(win.location?.search || '').get('aether_mcp_app') === '1';
  } catch {
    return false;
  }
}

function assertTrustedOrigin(win: any, feature: string): string {
  if (!win || !isRuntimeRouteTrusted(win) || isMcpGuestWindow(win)) {
    throw makeSecurityError(`SecurityError: ${feature} is only available on trusted routes`);
  }
  let origin = '';
  try {
    origin = String(win.location?.origin || '');
  } catch {
    origin = '';
  }
  if (!origin || origin === 'null') {
    throw makeSecurityError(`SecurityError: ${feature} is unavailable in an opaque origin`);
  }
  return origin;
}

function storageSlot(origin: string, key: string): string {
  return `${STORAGE_PREFIX}${utf8ByteLength(origin)}:${origin}:${key}`;
}

function getLocalStore(win: any): Storage {
  let store: Storage | undefined;
  try {
    store = win.localStorage;
  } catch {
    throw makeSecurityError('SecurityError: localStorage is unavailable');
  }
  if (!store || typeof store.getItem !== 'function') {
    throw makeSecurityError('SecurityError: localStorage is unavailable');
  }
  return store;
}

function readStoredEntry(
  store: Storage,
  slot: string,
  key: string,
): {value: string; allowedHosts: string[]} | null {
  let raw: string | null;
  try {
    raw = store.getItem(slot);
  } catch {
    throw new Error(`Failed to read secret '${key}'`);
  }
  if (raw === null) return null;
  try {
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return null;
    if (typeof parsed.v !== 'string' || !Array.isArray(parsed.h)) return null;
    const hosts: string[] = [];
    for (const h of parsed.h) {
      if (typeof h !== 'string') return null;
      const norm = normalizeAllowedHost(h);
      if (norm) hosts.push(norm);
    }
    return {value: parsed.v, allowedHosts: hosts};
  } catch {
    throw new Error(`Failed to read secret '${key}'`);
  }
}

function createHeaders(win: any, init?: HeadersInit): Headers {
  const Ctor = win?.Headers ?? Headers;
  return init !== undefined ? new Ctor(init) : new Ctor();
}

export function installSecureStorage(targetWin?: any): () => void {
  const win = targetWin ?? (typeof window !== 'undefined' ? window : undefined);
  if (!win) return () => {};
  if (typeof win.__ae_sec_dispose === 'function') {
    return win.__ae_sec_dispose;
  }

  const api: SecureStorageAPI = Object.freeze({
    async set(key: string, value: string, options: SecureStorageSetOptions): Promise<void> {
      const origin = assertTrustedOrigin(win, 'Aether.secureStorage');
      if (typeof key !== 'string' || !KEY_RE.test(key) || key.length > MAX_KEY_BYTES) {
        throw new TypeError('Aether.secureStorage.set: key must match ^[A-Za-z0-9._-]{1,64}$');
      }
      if (typeof value !== 'string') {
        throw new TypeError('Aether.secureStorage.set: value must be a non-empty string');
      }
      if (value.length === 0 || value.length > MAX_VALUE_BYTES || utf8ByteLength(value) > MAX_VALUE_BYTES) {
        throw new RangeError(
          `Aether.secureStorage.set: value must be 1 to ${MAX_VALUE_BYTES} bytes`,
        );
      }
      if (CTRL_RE.test(value)) {
        throw new TypeError('Aether.secureStorage.set: value must not contain CR, LF, or NUL');
      }
      if (!options || typeof options !== 'object' || !Array.isArray(options.allowedHosts)) {
        throw new TypeError(
          'Aether.secureStorage.set: options.allowedHosts must be a non-empty array',
        );
      }
      if (
        options.allowedHosts.length === 0 ||
        options.allowedHosts.length > MAX_ALLOWED_HOSTS
      ) {
        throw new RangeError(
          `Aether.secureStorage.set: allowedHosts must contain 1 to ${MAX_ALLOWED_HOSTS} exact hostnames`,
        );
      }
      const seen = new Set<string>();
      const hosts: string[] = [];
      for (const rawHost of options.allowedHosts) {
        if (typeof rawHost !== 'string') {
          throw new TypeError('Aether.secureStorage.set: allowedHosts entries must be strings');
        }
        const norm = normalizeAllowedHost(rawHost);
        if (!norm) {
          throw new TypeError(
            'Aether.secureStorage.set: allowedHosts entry must be an exact hostname without wildcards, schemes, paths, or ports',
          );
        }
        if (!seen.has(norm)) {
          seen.add(norm);
          hosts.push(norm);
        }
      }
      const store = getLocalStore(win);
      const slot = storageSlot(origin, key);
      const serialized = JSON.stringify({v: value, h: hosts});
      try {
        store.setItem(slot, serialized);
      } catch (err: any) {
        const name = err?.name === 'QuotaExceededError' ? 'QuotaExceededError' : 'SecurityError';
        const wrapped = new Error(`Aether.secureStorage.set failed for key '${key}'`);
        wrapped.name = name;
        throw wrapped;
      }
    },

    async has(key: string): Promise<boolean> {
      const origin = assertTrustedOrigin(win, 'Aether.secureStorage');
      if (typeof key !== 'string' || !KEY_RE.test(key) || key.length > MAX_KEY_BYTES) {
        throw new TypeError('Aether.secureStorage.has: key must match ^[A-Za-z0-9._-]{1,64}$');
      }
      const store = getLocalStore(win);
      try {
        return store.getItem(storageSlot(origin, key)) !== null;
      } catch {
        throw new Error(`Aether.secureStorage.has failed for key '${key}'`);
      }
    },

    async remove(key: string): Promise<void> {
      const origin = assertTrustedOrigin(win, 'Aether.secureStorage');
      if (typeof key !== 'string' || !KEY_RE.test(key) || key.length > MAX_KEY_BYTES) {
        throw new TypeError('Aether.secureStorage.remove: key must match ^[A-Za-z0-9._-]{1,64}$');
      }
      const store = getLocalStore(win);
      try {
        store.removeItem(storageSlot(origin, key));
      } catch {
        throw new Error(`Aether.secureStorage.remove failed for key '${key}'`);
      }
    },
  });

  win.Aether = win.Aether ?? {};
  win.Aether.secureStorage = api;

  const rawFetch = typeof win.fetch === 'function' ? win.fetch : null;
  const origFetch = rawFetch ? rawFetch.bind(win) : null;
  let wrappedFetch: ((input: RequestInfo | URL, init?: any) => Promise<Response>) | null = null;
  if (origFetch) {
    wrappedFetch = async (input: RequestInfo | URL, init?: any): Promise<Response> => {
      const rawSecretHeaders = init?.secretHeaders;
      if (rawSecretHeaders === undefined || rawSecretHeaders === null) {
        return origFetch(input, init);
      }
      if (!Array.isArray(rawSecretHeaders)) {
        throw new TypeError('fetch: secretHeaders must be an array');
      }
      if (rawSecretHeaders.length === 0) {
        const {secretHeaders: _unused, ...rest} = init;
        return origFetch(input, rest);
      }
      const origin = assertTrustedOrigin(win, 'secretHeaders');
      if (rawSecretHeaders.length > MAX_SECRET_HEADERS) {
        throw new RangeError(
          `fetch: secretHeaders exceeds maximum of ${MAX_SECRET_HEADERS} entries`,
        );
      }
      const rawUrl =
        typeof input === 'string'
          ? input
          : input instanceof URL
            ? input.href
            : String((input as Request)?.url ?? '');
      let parsed: URL;
      try {
        parsed = new URL(rawUrl, win.location?.href || origin);
      } catch {
        throw new TypeError('Invalid url parameters');
      }
      const scheme = parsed.protocol.toLowerCase();
      const rawHost = parsed.hostname || '';
      const normHost = normalizeAllowedHost(rawHost);
      const schemeOk =
        scheme === 'https:' || (scheme === 'http:' && isStrictLoopbackHost(rawHost));
      if (!schemeOk || !normHost) {
        throw makeSecurityError(
          'SecurityError: secretHeaders require https (or loopback http)',
        );
      }
      const store = getLocalStore(win);
      const resolvedHeaders = new Map<string, {name: string; value: string}>();
      for (const item of rawSecretHeaders) {
        if (!item || typeof item !== 'object') {
          throw new TypeError('fetch: each secretHeaders entry must be an object');
        }
        const headerName = item.headerName;
        if (
          typeof headerName !== 'string' ||
          headerName.length === 0 ||
          headerName.length > MAX_HEADER_NAME_BYTES ||
          !TOKEN_RE.test(headerName)
        ) {
          throw new TypeError(
            'fetch: secretHeaders headerName is not a valid HTTP header token',
          );
        }
        const lower = headerName.toLowerCase();
        if (isForbiddenSecretHeader(lower)) {
          throw makeSecurityError(
            `SecurityError: header '${headerName}' may not be set via secretHeaders`,
          );
        }
        if (resolvedHeaders.has(lower)) {
          throw new TypeError(`fetch: duplicate secretHeaders entry '${headerName}'`);
        }
        const secretKey = item.secretKey;
        if (typeof secretKey !== 'string' || !KEY_RE.test(secretKey)) {
          throw new TypeError('fetch: secretHeaders secretKey is invalid');
        }
        const prefix = item.prefix === undefined || item.prefix === null ? '' : item.prefix;
        if (
          typeof prefix !== 'string' ||
          prefix.length > MAX_PREFIX_BYTES ||
          utf8ByteLength(prefix) > MAX_PREFIX_BYTES ||
          CTRL_RE.test(prefix)
        ) {
          throw new TypeError('fetch: secretHeaders prefix is invalid');
        }
        const entry = readStoredEntry(store, storageSlot(origin, secretKey), secretKey);
        if (!entry) {
          throw new Error(`Secret '${secretKey}' was not found in secure storage`);
        }
        if (!entry.allowedHosts.includes(normHost)) {
          throw makeSecurityError(
            `SecurityError: secret '${secretKey}' is not allowed for host '${rawHost}'`,
          );
        }
        if (CTRL_RE.test(entry.value)) {
          throw new TypeError(`Secret '${secretKey}' contains invalid characters`);
        }
        resolvedHeaders.set(lower, {name: headerName, value: prefix + entry.value});
      }
      const {secretHeaders: _stripped, headers: initHeaders, ...rest} = init;
      const merged = createHeaders(
        win,
        typeof input === 'object' && input !== null && 'headers' in input
          ? (input as Request).headers
          : undefined,
      );
      if (initHeaders !== undefined && initHeaders !== null) {
        const extra = createHeaders(win, initHeaders);
        extra.forEach((v, k) => merged.set(k, v));
      }
      resolvedHeaders.forEach(({name, value}, lower) => {
        merged.delete(lower);
        merged.set(name, value);
      });
      // Browsers follow redirects transparently and do not strip non-Authorization headers
      // (such as `x-api-key` or `x-goog-api-key`) across origins; fail closed on any 3xx.
      return origFetch(input, {
        ...rest,
        headers: merged,
        redirect: 'error',
      });
    };
    win.fetch = wrappedFetch;
  }

  const dispose = (): void => {
    if (rawFetch && wrappedFetch && win.fetch === wrappedFetch) {
      win.fetch = rawFetch;
    }
    if (win.Aether?.secureStorage === api) {
      delete win.Aether.secureStorage;
    }
    if (win.__ae_sec_dispose === dispose) {
      delete win.__ae_sec_dispose;
    }
  };
  win.__ae_sec_dispose = dispose;
  return dispose;
}

const secureStoragePlugin = {
  name: 'secure_storage',
  init: () => {
    installSecureStorage();
  },
  installSecureStorage,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.secure_storage = secureStoragePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('secure_storage', secureStoragePlugin);
  }
  installSecureStorage(win);
}
