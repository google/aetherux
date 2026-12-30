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
 * Session-scoped opaque `BlobHandle`s (`Aether.blobs`) and binary body/response
 * helpers on `fetch()`, `Aether.device.showFilePicker({returnHandles: true})`,
 * and `Aether.share({blobId})`.
 *
 * Trusted, non-MCP-guest, non-opaque-origin windows only. Opt-in plugin
 * (`"web": { "plugins": { "blobs": true } }`) so apps that do not use blob
 * handles pay zero plugin bytes.
 */

import {isRuntimeRouteTrusted} from './common';

const DEFAULT_MAX_STORE_BYTES = 128 * 1024 * 1024;
const MAX_BLOB_COUNT = 512;
const DEFAULT_FETCH_MAX_BYTES = 32 * 1024 * 1024;
const MAX_MIME_BYTES = 256;
const MAX_NAME_BYTES = 255;
const MAX_MULTIPART_PARTS = 64;
const MAX_MULTIPART_NAME_BYTES = 256;
const MAX_SUBSTITUTIONS = 16;
const MAX_SUB_KEY_BYTES = 128;
const MAX_SUB_OCCURRENCES = 64;
const MAX_EXPANDED_BODY_BYTES = 128 * 1024 * 1024;
const BASE64_CHUNK_BYTES = 48 * 1024; // divisible by 3
const STRING_SLICE_BYTES = 3072; // divisible by 3

const BLOB_ID_RE =
  /^blob_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const MIME_RE = /^[a-z0-9.+_-]+\/[a-z0-9.+_-]+$/;
const PRINTABLE_ASCII_RE = /^[\x20-\x7E]+$/;
const MULTIPART_NAME_RE = /^[\x20\x21\x23-\x5B\x5D-\x7E]+$/;
const SAFE_IMAGE_MIMES = new Set([
  'image/png',
  'image/jpeg',
  'image/jpg',
  'image/gif',
  'image/webp',
  'image/avif',
]);

export interface BlobHandle {
  blobId: string;
  mimeType: string;
  byteLength: number;
  name?: string;
}

export interface BlobRegisterOptions {
  mimeType?: string;
  name?: string;
}

export interface BlobsAPI {
  register(data: Blob | Uint8Array | ArrayBuffer, options?: BlobRegisterOptions): Promise<BlobHandle>;
  read(blobId: string): Promise<Blob | null>;
  stat(blobId: string): Promise<BlobHandle | null>;
  release(blobId: string): Promise<void>;
  url(blobId: string): Promise<string | null>;
  setMaxStoreBytes(maxBytes: number): void;
}

function makeSecurityError(message: string): Error {
  const err = new Error(message);
  err.name = 'SecurityError';
  return err;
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

function utf8Encode(text: string): Uint8Array {
  if (typeof TextEncoder !== 'undefined') {
    return new TextEncoder().encode(text);
  }
  const out: number[] = [];
  for (let i = 0; i < text.length; i++) {
    let code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const low = text.charCodeAt(i + 1);
      if (low >= 0xdc00 && low <= 0xdfff) {
        code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
        i++;
      }
    }
    if (code <= 0x7f) {
      out.push(code);
    } else if (code <= 0x7ff) {
      out.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    } else if (code <= 0xffff) {
      out.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    } else {
      out.push(
        0xf0 | (code >> 18),
        0x80 | ((code >> 12) & 0x3f),
        0x80 | ((code >> 6) & 0x3f),
        0x80 | (code & 0x3f),
      );
    }
  }
  return new Uint8Array(out);
}

function sanitizeMimeType(raw: unknown): string {
  if (typeof raw !== 'string' || !raw) return 'application/octet-stream';
  const semi = raw.indexOf(';');
  const base = (semi >= 0 ? raw.slice(0, semi) : raw).trim().toLowerCase();
  if (!base || base.length > MAX_MIME_BYTES || !MIME_RE.test(base)) {
    return 'application/octet-stream';
  }
  return base;
}

function sanitizeName(raw: unknown): string {
  if (typeof raw !== 'string' || !raw) return '';
  let out = '';
  let utf8Len = 0;
  let lastDot = false;
  for (const ch of raw) {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp <= 0x1f || cp === 0x7f || cp === 0x2f || cp === 0x5c || cp === 0x22) {
      lastDot = false;
      continue;
    }
    if (cp === 0x2e && lastDot) continue;
    const chLen = cp <= 0x7f ? 1 : cp <= 0x7ff ? 2 : cp <= 0xffff ? 3 : 4;
    if (utf8Len + chLen > MAX_NAME_BYTES) break;
    out += ch;
    utf8Len += chLen;
    lastDot = cp === 0x2e;
  }
  return out.replace(/^\.+|\.+$/g, '').trim();
}

function randomHex(win: any, byteLen: number): string {
  const buf = new Uint8Array(byteLen);
  const cryptoObj = win?.crypto ?? (typeof crypto !== 'undefined' ? crypto : undefined);
  if (cryptoObj && typeof cryptoObj.getRandomValues === 'function') {
    cryptoObj.getRandomValues(buf);
  } else {
    throw makeSecurityError('SecurityError: crypto.getRandomValues is unavailable');
  }
  let hex = '';
  for (let i = 0; i < buf.length; i++) {
    hex += buf[i].toString(16).padStart(2, '0');
  }
  return hex;
}

function nextUuidV4(win: any): string {
  const cryptoObj = win?.crypto ?? (typeof crypto !== 'undefined' ? crypto : undefined);
  if (cryptoObj && typeof cryptoObj.randomUUID === 'function') {
    return String(cryptoObj.randomUUID()).toLowerCase();
  }
  const buf = new Uint8Array(16);
  if (!cryptoObj || typeof cryptoObj.getRandomValues !== 'function') {
    throw makeSecurityError('SecurityError: crypto.getRandomValues is unavailable');
  }
  cryptoObj.getRandomValues(buf);
  buf[6] = (buf[6] & 0x0f) | 0x40;
  buf[8] = (buf[8] & 0x3f) | 0x80;
  let out = '';
  for (let i = 0; i < 16; i++) {
    if (i === 4 || i === 6 || i === 8 || i === 10) out += '-';
    out += buf[i].toString(16).padStart(2, '0');
  }
  return out;
}

function encodeBase64Chunked(bytes: Uint8Array, btoaFn: (s: string) => string): string {
  if (bytes.byteLength === 0) return '';
  let result = '';
  for (let offset = 0; offset < bytes.byteLength; offset += BASE64_CHUNK_BYTES) {
    const end = Math.min(offset + BASE64_CHUNK_BYTES, bytes.byteLength);
    let binary = '';
    for (let i = offset; i < end; i += STRING_SLICE_BYTES) {
      const slice = bytes.subarray(i, Math.min(i + STRING_SLICE_BYTES, end));
      binary += String.fromCharCode.apply(null, slice as unknown as number[]);
    }
    result += btoaFn(binary);
  }
  return result;
}

async function blobToUint8Array(blob: Blob): Promise<Uint8Array> {
  if (typeof blob.arrayBuffer === 'function') {
    return new Uint8Array(await blob.arrayBuffer());
  }
  if (typeof FileReader !== 'undefined') {
    return new Promise<Uint8Array>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
      reader.onerror = () => reject(new Error('Failed to read blob'));
      reader.readAsArrayBuffer(blob);
    });
  }
  throw new Error('Blob.arrayBuffer is unavailable');
}

function cloneHandle(h: BlobHandle): BlobHandle {
  return h.name !== undefined
    ? {blobId: h.blobId, mimeType: h.mimeType, byteLength: h.byteLength, name: h.name}
    : {blobId: h.blobId, mimeType: h.mimeType, byteLength: h.byteLength};
}

interface BlobEntry {
  handle: BlobHandle;
  origin: string;
  blob: Blob;
  objectUrl: string | null;
}

export function installBlobs(targetWin?: any): () => void {
  const win = targetWin ?? (typeof window !== 'undefined' ? window : undefined);
  if (!win) return () => {};
  if (typeof win.__ae_blobs_dispose === 'function') {
    return win.__ae_blobs_dispose;
  }

  // Capture intrinsics at install time so prototype pollution or shadowed
  // `Request.url` properties cannot tamper with URL/header checks or URL hooks.
  const hasOwnFn = Object.prototype.hasOwnProperty;
  const hasOwn = (obj: unknown, prop: PropertyKey): boolean =>
    obj !== null &&
    (typeof obj === 'object' || typeof obj === 'function') &&
    hasOwnFn.call(obj, prop);
  const getOwn = (obj: unknown, prop: PropertyKey): unknown =>
    hasOwn(obj, prop) ? (obj as any)[prop] : undefined;
  const OrigHeaders = win.Headers ?? (typeof Headers !== 'undefined' ? Headers : undefined);
  const OrigURL = win.URL ?? (typeof URL !== 'undefined' ? URL : undefined);
  const OrigBlob = win.Blob ?? (typeof Blob !== 'undefined' ? Blob : undefined);
  const OrigFile = win.File ?? (typeof File !== 'undefined' ? File : undefined);
  const btoaFn: (s: string) => string =
    typeof win.btoa === 'function'
      ? win.btoa.bind(win)
      : (s: string) => btoa(s);
  const reqCtor = win.Request ?? (typeof Request !== 'undefined' ? Request : undefined);
  const reqProto = reqCtor?.prototype;
  const requestUrlGetter =
    reqProto && typeof reqProto === 'object'
      ? Object.getOwnPropertyDescriptor(reqProto, 'url')?.get
      : undefined;
  const requestHeadersGetter =
    reqProto && typeof reqProto === 'object'
      ? Object.getOwnPropertyDescriptor(reqProto, 'headers')?.get
      : undefined;
  const makeHeaders = (init?: HeadersInit): Headers =>
    init !== undefined ? new OrigHeaders(init) : new OrigHeaders();

  const entries = new Map<string, BlobEntry>();
  const safeBlobUrls = new Set<string>();
  const isSafeBlobUrl = (u: string): boolean =>
    isRuntimeRouteTrusted(win) && !isMcpGuestWindow(win) && safeBlobUrls.has(u);
  win.__ae_blob_urls = safeBlobUrls;
  win.__ae_is_safe_blob_url = isSafeBlobUrl;
  let maxStoreBytes = DEFAULT_MAX_STORE_BYTES;
  let totalBytes = 0;
  let filePickerPending = false;

  const remainingBytes = (): number => Math.max(0, maxStoreBytes - totalBytes);

  const revokeEntryUrl = (entry: BlobEntry): void => {
    if (!entry.objectUrl) return;
    safeBlobUrls.delete(entry.objectUrl);
    try {
      if (OrigURL && typeof OrigURL.revokeObjectURL === 'function') {
        OrigURL.revokeObjectURL(entry.objectUrl);
      }
    } catch {
      // Best-effort revoke.
    }
    entry.objectUrl = null;
  };

  const releaseAll = (): void => {
    for (const entry of entries.values()) {
      revokeEntryUrl(entry);
    }
    entries.clear();
    safeBlobUrls.clear();
    totalBytes = 0;
  };

  const getOwnedEntry = (blobId: unknown, origin: string): BlobEntry | null => {
    if (typeof blobId !== 'string' || !BLOB_ID_RE.test(blobId)) return null;
    const entry = entries.get(blobId);
    if (!entry || entry.origin !== origin) return null;
    return entry;
  };

  const registerBlob = (
    origin: string,
    blob: Blob,
    mimeType: string,
    name: string,
  ): BlobHandle => {
    const size = Number(blob.size) || 0;
    if (entries.size >= MAX_BLOB_COUNT) {
      throw new RangeError(`Blob count exceeds limit (${MAX_BLOB_COUNT})`);
    }
    if (size < 0 || totalBytes > maxStoreBytes - size) {
      throw new RangeError(`Blob exceeds session budget (${maxStoreBytes} bytes)`);
    }
    const blobId = `blob_${nextUuidV4(win)}`;
    const cleanMime = sanitizeMimeType(mimeType);
    const cleanName = sanitizeName(name);
    const storedBlob: Blob =
      blob.type === cleanMime ? blob : new OrigBlob([blob], {type: cleanMime});
    const handle: BlobHandle = cleanName
      ? {blobId, mimeType: cleanMime, byteLength: size, name: cleanName}
      : {blobId, mimeType: cleanMime, byteLength: size};
    entries.set(blobId, {handle, origin, blob: storedBlob, objectUrl: null});
    totalBytes += size;
    return cloneHandle(handle);
  };

  const api: BlobsAPI = Object.freeze({
    async register(
      data: Blob | Uint8Array | ArrayBuffer,
      options?: BlobRegisterOptions,
    ): Promise<BlobHandle> {
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      const optMime = getOwn(options, 'mimeType');
      const optName = getOwn(options, 'name');
      let blob: Blob;
      let fallbackMime = '';
      if ((OrigBlob && data instanceof OrigBlob) || (typeof Blob !== 'undefined' && data instanceof Blob)) {
        blob = data as Blob;
        fallbackMime = blob.type || '';
      } else if (data instanceof Uint8Array) {
        const mime = sanitizeMimeType(typeof optMime === 'string' ? optMime : undefined);
        blob = new OrigBlob([data], {type: mime});
        fallbackMime = mime;
      } else if (data instanceof ArrayBuffer) {
        const mime = sanitizeMimeType(typeof optMime === 'string' ? optMime : undefined);
        blob = new OrigBlob([new Uint8Array(data)], {type: mime});
        fallbackMime = mime;
      } else {
        throw new TypeError('Aether.blobs.register: data must be a Blob, Uint8Array, or ArrayBuffer');
      }
      const mime =
        typeof optMime === 'string' && optMime.trim() !== '' ? optMime : fallbackMime;
      const name = typeof optName === 'string' ? optName : '';
      return registerBlob(origin, blob, mime, name);
    },

    async read(blobId: string): Promise<Blob | null> {
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      if (typeof blobId !== 'string' || !BLOB_ID_RE.test(blobId)) {
        throw new TypeError('Aether.blobs.read: blobId is invalid');
      }
      const entry = getOwnedEntry(blobId, origin);
      return entry ? entry.blob : null;
    },

    async stat(blobId: string): Promise<BlobHandle | null> {
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      if (typeof blobId !== 'string' || !BLOB_ID_RE.test(blobId)) {
        throw new TypeError('Aether.blobs.stat: blobId is invalid');
      }
      const entry = getOwnedEntry(blobId, origin);
      return entry ? cloneHandle(entry.handle) : null;
    },

    async release(blobId: string): Promise<void> {
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      if (typeof blobId !== 'string' || !BLOB_ID_RE.test(blobId)) {
        throw new TypeError('Aether.blobs.release: blobId is invalid');
      }
      const entry = getOwnedEntry(blobId, origin);
      if (!entry) return;
      entries.delete(blobId);
      totalBytes = Math.max(0, totalBytes - entry.handle.byteLength);
      revokeEntryUrl(entry);
    },

    async url(blobId: string): Promise<string | null> {
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      if (typeof blobId !== 'string' || !BLOB_ID_RE.test(blobId)) {
        throw new TypeError('Aether.blobs.url: blobId is invalid');
      }
      const entry = getOwnedEntry(blobId, origin);
      if (!entry) return null;
      if (!entry.objectUrl) {
        if (!OrigURL || typeof OrigURL.createObjectURL !== 'function') {
          throw new Error('URL.createObjectURL is unavailable');
        }
        const created: string = String(OrigURL.createObjectURL(entry.blob));
        entry.objectUrl = created;
        if (SAFE_IMAGE_MIMES.has(entry.handle.mimeType)) {
          safeBlobUrls.add(created);
        }
      }
      return entry.objectUrl;
    },

    setMaxStoreBytes(maxBytes: number): void {
      assertTrustedOrigin(win, 'Aether.blobs');
      if (typeof maxBytes === 'number' && Number.isFinite(maxBytes)) {
        maxStoreBytes = Math.max(0, Math.floor(maxBytes));
      }
    },
  });

  win.Aether = win.Aether ?? {};
  win.Aether.blobs = api;

  const onPageHide = (): void => {
    releaseAll();
  };
  const onSpaNav = (): void => {
    if (!isRuntimeRouteTrusted(win) || isMcpGuestWindow(win)) {
      releaseAll();
    }
  };
  if (typeof win.addEventListener === 'function') {
    win.addEventListener('pagehide', onPageHide);
    win.addEventListener('aether:navigation-complete', onSpaNav);
  }

  // --- fetch wrapper -------------------------------------------------------
  const rawFetch = typeof win.fetch === 'function' ? win.fetch : null;
  const origFetch = rawFetch ? rawFetch.bind(win) : null;
  let wrappedFetch: ((input: RequestInfo | URL, init?: any) => Promise<any>) | null = null;
  if (origFetch) {
    wrappedFetch = async (input: RequestInfo | URL, init?: any): Promise<any> => {
      const rawResponseType = getOwn(init, 'responseType');
      const rawBodyBlobId = getOwn(init, 'bodyBlobId');
      const rawBodyMultipart = getOwn(init, 'bodyMultipart');
      const rawBodySubs = getOwn(init, 'bodyBlobSubstitutions');
      const hasRtOpt = rawResponseType !== undefined && rawResponseType !== null;
      const hasBlobOpt =
        rawBodyBlobId !== undefined && rawBodyBlobId !== null && rawBodyBlobId !== '';
      const hasMpOpt = rawBodyMultipart !== undefined && rawBodyMultipart !== null;
      const hasSubOpt = rawBodySubs !== undefined && rawBodySubs !== null;
      if (!hasRtOpt && !hasBlobOpt && !hasMpOpt && !hasSubOpt) {
        return origFetch(input, init);
      }
      let responseType = '';
      if (hasRtOpt) {
        if (typeof rawResponseType !== 'string') {
          throw new TypeError("fetch: responseType must be 'text' or 'blob'");
        }
        responseType = rawResponseType.trim().toLowerCase();
        if (responseType !== '' && responseType !== 'text' && responseType !== 'blob') {
          throw new TypeError("fetch: responseType must be 'text' or 'blob'");
        }
      }
      const wantsBlobResponse = responseType === 'blob';
      const hasBodyBlob =
        rawBodyBlobId !== undefined && rawBodyBlobId !== null && rawBodyBlobId !== '';
      const hasBodyMultipart = hasMpOpt && (!Array.isArray(rawBodyMultipart) || rawBodyMultipart.length > 0);
      const hasBodySubs = hasSubOpt;
      const hasAnyBlobBody = hasBodyBlob || hasBodyMultipart || hasBodySubs;

      if (!wantsBlobResponse && !hasAnyBlobBody) {
        const {
          responseType: _rt,
          bodyBlobId: _bb,
          bodyMultipart: _bm,
          bodyBlobSubstitutions: _bs,
          ...rest
        } = init;
        return origFetch(input, rest);
      }

      const origin = assertTrustedOrigin(win, 'blob fetch options');

      const bodyModeCount =
        (hasBodyBlob ? 1 : 0) + (hasBodyMultipart ? 1 : 0) + (hasBodySubs ? 1 : 0);
      if (bodyModeCount > 1) {
        throw new TypeError(
          'fetch: bodyBlobId, bodyMultipart, and bodyBlobSubstitutions are mutually exclusive',
        );
      }
      const rawBody = getOwn(init, 'body');
      const hasRawBody = rawBody !== undefined && rawBody !== null && rawBody !== '';
      if ((hasBodyBlob || hasBodyMultipart) && hasRawBody) {
        throw new TypeError('fetch: body cannot be combined with bodyBlobId or bodyMultipart');
      }
      if (hasBodySubs && (typeof rawBody !== 'string' || rawBody.length === 0)) {
        throw new TypeError(
          'fetch: bodyBlobSubstitutions requires a non-empty body template string',
        );
      }

      // Resolve URL via intrinsic Request getter / single String() coercion so a
      // stateful toString() or shadowed own `url` cannot redirect the fetch.
      let isGenuineRequest = false;
      let rawUrl: string;
      let requestHeaders: Headers | undefined;
      if (
        input !== null &&
        typeof input === 'object' &&
        typeof requestUrlGetter === 'function'
      ) {
        try {
          const intrinsicUrl = requestUrlGetter.call(input);
          if (typeof intrinsicUrl === 'string') {
            isGenuineRequest = true;
            rawUrl = intrinsicUrl;
            if (typeof requestHeadersGetter === 'function') {
              requestHeaders = requestHeadersGetter.call(input);
            }
          } else {
            rawUrl = String(input);
          }
        } catch {
          rawUrl = String(input);
        }
      } else {
        rawUrl = String(input);
      }
      let parsed: URL;
      try {
        parsed = new OrigURL(rawUrl, win.location?.href || origin);
      } catch {
        throw new TypeError('Invalid url parameters');
      }
      const fetchTarget = isGenuineRequest ? input : parsed.href;

      const rawMethod = getOwn(init, 'method');
      const methodUpper = String(
        rawMethod !== undefined && rawMethod !== null && rawMethod !== ''
          ? rawMethod
          : isGenuineRequest && typeof (input as Request).method === 'string'
            ? (input as Request).method
            : 'GET',
      )
        .trim()
        .toUpperCase();
      if (hasAnyBlobBody && (methodUpper === 'GET' || methodUpper === 'HEAD')) {
        throw new TypeError('fetch: request with GET/HEAD method cannot have a body');
      }

      let builtBody: Blob | undefined;
      let builtContentType: string | undefined;
      let overrideContentType = false;

      if (hasBodyBlob) {
        if (typeof rawBodyBlobId !== 'string' || !BLOB_ID_RE.test(rawBodyBlobId)) {
          throw new TypeError('fetch: bodyBlobId is invalid');
        }
        const entry = getOwnedEntry(rawBodyBlobId, origin);
        if (!entry) {
          throw new Error(`fetch: blob '${rawBodyBlobId}' was not found`);
        }
        builtBody = entry.blob;
        builtContentType = entry.handle.mimeType;
      } else if (hasBodyMultipart) {
        if (!Array.isArray(rawBodyMultipart)) {
          throw new TypeError('fetch: bodyMultipart must be an array');
        }
        if (rawBodyMultipart.length > MAX_MULTIPART_PARTS) {
          throw new RangeError(
            `fetch: bodyMultipart exceeds maximum of ${MAX_MULTIPART_PARTS} parts`,
          );
        }
        const boundary = `----AetherBlob${randomHex(win, 16)}`;
        const crlf = utf8Encode('\r\n');
        const closing = utf8Encode(`--${boundary}--\r\n`);
        const partsOut: any[] = [];
        let total = 0;
        for (let i = 0; i < rawBodyMultipart.length; i++) {
          if (!hasOwn(rawBodyMultipart, i)) {
            throw new TypeError('fetch: bodyMultipart entries must be objects with a string name');
          }
          const part = rawBodyMultipart[i];
          if (!part || typeof part !== 'object') {
            throw new TypeError('fetch: bodyMultipart entries must be objects with a string name');
          }
          const name = getOwn(part, 'name');
          if (
            typeof name !== 'string' ||
            name.length === 0 ||
            name.length > MAX_MULTIPART_NAME_BYTES ||
            !MULTIPART_NAME_RE.test(name)
          ) {
            throw new TypeError('fetch: bodyMultipart part name is invalid');
          }
          const pVal = getOwn(part, 'value');
          const pBlob = getOwn(part, 'blobId');
          const pFilename = getOwn(part, 'filename');
          const hasPVal = pVal !== undefined && pVal !== null;
          const hasPBlob = pBlob !== undefined && pBlob !== null;
          if (hasPVal && hasPBlob) {
            throw new TypeError('fetch: bodyMultipart part cannot specify both value and blobId');
          }
          if (hasPBlob) {
            if (typeof pBlob !== 'string' || !BLOB_ID_RE.test(pBlob)) {
              throw new TypeError('fetch: bodyMultipart blobId is invalid');
            }
            const entry = getOwnedEntry(pBlob, origin);
            if (!entry) {
              throw new Error(`fetch: blob '${pBlob}' was not found`);
            }
            const rawFn =
              typeof pFilename === 'string' && pFilename.length > 0
                ? pFilename
                : entry.handle.name || '';
            const fn = sanitizeName(rawFn) || 'blob';
            const hdr = utf8Encode(
              `--${boundary}\r\nContent-Disposition: form-data; name="${name}"; filename="${fn}"\r\nContent-Type: ${entry.handle.mimeType}\r\n\r\n`,
            );
            const add = hdr.byteLength + entry.handle.byteLength + crlf.byteLength;
            if (total > MAX_EXPANDED_BODY_BYTES - add) {
              throw new RangeError(
                `fetch: multipart body exceeds maximum of ${MAX_EXPANDED_BODY_BYTES} bytes`,
              );
            }
            total += add;
            partsOut.push(hdr, entry.blob, crlf);
          } else {
            if (pVal !== undefined && pVal !== null && typeof pVal !== 'string') {
              throw new TypeError('fetch: bodyMultipart value must be a string');
            }
            const hdr = utf8Encode(
              `--${boundary}\r\nContent-Disposition: form-data; name="${name}"\r\n\r\n`,
            );
            const valBytes = utf8Encode(typeof pVal === 'string' ? pVal : '');
            const add = hdr.byteLength + valBytes.byteLength + crlf.byteLength;
            if (total > MAX_EXPANDED_BODY_BYTES - add) {
              throw new RangeError(
                `fetch: multipart body exceeds maximum of ${MAX_EXPANDED_BODY_BYTES} bytes`,
              );
            }
            total += add;
            partsOut.push(hdr, valBytes, crlf);
          }
        }
        if (total > MAX_EXPANDED_BODY_BYTES - closing.byteLength) {
          throw new RangeError(
            `fetch: multipart body exceeds maximum of ${MAX_EXPANDED_BODY_BYTES} bytes`,
          );
        }
        partsOut.push(closing);
        builtContentType = `multipart/form-data; boundary=${boundary}`;
        builtBody = new OrigBlob(partsOut, {type: builtContentType});
        overrideContentType = true;
      } else if (hasBodySubs) {
        if (!rawBodySubs || typeof rawBodySubs !== 'object' || Array.isArray(rawBodySubs)) {
          throw new TypeError('fetch: bodyBlobSubstitutions must be an object');
        }
        const subKeys = Object.keys(rawBodySubs as Record<string, unknown>);
        if (subKeys.length === 0) {
          throw new TypeError('fetch: bodyBlobSubstitutions must be a non-empty object');
        }
        if (subKeys.length > MAX_SUBSTITUTIONS) {
          throw new RangeError(
            `fetch: bodyBlobSubstitutions exceeds maximum of ${MAX_SUBSTITUTIONS} entries`,
          );
        }
        interface ResolvedSub {
          keyBytes: Uint8Array;
          entry: BlobEntry;
          base64: boolean;
          expandedLen: number;
        }
        const resolved: ResolvedSub[] = [];
        for (const k of subKeys) {
          if (k.length === 0 || k.length > MAX_SUB_KEY_BYTES || !PRINTABLE_ASCII_RE.test(k)) {
            throw new TypeError(
              'fetch: bodyBlobSubstitutions placeholder key must be 1..128 printable ASCII characters',
            );
          }
          const spec = getOwn(rawBodySubs, k);
          if (!spec || typeof spec !== 'object') {
            throw new TypeError(
              'fetch: bodyBlobSubstitutions entries must have string blobId and encoding',
            );
          }
          const bid = getOwn(spec, 'blobId');
          const enc = getOwn(spec, 'encoding');
          if (typeof bid !== 'string' || !BLOB_ID_RE.test(bid)) {
            throw new TypeError('fetch: bodyBlobSubstitutions blobId is invalid');
          }
          if (enc !== 'base64' && enc !== 'utf8') {
            throw new TypeError("fetch: bodyBlobSubstitutions encoding must be 'base64' or 'utf8'");
          }
          const entry = getOwnedEntry(bid, origin);
          if (!entry) {
            throw new Error(`fetch: blob '${bid}' was not found`);
          }
          const base64 = enc === 'base64';
          const expandedLen = base64
            ? Math.ceil(entry.handle.byteLength / 3) * 4
            : entry.handle.byteLength;
          resolved.push({keyBytes: utf8Encode(k), entry, base64, expandedLen});
        }
        resolved.sort((a, b) => b.keyBytes.byteLength - a.keyBytes.byteLength);

        const tplBytes = utf8Encode(rawBody as string);
        const segments: Array<
          {kind: 'lit'; start: number; end: number} | {kind: 'blob'; sub: ResolvedSub}
        > = [];
        let pos = 0;
        let litStart = 0;
        let occurrences = 0;
        let total = 0;
        while (pos < tplBytes.byteLength) {
          let matched: ResolvedSub | null = null;
          for (let r = 0; r < resolved.length; r++) {
            const rk = resolved[r];
            if (pos + rk.keyBytes.byteLength <= tplBytes.byteLength) {
              let eq = true;
              for (let j = 0; j < rk.keyBytes.byteLength; j++) {
                if (tplBytes[pos + j] !== rk.keyBytes[j]) {
                  eq = false;
                  break;
                }
              }
              if (eq) {
                matched = rk;
                break;
              }
            }
          }
          if (matched) {
            occurrences++;
            if (occurrences > MAX_SUB_OCCURRENCES) {
              throw new RangeError(
                `fetch: bodyBlobSubstitutions exceeds maximum of ${MAX_SUB_OCCURRENCES} occurrences`,
              );
            }
            if (pos > litStart) {
              const len = pos - litStart;
              if (total > MAX_EXPANDED_BODY_BYTES - len) {
                throw new RangeError(
                  `fetch: expanded body exceeds maximum of ${MAX_EXPANDED_BODY_BYTES} bytes`,
                );
              }
              total += len;
              segments.push({kind: 'lit', start: litStart, end: pos});
            }
            if (total > MAX_EXPANDED_BODY_BYTES - matched.expandedLen) {
              throw new RangeError(
                `fetch: expanded body exceeds maximum of ${MAX_EXPANDED_BODY_BYTES} bytes`,
              );
            }
            total += matched.expandedLen;
            segments.push({kind: 'blob', sub: matched});
            pos += matched.keyBytes.byteLength;
            litStart = pos;
          } else {
            pos++;
          }
        }
        if (litStart < tplBytes.byteLength) {
          const len = tplBytes.byteLength - litStart;
          if (total > MAX_EXPANDED_BODY_BYTES - len) {
            throw new RangeError(
              `fetch: expanded body exceeds maximum of ${MAX_EXPANDED_BODY_BYTES} bytes`,
            );
          }
          segments.push({kind: 'lit', start: litStart, end: tplBytes.byteLength});
        }
        const b64Cache = new Map<string, string>();
        const partsOut: any[] = [];
        for (const seg of segments) {
          if (seg.kind === 'lit') {
            partsOut.push(tplBytes.subarray(seg.start, seg.end));
          } else if (seg.sub.base64) {
            const bid = seg.sub.entry.handle.blobId;
            let encoded = b64Cache.get(bid);
            if (encoded === undefined) {
              const rawBytes = await blobToUint8Array(seg.sub.entry.blob);
              encoded = encodeBase64Chunked(rawBytes, btoaFn);
              b64Cache.set(bid, encoded);
            }
            partsOut.push(encoded);
          } else {
            partsOut.push(seg.sub.entry.blob);
          }
        }
        builtBody = new OrigBlob(partsOut);
      }

      const rawMaxBytes = getOwn(init, 'maxBytes');
      let effectiveMaxBytes = 0;
      if (wantsBlobResponse) {
        const rem = remainingBytes();
        const reqMax =
          typeof rawMaxBytes === 'number' && Number.isFinite(rawMaxBytes) && rawMaxBytes > 0
            ? Math.floor(rawMaxBytes)
            : DEFAULT_FETCH_MAX_BYTES;
        effectiveMaxBytes = Math.min(reqMax, rem, DEFAULT_MAX_STORE_BYTES);
      }

      const hasInitHeaders =
        hasOwn(init, 'headers') && init.headers !== undefined && init.headers !== null;
      const {
        responseType: _rt,
        bodyBlobId: _bb,
        bodyMultipart: _bm,
        bodyBlobSubstitutions: _bs,
        maxBytes: _mb,
        headers: initHeaders,
        ...rest
      } = init;
      const nextInit: any = {...rest};
      if (!wantsBlobResponse && rawMaxBytes !== undefined) {
        nextInit.maxBytes = rawMaxBytes;
      }
      if (builtBody !== undefined) {
        nextInit.body = builtBody;
        // Browsers follow 307/308 redirects transparently across origins; fail closed.
        nextInit.redirect = 'error';
      }
      if (builtContentType !== undefined) {
        const merged = hasInitHeaders
          ? makeHeaders(initHeaders)
          : makeHeaders(isGenuineRequest ? requestHeaders : undefined);
        if (overrideContentType) {
          merged.delete('content-type');
          merged.set('Content-Type', builtContentType);
        } else if (!merged.has('content-type')) {
          merged.set('Content-Type', builtContentType);
        }
        nextInit.headers = merged;
      } else if (hasInitHeaders) {
        nextInit.headers = initHeaders;
      }

      const res: Response = await origFetch(fetchTarget, nextInit);
      if (!wantsBlobResponse) {
        return res;
      }
      const clHeader =
        res.headers && typeof res.headers.get === 'function'
          ? res.headers.get('content-length')
          : null;
      if (clHeader !== null && /^\d+$/.test(clHeader.trim())) {
        const declared = Number(clHeader.trim());
        if (declared > effectiveMaxBytes) {
          try {
            await res.body?.cancel?.();
          } catch {
            // Ignore cancel errors.
          }
          throw new RangeError(`Response exceeds maxBytes (${effectiveMaxBytes} bytes)`);
        }
      }
      const contentType =
        (res.headers && typeof res.headers.get === 'function'
          ? res.headers.get('content-type')
          : null) || 'application/octet-stream';
      const chunks: Uint8Array[] = [];
      let received = 0;
      if (res.body && typeof res.body.getReader === 'function') {
        const reader = res.body.getReader();
        try {
          while (true) {
            const {done, value} = await reader.read();
            if (done) break;
            if (!value || value.byteLength === 0) continue;
            received += value.byteLength;
            if (received > effectiveMaxBytes) {
              try {
                await reader.cancel();
              } catch {
                // Ignore cancel errors.
              }
              throw new RangeError(`Response exceeds maxBytes (${effectiveMaxBytes} bytes)`);
            }
            chunks.push(value);
          }
        } finally {
          try {
            reader.releaseLock();
          } catch {
            // Ignore releaseLock errors.
          }
        }
      } else {
        const ab = await res.arrayBuffer();
        const bytes = new Uint8Array(ab);
        if (bytes.byteLength > effectiveMaxBytes) {
          throw new RangeError(`Response exceeds maxBytes (${effectiveMaxBytes} bytes)`);
        }
        chunks.push(bytes);
      }
      const respBlob = new OrigBlob(chunks, {type: sanitizeMimeType(contentType)});
      const handle = registerBlob(origin, respBlob, contentType, '');
      return {
        ok: Boolean(res.ok),
        status: Number(res.status),
        headers: res.headers,
        blob: handle,
      };
    };
    win.fetch = wrappedFetch;
  }

  // --- showFilePicker wrapper (zero device.ts bytes) -----------------------
  const origDevice = win.Aether.device;
  const rawShowFilePicker =
    origDevice && typeof origDevice.showFilePicker === 'function'
      ? origDevice.showFilePicker
      : null;
  const origShowFilePicker = rawShowFilePicker ? rawShowFilePicker.bind(origDevice) : null;
  let wrappedShowFilePicker: ((options?: any) => Promise<any>) | null = null;
  if (origShowFilePicker) {
    wrappedShowFilePicker = async (options?: any): Promise<any> => {
      if (getOwn(options, 'returnHandles') !== true) {
        return origShowFilePicker(options);
      }
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      const doc = win.document;
      if (!doc || typeof doc.createElement !== 'function' || filePickerPending) {
        throw new Error(
          filePickerPending ? 'A file picker is already open.' : 'No file picker is available.',
        );
      }
      const multiple = Boolean(getOwn(options, 'multiple'));
      const rawMimes = getOwn(options, 'mimeTypes');
      const accept = Array.isArray(rawMimes)
        ? rawMimes
            .filter((m): m is string => typeof m === 'string' && m.trim() !== '')
            .map((m) => m.trim())
            .join(',')
        : '';
      filePickerPending = true;
      return new Promise<BlobHandle[]>((resolve, reject) => {
        const input = doc.createElement('input');
        input.type = 'file';
        if (accept) input.accept = accept;
        input.multiple = multiple;
        let settled = false;
        const finish = (list: FileList | File[] | null) => {
          if (settled) return;
          settled = true;
          filePickerPending = false;
          const picked = list ? Array.from(list) : [];
          const chosen = multiple ? picked : picked.slice(0, 1);
          const created: BlobHandle[] = [];
          try {
            for (const file of chosen) {
              created.push(registerBlob(origin, file, file.type || '', file.name || ''));
            }
            resolve(created);
          } catch (err) {
            for (const h of created) {
              const e = entries.get(h.blobId);
              if (e) {
                entries.delete(h.blobId);
                totalBytes = Math.max(0, totalBytes - e.handle.byteLength);
                revokeEntryUrl(e);
              }
            }
            reject(err);
          }
        };
        input.addEventListener('change', () => finish(input.files), {once: true});
        input.addEventListener('cancel', () => finish([]), {once: true});
        try {
          input.click();
        } catch (err) {
          if (!settled) {
            settled = true;
            filePickerPending = false;
            reject(err);
          }
        }
      });
    };
    origDevice.showFilePicker = wrappedShowFilePicker;
  }

  // --- share wrapper (zero device.ts bytes) --------------------------------
  const rawShare = typeof win.Aether.share === 'function' ? win.Aether.share : null;
  const origShare = rawShare ? rawShare.bind(win.Aether) : null;
  let wrappedShare: ((opts?: any, ...extraArgs: any[]) => Promise<void>) | null = null;
  if (origShare) {
    wrappedShare = async (opts?: any, ...extraArgs: any[]): Promise<void> => {
      const rawBlobId = getOwn(opts, 'blobId');
      if (rawBlobId === undefined || rawBlobId === null || rawBlobId === '') {
        return origShare(opts, ...extraArgs);
      }
      // `IframeSandbox` passes an `untrustedRpc` override as the 2nd argument to
      // force untrusted mode even while the host page is trusted.
      if (extraArgs.length > 0 && extraArgs[0] !== undefined) {
        throw makeSecurityError('SecurityError: Aether.blobs is only available on trusted routes');
      }
      const origin = assertTrustedOrigin(win, 'Aether.blobs');
      if (typeof rawBlobId !== 'string' || !BLOB_ID_RE.test(rawBlobId)) {
        throw new TypeError('share: blobId is invalid');
      }
      const entry = getOwnedEntry(rawBlobId, origin);
      if (!entry) {
        throw new Error(`share: blob '${rawBlobId}' was not found`);
      }
      const safeName = entry.handle.name || 'blob';
      const title = typeof getOwn(opts, 'title') === 'string' ? (opts.title as string) : undefined;
      const text = typeof getOwn(opts, 'text') === 'string' ? (opts.text as string) : undefined;
      const url = typeof getOwn(opts, 'url') === 'string' ? (opts.url as string) : undefined;
      const rawExistingFiles = getOwn(opts, 'files');
      const hasExistingFiles = Array.isArray(rawExistingFiles) && rawExistingFiles.length > 0;
      const nav = win.navigator;
      if (
        !hasExistingFiles &&
        typeof OrigFile === 'function' &&
        nav &&
        typeof nav.share === 'function'
      ) {
        const file = new OrigFile([entry.blob], safeName, {type: entry.handle.mimeType});
        const canShare =
          typeof nav.canShare !== 'function' || nav.canShare({files: [file]});
        if (canShare) {
          const shareData: ShareData = {files: [file]};
          if (title) shareData.title = title;
          if (text) shareData.text = text;
          if (url) shareData.url = url;
          try {
            await nav.share(shareData);
            return;
          } catch (err: any) {
            if (err?.name === 'AbortError' || err?.name === 'NotAllowedError') return;
          }
        }
      }
      const bytes = await blobToUint8Array(entry.blob);
      const {blobId: _bid, files: existingFiles, ...rest} = opts;
      const nextFiles = Array.isArray(existingFiles) ? [...existingFiles] : [];
      nextFiles.unshift({filename: safeName, mimeType: entry.handle.mimeType, data: bytes});
      return origShare({...rest, files: nextFiles});
    };
    win.Aether.share = wrappedShare;
  }

  const dispose = (): void => {
    if (typeof win.removeEventListener === 'function') {
      win.removeEventListener('pagehide', onPageHide);
      win.removeEventListener('aether:navigation-complete', onSpaNav);
    }
    releaseAll();
    if (rawFetch && wrappedFetch && win.fetch === wrappedFetch) {
      win.fetch = rawFetch;
    }
    if (origDevice && rawShowFilePicker && wrappedShowFilePicker && origDevice.showFilePicker === wrappedShowFilePicker) {
      origDevice.showFilePicker = rawShowFilePicker;
    }
    if (rawShare && wrappedShare && win.Aether?.share === wrappedShare) {
      win.Aether.share = rawShare;
    }
    if (win.Aether?.blobs === api) {
      delete win.Aether.blobs;
    }
    if (win.__ae_blob_urls === safeBlobUrls) {
      delete win.__ae_blob_urls;
    }
    if (win.__ae_is_safe_blob_url === isSafeBlobUrl) {
      delete win.__ae_is_safe_blob_url;
    }
    if (win.__ae_blobs_dispose === dispose) {
      delete win.__ae_blobs_dispose;
    }
  };
  win.__ae_blobs_dispose = dispose;
  return dispose;
}

const blobsPlugin = {
  name: 'blobs',
  init: () => {
    installBlobs();
  },
  installBlobs,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.blobs = blobsPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('blobs', blobsPlugin);
  }
  installBlobs(win);
}
