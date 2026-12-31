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

// client/web/runtime/src/plugins/sandbox.ts
// Secure JavaScript Sandbox plugin for isolating untrusted route scripts & handlers.

import {AE, SANDBOX_NODE_METHODS, isForbiddenStateKey} from '../constants';

const isClientStorageKey = (rawKey: string): boolean =>
  /^(?:state\.)?(?:storage|session)(?:\.|$)/.test(rawKey);
import {isValidBcp47Tag} from '../i18n_format';
import {trustedHTML} from '../trusted_types';
import {
  PluginContext,
  appAssetUrl,
  hasTransientUserActivation,
  isForbiddenActionRequestHeader,
  isRpcAllowed,
  isRuntimeRouteTrusted,
  navigateSafe,
  registerPlugin,
} from './common';

export {SANDBOX_NODE_METHODS};

const ROUTE_SCRIPTS_URL_PREFIX = '/_aether/scripts/routes/';
const IPC_HOST_INVOKE_RESPONSE = '__AE_HOST_INVOKE_RESPONSE__';
const hasOwn = Object.prototype.hasOwnProperty;
const objToString = Object.prototype.toString;
const MAX_HOST_FN_ID_BYTES = 256;
const MAX_HOST_RPC_ID_LEN = 128;
const MAX_HOST_VALUE_BYTES = 256 * 1024;
const MAX_HOST_ARG_NODES = 8192;
const MAX_HOST_ERROR_CHARS = 4096;
const MAX_IN_FLIGHT_HOST_CALLS = 32;
const MAX_IN_FLIGHT_FETCHES = 32;
/** The most of a title and of a message an untrusted dialog shows. */
const MAX_DIALOG_TITLE_CHARS = 256;
const MAX_DIALOG_MESSAGE_CHARS = 4096;
const hostUtf8Encoder =
  typeof TextEncoder !== 'undefined' ? new TextEncoder() : null;

function hostUtf8ByteLen(s: string): number {
  return hostUtf8Encoder ? hostUtf8Encoder.encode(s).byteLength : s.length * 3;
}

interface HostArgBudget {
  nodes: number;
  bytes: number;
}

/**
 * Whether `value` may go in one state key: plain data, of at most the 256 KiB
 * a script may write on Android and iOS (`SECURITY_SCRIPT_MAX_VALUE_BYTES`).
 * Sized as JSON, and only up to the limit, which also ends the walk of a
 * cycle. Anything whose size it can't tell cheaply (a `BigInt`, a `RegExp`, an
 * `Error`) is refused.
 */
function fitsValueCap(value: unknown): boolean {
  let left = MAX_HOST_VALUE_BYTES;
  const text = (s: string) => {
    left -= s.length > left ? s.length : hostUtf8ByteLen(JSON.stringify(s));
  };
  // A string on its own is stored as it is.
  if (typeof value === 'string') {
    return (
      value.length <= left && hostUtf8ByteLen(value) <= MAX_HOST_VALUE_BYTES
    );
  }
  const todo: unknown[] = [value];
  while (todo.length && left >= 0) {
    const next = todo.pop();
    if (typeof next === 'string') {
      text(next);
    } else if (next === null || next === undefined) {
      left -= 4;
    } else if (typeof next === 'number' || typeof next === 'boolean') {
      left -= String(next).length;
    } else if (typeof next !== 'object') {
      return false;
    } else if (ArrayBuffer.isView(next)) {
      // A view brings its whole buffer along.
      left -= next.buffer.byteLength;
    } else if (next instanceof ArrayBuffer) {
      left -= next.byteLength;
    } else if (next instanceof Date) {
      left -= 26;
    } else if (next instanceof Map || next instanceof Set) {
      left -= next.size + 2;
      if (left < 0) break;
      next.forEach((item: unknown, key: unknown) => todo.push(key, item));
    } else {
      const list = Array.isArray(next);
      if (!list && !isPlainHostObject(next)) return false;
      left -= list ? next.length + 1 : 1;
      if (left < 0) break;
      for (const key in next) {
        if (!hasOwn.call(next, key)) continue;
        if (!list) {
          left -= 2;
          text(key);
        } else if (!/^\d+$/.test(key)) {
          return false;
        }
        if (left < 0) break;
        todo.push((next as Record<string, unknown>)[key]);
      }
    }
  }
  return left >= 0;
}

function isPlainHostObject(value: unknown): value is Record<string, unknown> {
  if (
    value === null ||
    typeof value !== 'object' ||
    Array.isArray(value) ||
    ArrayBuffer.isView(value)
  ) {
    return false;
  }
  if (objToString.call(value) !== '[object Object]') return false;
  const proto = Object.getPrototypeOf(value);
  return proto === null || Object.getPrototypeOf(proto) === null;
}

function chargeHostArgBytes(budget: HostArgBudget, s: string): void {
  if (
    s.length > MAX_HOST_VALUE_BYTES ||
    budget.bytes + s.length > MAX_HOST_VALUE_BYTES
  ) {
    throw new Error(
      `Aether.host: args exceed maximum size of ${MAX_HOST_VALUE_BYTES} bytes`,
    );
  }
  budget.bytes += hostUtf8ByteLen(s);
  if (budget.bytes > MAX_HOST_VALUE_BYTES) {
    throw new Error(
      `Aether.host: args exceed maximum size of ${MAX_HOST_VALUE_BYTES} bytes`,
    );
  }
}

function sanitizeHostArgs(
  value: unknown,
  depth: number,
  seen: Set<unknown>,
  budget: HostArgBudget,
): unknown {
  if (
    value === null ||
    typeof value === 'boolean' ||
    typeof value === 'number' ||
    value === undefined
  ) {
    return value;
  }
  if (typeof value === 'string') {
    chargeHostArgBytes(budget, value);
    return value;
  }
  if (typeof value !== 'object') {
    throw new Error('Aether.host: args must be JSON-serializable');
  }
  if (depth > 16) throw new Error('Aether.host: args nesting too deep');
  if (seen.has(value)) throw new Error('Aether.host: args must not be circular');
  seen.add(value);
  try {
    if (Array.isArray(value)) {
      budget.nodes += 1 + value.length;
      if (budget.nodes > MAX_HOST_ARG_NODES) {
        throw new Error('Aether.host: args exceed maximum complexity');
      }
      const out = new Array<unknown>(value.length);
      for (let i = 0; i < value.length; i++) {
        if (!hasOwn.call(value, i)) {
          out[i] = null;
        } else {
          const item = sanitizeHostArgs(value[i], depth + 1, seen, budget);
          out[i] = item === undefined ? null : item;
        }
      }
      return out;
    }
    if (!isPlainHostObject(value)) {
      throw new Error('Aether.host: args must be plain JSON objects');
    }
    budget.nodes += 1;
    if (budget.nodes > MAX_HOST_ARG_NODES) {
      throw new Error('Aether.host: args exceed maximum complexity');
    }
    const out: Record<string, unknown> = {};
    for (const k in value) {
      if (!hasOwn.call(value, k)) continue;
      if (++budget.nodes > MAX_HOST_ARG_NODES) {
        throw new Error('Aether.host: args exceed maximum complexity');
      }
      chargeHostArgBytes(budget, k);
      if (isForbiddenStateKey(k)) continue;
      const v = sanitizeHostArgs(value[k], depth + 1, seen, budget);
      if (v !== undefined) {
        out[k] = v;
      }
    }
    return out;
  } finally {
    seen.delete(value);
  }
}

declare const SANDBOX_RUNNER_URL: string;
function sandboxRunnerUrl(): string {
  // Under the app's base path (a no-op outside one).
  return appAssetUrl(
    typeof SANDBOX_RUNNER_URL !== 'undefined'
      ? SANDBOX_RUNNER_URL
      : '/_aether/scripts/sandbox_runner.js',
  );
}

function absoluteSandboxRunnerUrl(): string {
  try {
    return new URL(sandboxRunnerUrl(), document.baseURI).href;
  } catch {
    return sandboxRunnerUrl();
  }
}

/**
 * The policy of the sandbox frame, on top of the page's own, which the frame
 * inherits; its worker inherits both. The guest's requests go through the page
 * (`FETCH`, checked against `allowed_rpc`), so the frame itself may load only
 * the runner and the files under the route scripts' folder. That leaves
 * `import()` able to send a GET to those paths, which CSP matches without the
 * query. Evaluation is left to the page's policy.
 */
function sandboxPolicy(runnerUrl: string): string {
  const sources = new Set<string>();
  for (const path of [runnerUrl, appAssetUrl(ROUTE_SCRIPTS_URL_PREFIX)]) {
    try {
      const url = new URL(path, document.baseURI);
      // A policy can't name an IPv6 address (a dev server on `[::1]`), but
      // `'self'` matches the page's.
      if (url.hostname.startsWith('[')) sources.add("'self'");
      else if (url.origin === 'null') sources.add(url.protocol);
      else {
        // `;` and `,` would end the source list.
        sources.add(
          url.origin + url.pathname.replace(/[;,]/g, encodeURIComponent),
        );
      }
    } catch {}
  }
  return [
    "default-src 'none'",
    `script-src ${[...sources].join(' ')} 'unsafe-eval'`,
    'worker-src blob:',
    'img-src data: blob:',
    "base-uri 'none'",
    "form-action 'none'",
  ].join('; ');
}

let warnedNotIsolated = false;

/** `sandbox.require_isolated` in the app's config. */
declare const REQUIRE_ISOLATED_SANDBOX: boolean;
const NOT_ISOLATED =
  "[Aether Sandbox] No worker could start, and the app's `sandbox.require_isolated` is on, so the untrusted script was not run. Allow `blob:` in the page's `worker-src` policy.";

function escapeHtmlAttribute(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/"/g, '&quot;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;');
}

export interface SandboxResponse {
  reqId: string;
  result?: unknown;
  stateDelta?: Record<string, unknown>;
  error?: string;
  type?: string;
  payload?: unknown;
  /** LOAD_ROUTE: whether the route's script module derives state. */
  hasDerive?: boolean;
}

interface HostRpcPayload {
  target?: string;
  secretHeaders?: unknown;
  options?: {
    replace?: boolean;
    method?: string;
    headers?: HeadersInit;
    body?: unknown;
    timeoutMs?: number;
    maxBytes?: number;
    cache?: string;
    secretHeaders?: unknown;
  };
  type?: string;
  text?: string;
  title?: string;
  message?: string;
  area?: string;
  key?: string;
  value?: unknown;
  op?: string;
  id?: string;
  method?: string;
  functionId?: string;
  args?: unknown;
  url?: string;
  locale?: string;
}

interface HostWindow {
  Aether?: {
    ready?: boolean;
    state?: Record<string, unknown>;
    _liveState?: Record<string, unknown>;
    helpers?: Record<string, unknown>;
    allowedRpc?: string[];
    sandbox?: IframeSandbox;
    applyStateUpdate?: (delta: Record<string, unknown>) => void;
    applyStateUpdateImmediate?: (delta: Record<string, unknown>) => void;
    watch?: (key: string, cb: (value: unknown, key: string) => void) => unknown;
    navigate?: (target: string, options?: {replace?: boolean}) => void;
    openUrl?: (url: string) => void;
    haptics?: (type: string) => void;
    clipboard?: {writeText?: (text: string) => void};
    share?: (payload: Record<string, unknown>, untrustedRpc?: string[]) => void;
    dialog?: {show?: (title: string, message: string) => void};
    i18n?: {changeLanguage?: (lng?: string) => Promise<void>};
    ref?: (id: string) => {current?: Record<string, unknown>} | undefined;
    host?: {
      invokeUntrusted?: (
        functionId: string,
        args?: Record<string, unknown>,
        isAlive?: () => boolean,
      ) => Promise<unknown>;
    };
    mcpApp?: {isActive?: boolean};
    callSandboxHandler?: typeof callSandboxHandler;
    loadSandboxRouteScript?: typeof loadSandboxRouteScript;
  };
  __ae_sandbox_initialized?: boolean;
  __ae_sandbox_state_watch?: boolean;
  addEventListener: typeof window.addEventListener;
  [key: string]: unknown;
}

function hostWin(): HostWindow | null {
  return typeof window !== 'undefined'
    ? (window as unknown as HostWindow)
    : null;
}

/**
 * Nonzero while a delta the sandbox produced is being applied: the state
 * forwarder (`watchStateForSandbox`) must not send the sandbox its own
 * writes back.
 */
let applyingSandboxDelta = 0;

/**
 * Validates and normalizes a state key produced inside an untrusted route's
 * sandbox before writing it to the host page: rejects prototype-pollution
 * keys and reserved `sys.*` / `_aether*` keys, and redirects `storage.*` /
 * `session.*` keys into `sandbox.*`.
 */
function sanitizeSandboxDeltaKey(rawKey: string): string | null {
  if (typeof rawKey !== 'string' || !rawKey) return null;
  let key = rawKey;
  while (key.startsWith('/') || key.startsWith('state.')) {
    key = key.startsWith('/') ? key.slice(1) : key.slice(6);
  }
  if (!key || isForbiddenStateKey(key)) return null;
  if (key === 'sys' || key.startsWith('sys.') || key.startsWith('_aether')) {
    return null;
  }
  if (
    key === 'storage' ||
    key === 'session' ||
    key.startsWith('storage.') ||
    key.startsWith('session.')
  ) {
    return `sandbox.${key}`;
  }
  return key;
}

function applyDelta(
  win: HostWindow | null,
  delta: Record<string, unknown>,
): void {
  const A = win?.Aether;
  if (!A || !delta || typeof delta !== 'object') return;
  const sanitized: Record<string, unknown> = {};
  for (const [rawKey, v] of Object.entries(delta)) {
    const sk = sanitizeSandboxDeltaKey(rawKey);
    if (!sk) continue;
    if (!fitsValueCap(v)) {
      console.warn(
        `[Aether Sandbox] Write to ${sk.slice(0, 100)} refused: not plain ` +
          `data of at most ${MAX_HOST_VALUE_BYTES} bytes.`,
      );
      continue;
    }
    sanitized[sk] = v;
  }
  const keys = Object.keys(sanitized);
  if (keys.length === 0) return;

  applyingSandboxDelta++;
  try {
    if (typeof A.applyStateUpdateImmediate === 'function') {
      A.applyStateUpdateImmediate(sanitized);
    } else {
      for (const sk of keys) {
        const v = sanitized[sk];
        if (v === undefined) {
          delete A._liveState?.[sk];
          if (sk !== 'operations' && sk !== 'stateDelta') delete A.state?.[sk];
        } else {
          if (A._liveState) A._liveState[sk] = v;
          if (A.state && sk !== 'operations' && sk !== 'stateDelta') {
            A.state[sk] = v;
          }
        }
      }
      if (!('operations' in sanitized) && !('stateDelta' in sanitized)) {
        A.applyStateUpdate?.(sanitized);
      }
    }
    // `runDerive` skips deltas containing only `__ae_derived_*` keys to break
    // guest derive loops; when the sandbox publishes guest `__ae_derived_*`
    // keys on a hybrid route that also has host `__ae_derived_cel_*` bindings,
    // recompute the host CEL derived layer explicitly.
    if (
      keys.some(
        (k) =>
          k.startsWith('__ae_derived_') && !k.startsWith('__ae_derived_cel_'),
      )
    ) {
      (A.helpers as {__ae_derive?: () => void} | undefined)?.__ae_derive?.();
    }
  } finally {
    applyingSandboxDelta--;
  }
}

/** A state key the sandbox never needs forwarded (it writes them itself). */
function isSandboxOwnedKey(key: string): boolean {
  return (
    (key.startsWith('__ae_derived_') && !key.startsWith('__ae_derived_cel_')) ||
    key.startsWith('sandbox.')
  );
}

/**
 * Forwards the page's own state changes to the sandbox (IPC_STATE_SYNC), one
 * message per microtask batch, so a sandboxed route's derived state
 * (`__ae_derive`) follows changes that never pass through a sandbox handler:
 * typed commands, two-way binds, RPC and stream deltas, storage. Changes the
 * sandbox itself produced (handler and route-load deltas, STATE_MUTATE) and
 * derived keys are not sent back. Installed once, when `Aether.watch` exists.
 */
function watchStateForSandbox(win: HostWindow): void {
  const A = win.Aether;
  if (!A || typeof A.watch !== 'function' || win.__ae_sandbox_state_watch) {
    return;
  }
  win.__ae_sandbox_state_watch = true;
  const changed = new Set<string>();
  const flush = () => {
    const keys = Array.from(changed);
    changed.clear();
    const sandbox = win.Aether?.sandbox;
    if (!sandbox?.derives) return;
    const live = win.Aether?._liveState || win.Aether?.state || {};
    const picked: Record<string, unknown> = {};
    const deleted: string[] = [];
    for (const key of keys) {
      if (isClientStorageKey(key)) continue;
      if (Object.prototype.hasOwnProperty.call(live, key)) {
        picked[key] = live[key];
      } else {
        deleted.push(key);
      }
    }
    const delta: Record<string, unknown> = toCloneable(picked);
    for (const key of deleted) delta[key] = undefined;
    if (Object.keys(delta).length) sandbox.postStateSync(delta);
  };
  A.watch('*', (_value: unknown, rawKey: string) => {
    if (applyingSandboxDelta > 0) return;
    const raw = String(rawKey || '');
    if (!raw || isSandboxOwnedKey(raw) || isClientStorageKey(raw)) return;
    // A path (`chart.points`) changes its top-level key's value.
    const key = raw.split('.')[0];
    if (!key || isSandboxOwnedKey(key) || isClientStorageKey(key)) return;
    if (!changed.size) queueMicrotask(flush);
    changed.add(key);
  });
}

/**
 * Sandboxed `<iframe sandbox="allow-scripts">` execution session for untrusted
 * route scripts and handlers.
 */
export class IframeSandbox {
  readonly timeoutMs: number;
  allowedRpc: string[] | undefined;
  terminate!: () => void;
  postRequest!: (
    message: Record<string, unknown>,
    transferables?: Transferable[],
  ) => Promise<SandboxResponse>;
  /**
   * Loads a route script into the frame. `activate` (the default) makes it
   * the route the page shows -- the one whose derived state runs and whose
   * `hasDerive` decides `derives`; a reload after a teardown passes `false`
   * for every route but the current one.
   */
  loadRoute!: (
    src: string,
    state: unknown,
    activate?: boolean,
  ) => Promise<SandboxResponse>;
  callHandler!: (
    id: string,
    state: unknown,
    guestEvent?: unknown,
    props?: unknown,
    flags?: {prevent: boolean; stop: boolean},
  ) => Promise<SandboxResponse>;
  /**
   * The canvas channel (plugins/canvas2d.ts). Fire-and-forget, unlike
   * `postRequest`: no reply promise per message and no timeout that tears
   * the frame down -- the canvas plugin detects a stalled frame itself
   * (CANVAS_SANDBOX_STALL_MS) and pauses only that canvas. Messages sent
   * before the frame is ready are queued.
   */
  postCanvas!: (message: Record<string, unknown>, state?: unknown) => void;
  /**
   * Sends the page's changed state to a ready frame (IPC_STATE_SYNC), when
   * the loaded route derives state. Fire-and-forget like `postCanvas`, and
   * dropped rather than queued before the frame is ready: the LOAD_ROUTE
   * that readies it carries the whole state.
   */
  postStateSync!: (delta: Record<string, unknown>) => void;
  /**
   * Whether the current route derives state (`__ae_derive`, reported by
   * its LOAD_ROUTE reply).
   */
  derives = false;
  /** The route script of the route the page shows, as last activated. */
  currentRoute: string | null = null;
  /** Receives every `IPC_CANVAS_FRAME` reply from the frame. */
  onCanvasFrame: ((data: Record<string, unknown>) => void) | null = null;
  /**
   * Called each time a route script finishes loading in the frame, so a
   * canvas whose draw function was not registered yet can draw again.
   */
  onRouteLoaded: (() => void) | null = null;
  /** Route scripts sent to the frame and not yet loaded (or failed). */
  routeLoadsInFlight = 0;
  /**
   * Bumped whenever the frame is torn down; the frame has then lost the
   * canvas state it was sent, and replies to earlier ticks never come.
   */
  epoch = 0;
  /**
   * Whether the frame runs guest code in a dedicated worker, off the page's
   * thread (sandbox_runner.ts), rather than in its own window, which shares
   * the page's event loop. Known once the frame reports ready.
   */
  isolated = false;
  /** Refuse to run guest code when no worker could start; off by default. */
  requireIsolated =
    typeof REQUIRE_ISOLATED_SANDBOX !== 'undefined' && REQUIRE_ISOLATED_SANDBOX;

  constructor(
    timeoutMs: number = AE.SECURITY_SANDBOX_TIMEOUT_MS,
    allowedRpc?: string[],
  ) {
    this.timeoutMs = timeoutMs;
    this.allowedRpc = allowedRpc;

    const pending = new Map<
      string,
      {
        resolve: (res: SandboxResponse) => void;
        reject: (err: Error) => void;
        timer: ReturnType<typeof setTimeout>;
      }
    >();
    const inFlightFetches = new Map<
      string,
      {
        controller: AbortController | null;
        timer: ReturnType<typeof setTimeout> | null;
        aborted: boolean;
      }
    >();
    const inFlightHostIds = new Set<string>();
    const routeScripts: string[] = [];
    const loadedRoutes = new Set<string>();
    let queue: Array<() => void> = [];
    let isReady = false;
    let frame: HTMLIFrameElement | null = null;
    let listening = false;

    const sysInfo = () => {
      const hostAether =
        typeof window !== 'undefined'
          ? (
              window as unknown as {
                Aether?: {
                  _messages?: Record<string, unknown>;
                  sys?: Record<string, unknown>;
                };
              }
            ).Aether
          : undefined;
      const hostSys = hostAether?.sys as
        | Record<string, string | undefined>
        | undefined;
      const hostMessages =
        hostAether?._messages ??
        (hostAether?.sys?.['messages'] as Record<string, unknown> | undefined);
      return {
        platform: 'Web',
        theme:
          (typeof document !== 'undefined' &&
            document.documentElement.getAttribute('data-theme')) ||
          'light',
        viewportWidth: typeof window !== 'undefined' ? window.innerWidth : 1024,
        viewportHeight:
          typeof window !== 'undefined' ? window.innerHeight : 768,
        fontScale: 1,
        locale: hostSys?.locale || 'en',
        dir: hostSys?.dir || 'ltr',
        deviceLocale:
          hostSys?.deviceLocale ||
          (typeof navigator !== 'undefined' && navigator.language) ||
          hostSys?.locale ||
          'en',
        ...(hostMessages && typeof hostMessages === 'object'
          ? {messages: hostMessages}
          : {}),
      };
    };

    const postToGuest = (
      msg: Record<string, unknown>,
      transfer?: Transferable[],
    ) => {
      frame?.contentWindow?.postMessage(msg, '*', transfer);
    };

    const ensureIframe = () => {
      if (frame || typeof document === 'undefined') return;
      const iframe = document.createElement('iframe');
      iframe.style.cssText = 'display:none;width:0;height:0;border:none';
      iframe.setAttribute('sandbox', 'allow-scripts');
      const runnerUrl = absoluteSandboxRunnerUrl();
      const runnerSrc = escapeHtmlAttribute(runnerUrl);
      const policy = escapeHtmlAttribute(sandboxPolicy(runnerUrl));
      iframe.srcdoc = trustedHTML(
        `<!DOCTYPE html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}"></head><body><script src="${runnerSrc}"></script></body></html>`,
      );
      if (!listening) {
        listening = true;
        window.addEventListener('message', (e) => onMessage(e.data, e.source));
      }
      if (document.body) {
        document.body.appendChild(iframe);
      } else {
        document.addEventListener(
          'DOMContentLoaded',
          () => {
            if (frame === iframe && document.body && !iframe.parentNode) {
              document.body.appendChild(iframe);
            }
          },
          {once: true},
        );
      }
      frame = iframe;
    };

    const onHostRpc = (rpc: {
      actionType: string;
      payload?: HostRpcPayload;
      rpcId?: string;
    }) => {
      const win = hostWin();
      const A = win?.Aether;
      const p = rpc.payload || {};
      switch (rpc.actionType) {
        case 'NAVIGATE':
          navigateSafe(p.target ?? '', p.options, (t, o) =>
            A?.navigate?.(String(t), o),
          );
          break;
        case 'OPEN_URL':
          A?.openUrl?.(String(p.target ?? ''));
          break;
        case 'HAPTIC':
          A?.haptics?.(p.type || 'impact');
          break;
        case 'CLIPBOARD_WRITE':
        case 'SHARE':
          // Sandboxed scripts belong to untrusted routes: writing the
          // clipboard and opening the share sheet need a user gesture, as on
          // Android and iOS. A gesture inside the sandbox frame activates this
          // window too (activation propagates to ancestor frames).
          if (!hasTransientUserActivation()) {
            console.debug(
              `🛡️ [SecurityError] ${rpc.actionType === 'SHARE' ? 'share' : 'clipboard.writeText'} on an untrusted route needs a user gesture`,
            );
          } else if (rpc.actionType === 'CLIPBOARD_WRITE') {
            // At most SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED characters; a longer
            // write is refused whole, never truncated (STATE_SEMANTICS.md §6).
            if (
              typeof p.text === 'string' &&
              p.text.length > AE.SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED
            ) {
              console.debug(
                `🛡️ [SecurityError] clipboard.writeText on an untrusted route is limited to ${AE.SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED} characters`,
              );
            } else if (typeof p.text === 'string') {
              A?.clipboard?.writeText?.(p.text);
            }
          } else if (p && typeof p === 'object') {
            if (isRuntimeRouteTrusted()) break;
            const rawShareBlobId = hasOwn.call(p, 'blobId')
              ? (p as Record<string, unknown>).blobId
              : undefined;
            if (rawShareBlobId !== undefined && rawShareBlobId !== null && rawShareBlobId !== '') {
              break;
            }
            const sys = win?.[AE.ID_SYSTEM] as
              | {allowed_rpc?: string[]}
              | undefined;
            A?.share?.(
              p as Record<string, unknown>,
              this.allowedRpc ?? A?.allowedRpc ?? sys?.allowed_rpc ?? [],
            );
          }
          break;
        case 'DIALOG_SHOW':
          if (p.title && p.message) {
            A?.dialog?.show?.(
              String(p.title).slice(0, MAX_DIALOG_TITLE_CHARS),
              String(p.message).slice(0, MAX_DIALOG_MESSAGE_CHARS),
            );
          }
          break;
        case 'STORAGE_MUTATE':
          if (
            typeof p.key === 'string' &&
            p.key &&
            !isForbiddenStateKey(p.key) &&
            (p.area === 'storage' || p.area === 'session')
          ) {
            applyDelta(win, {
              [`sandbox.${p.area}.${p.key}`]:
                p.op === 'remove' ? undefined : p.value,
            });
          }
          break;
        case 'STORAGE_CLEAR': {
          const area =
            p.area === 'session'
              ? 'session'
              : p.area === undefined || p.area === 'storage'
                ? 'storage'
                : null;
          if (!area) break;
          const prefix = `sandbox.${area}.`;
          const cleared: Record<string, unknown> = {};
          for (const src of [A?.state, A?._liveState]) {
            if (src) {
              for (const k of Object.keys(src)) {
                if (k.startsWith(prefix)) cleared[k] = undefined;
              }
            }
          }
          applyDelta(win, cleared);
          break;
        }
        case 'STATE_MUTATE':
          if (typeof p.key === 'string' && p.key) {
            applyDelta(win, {[p.key]: p.value});
          }
          break;
        case 'SET_LOCALE': {
          // Only an explicit string is honored: '' clears the choice, anything
          // else must be a well-formed tag. A missing field is a malformed
          // message, not a request to clear.
          if (typeof p.locale !== 'string') break;
          const rawLocale = p.locale.trim().replace(/_/g, '-');
          if (rawLocale === '' || isValidBcp47Tag(rawLocale)) {
            void A?.i18n?.changeLanguage?.(rawLocale)?.catch(() => {});
          }
          break;
        }
        case 'NODE_CALL': {
          if (
            typeof p.id !== 'string' ||
            typeof p.method !== 'string' ||
            !SANDBOX_NODE_METHODS.includes(p.method)
          ) {
            break;
          }
          const el = A?.ref?.(p.id)?.current;
          const fn = el?.[p.method];
          if (typeof fn === 'function') {
            try {
              (fn as (...a: unknown[]) => unknown).apply(
                el,
                Array.isArray(p.args) ? p.args.slice(0, 1) : [],
              );
            } catch {}
          }
          break;
        }
        case 'HOST_INVOKE': {
          const rpcId = hasOwn.call(rpc, 'rpcId') ? rpc.rpcId : undefined;
          if (
            typeof rpcId !== 'string' ||
            !rpcId ||
            rpcId.length > MAX_HOST_RPC_ID_LEN
          ) {
            break;
          }
          const rpcEpoch = this.epoch;
          const sendHostReply = (msg: Record<string, unknown>) => {
            if (this.epoch !== rpcEpoch) return;
            try {
              postToGuest(msg);
            } catch {
              try {
                postToGuest({
                  type: IPC_HOST_INVOKE_RESPONSE,
                  rpcId,
                  success: false,
                  error: 'Aether.host: return value is not cloneable',
                });
              } catch {}
            }
          };
          const sendHostError = (err: unknown) => {
            const name =
              err &&
              typeof err === 'object' &&
              typeof (err as {name?: unknown}).name === 'string'
                ? (err as {name: string}).name
                : '';
            const fullMsg =
              err &&
              typeof err === 'object' &&
              typeof (err as {message?: unknown}).message === 'string'
                ? (err as {message: string}).message
                : typeof err === 'string'
                  ? err
                  : 'Host function failed';
            const rawMsg =
              fullMsg.length > MAX_HOST_ERROR_CHARS
                ? fullMsg.slice(0, MAX_HOST_ERROR_CHARS)
                : fullMsg;
            const prefixed =
              name === 'SecurityError' && !rawMsg.startsWith('SecurityError:')
                ? `SecurityError: ${rawMsg}`
                : rawMsg || 'Host function failed';
            const msg =
              prefixed.length > MAX_HOST_ERROR_CHARS
                ? prefixed.slice(0, MAX_HOST_ERROR_CHARS)
                : prefixed;
            sendHostReply({
              type: IPC_HOST_INVOKE_RESPONSE,
              rpcId,
              success: false,
              error: msg,
              ...(name === 'SecurityError' || msg.startsWith('SecurityError:')
                ? {errorName: 'SecurityError'}
                : {}),
            });
          };
          const rawFnId = hasOwn.call(p, 'functionId')
            ? p.functionId
            : undefined;
          if (typeof rawFnId !== 'string' || !rawFnId) {
            sendHostError(
              rawFnId === undefined || rawFnId === null || rawFnId === ''
                ? 'Aether.host: functionId must not be empty'
                : 'Aether.host: functionId must be a string',
            );
            break;
          }
          if (
            rawFnId.length > MAX_HOST_FN_ID_BYTES ||
            hostUtf8ByteLen(rawFnId) > MAX_HOST_FN_ID_BYTES
          ) {
            sendHostError(
              `Aether.host: functionId exceeds maximum length of ${MAX_HOST_FN_ID_BYTES} bytes`,
            );
            break;
          }
          if (Boolean(A?.mcpApp?.isActive) && rawFnId !== 'callTool') {
            sendHostError(
              'SecurityError: Aether.host is blocked inside MCP App guests',
            );
            break;
          }
          if (rawFnId.startsWith('aether.')) {
            sendHostError(
              `SecurityError: reserved host function '${rawFnId}' is blocked on untrusted routes`,
            );
            break;
          }
          if (inFlightHostIds.has(rpcId)) {
            sendHostError('Aether.host: duplicate rpcId');
            break;
          }
          if (inFlightHostIds.size >= MAX_IN_FLIGHT_HOST_CALLS) {
            sendHostError('Aether.host: too many concurrent calls');
            break;
          }
          const rawArgs = hasOwn.call(p, 'args') ? p.args : undefined;
          let cleanArgs: Record<string, unknown> = {};
          if (rawArgs !== undefined && rawArgs !== null) {
            if (!isPlainHostObject(rawArgs)) {
              sendHostError('Aether.host: args must be a plain object');
              break;
            }
            try {
              cleanArgs = sanitizeHostArgs(rawArgs, 0, new Set(), {
                nodes: 0,
                bytes: 0,
              }) as Record<string, unknown>;
              const argsJson = JSON.stringify(cleanArgs);
              if (
                typeof argsJson === 'string' &&
                (argsJson.length > MAX_HOST_VALUE_BYTES ||
                  hostUtf8ByteLen(argsJson) > MAX_HOST_VALUE_BYTES)
              ) {
                sendHostError(
                  `Aether.host: args exceed maximum size of ${MAX_HOST_VALUE_BYTES} bytes`,
                );
                break;
              }
            } catch (err) {
              sendHostError(err);
              break;
            }
          }
          const hostApi = A?.host;
          if (hostApi == null) {
            sendHostReply({
              type: IPC_HOST_INVOKE_RESPONSE,
              rpcId,
              success: true,
              result: undefined,
            });
            break;
          }
          if (
            (typeof hostApi !== 'object' && typeof hostApi !== 'function') ||
            !hasOwn.call(hostApi, 'invokeUntrusted') ||
            typeof hostApi.invokeUntrusted !== 'function'
          ) {
            sendHostError(
              'SecurityError: Aether.host untrusted invocation is unavailable',
            );
            break;
          }
          inFlightHostIds.add(rpcId);
          let callPromise: Promise<unknown>;
          try {
            callPromise = Promise.resolve(
              hostApi.invokeUntrusted(
                rawFnId,
                cleanArgs,
                () => this.epoch === rpcEpoch,
              ),
            );
          } catch (err) {
            inFlightHostIds.delete(rpcId);
            sendHostError(err);
            break;
          }
          callPromise.then(
            (val) => {
              if (this.epoch === rpcEpoch) inFlightHostIds.delete(rpcId);
              if (this.epoch !== rpcEpoch) return;
              const normalized = val === null ? undefined : val;
              let wireResult: unknown = undefined;
              if (normalized !== undefined) {
                if (
                  typeof normalized === 'function' ||
                  typeof normalized === 'symbol'
                ) {
                  sendHostError('Aether.host: return value is not cloneable');
                  return;
                }
                let serialized: string | undefined;
                try {
                  serialized = JSON.stringify(normalized);
                } catch {
                  sendHostError('Aether.host: return value is not cloneable');
                  return;
                }
                if (typeof serialized !== 'string') {
                  sendHostError('Aether.host: return value is not cloneable');
                  return;
                }
                if (
                  serialized.length > MAX_HOST_VALUE_BYTES ||
                  hostUtf8ByteLen(serialized) > MAX_HOST_VALUE_BYTES
                ) {
                  sendHostError(
                    `Aether.host: result exceeds maximum size of ${MAX_HOST_VALUE_BYTES} bytes`,
                  );
                  return;
                }
                try {
                  const parsed = JSON.parse(serialized);
                  wireResult = parsed === null ? undefined : parsed;
                } catch {
                  sendHostError('Aether.host: return value is not cloneable');
                  return;
                }
              }
              sendHostReply({
                type: IPC_HOST_INVOKE_RESPONSE,
                rpcId,
                success: true,
                result: wireResult,
              });
            },
            (err) => {
              if (this.epoch === rpcEpoch) inFlightHostIds.delete(rpcId);
              sendHostError(err);
            },
          );
          break;
        }
        case 'FETCH_ABORT': {
          const {rpcId} = rpc;
          if (!rpcId) break;
          const active = inFlightFetches.get(rpcId);
          if (active) {
            inFlightFetches.delete(rpcId);
            active.aborted = true;
            if (active.timer !== null) clearTimeout(active.timer);
            try {
              active.controller?.abort();
            } catch {}
          }
          break;
        }
        case 'FETCH': {
          const {rpcId} = rpc;
          const url = p.url || '';
          if (
            typeof rpcId !== 'string' ||
            !rpcId ||
            rpcId.length > MAX_HOST_RPC_ID_LEN
          ) {
            break;
          }
          if (
            !inFlightFetches.has(rpcId) &&
            inFlightFetches.size >= MAX_IN_FLIGHT_FETCHES
          ) {
            postToGuest({
              type: AE.IPC_FETCH_RESPONSE,
              rpcId,
              success: false,
              error: `fetch: at most ${MAX_IN_FLIGHT_FETCHES} requests may be in flight`,
            });
            break;
          }
          const sys = win?.[AE.ID_SYSTEM] as
            | {allowed_rpc?: string[]}
            | undefined;
          const allowed = isRpcAllowed(
            url,
            this.allowedRpc ?? A?.allowedRpc ?? sys?.allowed_rpc,
          );
          if (!allowed) {
            postToGuest({
              type: AE.IPC_FETCH_RESPONSE,
              rpcId,
              success: false,
              error: `SecurityError: Network request to '${url}' is not permitted by sandbox policy.`,
            });
            break;
          }
          const opts = p.options;
          const rawCache =
            typeof opts?.cache === 'string'
              ? opts.cache.trim().toLowerCase()
              : '';
          if (
            rawCache &&
            rawCache !== 'default' &&
            rawCache !== 'no-store' &&
            rawCache !== 'no-cache'
          ) {
            postToGuest({
              type: AE.IPC_FETCH_RESPONSE,
              rpcId,
              success: false,
              error: `fetch: unsupported cache mode '${opts?.cache}'`,
            });
            break;
          }
          const MAX_TIMEOUT = 300_000;
          const topSecretHeaders = hasOwn.call(p, 'secretHeaders')
            ? p.secretHeaders
            : undefined;
          const optSecretHeaders =
            opts && typeof opts === 'object' && hasOwn.call(opts, 'secretHeaders')
              ? opts.secretHeaders
              : undefined;
          const hasNonEmptySecrets = (v: unknown): boolean =>
            v !== undefined &&
            v !== null &&
            !(Array.isArray(v) && v.length === 0);
          if (
            hasNonEmptySecrets(topSecretHeaders) ||
            hasNonEmptySecrets(optSecretHeaders)
          ) {
            postToGuest({
              type: AE.IPC_FETCH_RESPONSE,
              rpcId,
              success: false,
              error: 'SecurityError: secretHeaders are only allowed on trusted routes',
            });
            break;
          }
          const getOwnProp = (obj: unknown, key: string): unknown =>
            obj && typeof obj === 'object' && hasOwn.call(obj, key)
              ? (obj as Record<string, unknown>)[key]
              : undefined;
          const isNonEmptyBlobField = (v: unknown): boolean =>
            v !== undefined &&
            v !== null &&
            v !== '' &&
            !(Array.isArray(v) && v.length === 0) &&
            !(typeof v === 'object' && !Array.isArray(v) && Object.keys(v as object).length === 0);
          const isBlobRespType = (v: unknown): boolean =>
            typeof v === 'string' && v.trim().toLowerCase() === 'blob';
          if (
            isBlobRespType(getOwnProp(p, 'responseType')) ||
            isBlobRespType(getOwnProp(opts, 'responseType')) ||
            isNonEmptyBlobField(getOwnProp(p, 'bodyBlobId')) ||
            isNonEmptyBlobField(getOwnProp(opts, 'bodyBlobId')) ||
            isNonEmptyBlobField(getOwnProp(p, 'bodyMultipart')) ||
            isNonEmptyBlobField(getOwnProp(opts, 'bodyMultipart')) ||
            isNonEmptyBlobField(getOwnProp(p, 'bodyBlobSubstitutions')) ||
            isNonEmptyBlobField(getOwnProp(opts, 'bodyBlobSubstitutions'))
          ) {
            postToGuest({
              type: AE.IPC_FETCH_RESPONSE,
              rpcId,
              success: false,
              error: 'SecurityError: blob fetch options are only available on trusted routes',
            });
            break;
          }
          const MAX_BYTES_CAP = 256 * 1024;
          const MAX_RESPONSE_HEADERS = 128;
          const MAX_RESPONSE_HEADER_BYTES = 32 * 1024;
          const cleanHeaders: Record<string, string> = {};
          let method = 'GET';
          let serializedBody: string | undefined;
          let timeoutMs = 0;
          let maxBytes = MAX_BYTES_CAP;
          try {
            if (opts?.method !== undefined && opts.method !== null && opts.method !== '') {
              method = String(opts.method);
            }
            if (opts?.headers && typeof opts.headers === 'object') {
              const entries = Array.isArray(opts.headers)
                ? opts.headers
                : Object.entries(opts.headers as Record<string, string>);
              for (const entry of entries) {
                if (!Array.isArray(entry) || entry.length < 2) {
                  throw new TypeError(
                    'fetch: header entry must be a [name, value] pair',
                  );
                }
                const [k, v] = entry;
                const keyStr = String(k);
                const lower = keyStr.trim().toLowerCase();
                if (
                  lower !== 'x-aether-rollback-id' &&
                  !isForbiddenActionRequestHeader(lower)
                ) {
                  cleanHeaders[keyStr] = String(v);
                }
              }
            }
            const rawTimeout = Number(opts?.timeoutMs);
            timeoutMs =
              Number.isFinite(rawTimeout) && rawTimeout > 0
                ? Math.min(Math.max(1, Math.floor(rawTimeout)), MAX_TIMEOUT)
                : 0;
            const rawMax = Number(opts?.maxBytes);
            maxBytes =
              Number.isFinite(rawMax) && rawMax > 0
                ? Math.min(Math.max(1, Math.floor(rawMax)), MAX_BYTES_CAP)
                : MAX_BYTES_CAP;
            if (opts?.body) {
              serializedBody =
                typeof opts.body === 'object'
                  ? JSON.stringify(opts.body)
                  : String(opts.body);
            }
          } catch (err: unknown) {
            postToGuest({
              type: AE.IPC_FETCH_RESPONSE,
              rpcId,
              success: false,
              error: String((err as Error)?.message || err),
            });
            break;
          }
          if (
            typeof window === 'undefined' ||
            typeof window.fetch !== 'function'
          ) {
            break;
          }
          const controller =
            typeof AbortController === 'function'
              ? new AbortController()
              : null;
          const active: {
            controller: AbortController | null;
            timer: ReturnType<typeof setTimeout> | null;
            aborted: boolean;
          } = {controller, timer: null, aborted: false};
          const prevActive = inFlightFetches.get(rpcId);
          if (prevActive) {
            prevActive.aborted = true;
            if (prevActive.timer !== null) clearTimeout(prevActive.timer);
            try {
              prevActive.controller?.abort();
            } catch {}
          }
          inFlightFetches.set(rpcId, active);
          let timedOut = false;
          if (timeoutMs > 0) {
            active.timer = setTimeout(() => {
              timedOut = true;
              try {
                controller?.abort();
              } catch {}
            }, timeoutMs);
          }
          const finishFetch = () => {
            if (active.timer !== null) {
              clearTimeout(active.timer);
              active.timer = null;
            }
            if (inFlightFetches.get(rpcId) === active) {
              inFlightFetches.delete(rpcId);
            }
          };
          const cleanOpts: RequestInit = {
            method,
            headers: cleanHeaders,
            credentials: 'omit',
            mode: 'cors',
            ...(rawCache ? {cache: rawCache as RequestCache} : {}),
            ...(controller ? {signal: controller.signal} : {}),
            ...(serializedBody !== undefined ? {body: serializedBody} : {}),
          };
          let fetchPromise: Promise<Response>;
          try {
            fetchPromise = window.fetch(url, cleanOpts);
          } catch (err: unknown) {
            finishFetch();
            if (!active.aborted) {
              postToGuest({
                type: AE.IPC_FETCH_RESPONSE,
                rpcId,
                success: false,
                error: String((err as Error)?.message || err),
              });
            }
            break;
          }
          const utf8ByteLen = (s: string) =>
            typeof TextEncoder !== 'undefined'
              ? new TextEncoder().encode(s).byteLength
              : s.length;
          fetchPromise
            .then(async (res) => {
                const respHeaders: Record<string, string> = {};
                let headerCount = 0;
                let headerBytes = 0;
                res.headers?.forEach?.((value: string, key: string) => {
                  headerCount += 1;
                  headerBytes += utf8ByteLen(key) + utf8ByteLen(value);
                  if (
                    headerCount > MAX_RESPONSE_HEADERS ||
                    headerBytes > MAX_RESPONSE_HEADER_BYTES
                  ) {
                    return;
                  }
                  const lower = key.trim().toLowerCase();
                  if (
                    lower &&
                    lower !== 'set-cookie' &&
                    lower !== 'set-cookie2'
                  ) {
                    respHeaders[lower] = value;
                  }
                });
                if (
                  headerCount > MAX_RESPONSE_HEADERS ||
                  headerBytes > MAX_RESPONSE_HEADER_BYTES
                ) {
                  try {
                    controller?.abort();
                  } catch {}
                  throw new Error(
                    `Response headers exceed maximum limit (${MAX_RESPONSE_HEADERS} headers / ${MAX_RESPONSE_HEADER_BYTES} bytes)`,
                  );
                }
                const clHeader = res.headers?.get?.('content-length');
                if (clHeader !== null && clHeader !== undefined) {
                  const cl = Number(clHeader);
                  if (Number.isFinite(cl) && cl > maxBytes) {
                    try {
                      controller?.abort();
                    } catch {}
                    throw new Error(
                      `Response exceeds maxBytes (${maxBytes} bytes)`,
                    );
                  }
                }
                let bodyText = '';
                if (res.body && typeof res.body.getReader === 'function') {
                  const reader = res.body.getReader();
                  const chunks: Uint8Array[] = [];
                  let total = 0;
                  while (true) {
                    const {done, value} = await reader.read();
                    if (done) break;
                    if (value) {
                      total += value.byteLength;
                      if (total > maxBytes) {
                        try {
                          await reader.cancel();
                        } catch {}
                        throw new Error(
                          `Response exceeds maxBytes (${maxBytes} bytes)`,
                        );
                      }
                      chunks.push(value);
                    }
                  }
                  const merged = new Uint8Array(total);
                  let offset = 0;
                  for (const c of chunks) {
                    merged.set(c, offset);
                    offset += c.byteLength;
                  }
                  bodyText = new TextDecoder().decode(merged);
                } else {
                  const rawText = await res.text();
                  const byteLen = utf8ByteLen(rawText);
                  if (byteLen > maxBytes) {
                    throw new Error(
                      `Response exceeds maxBytes (${maxBytes} bytes)`,
                    );
                  }
                  bodyText = rawText;
                }
                finishFetch();
                if (!active.aborted) {
                  postToGuest({
                    type: AE.IPC_FETCH_RESPONSE,
                    rpcId,
                    success: true,
                    status: res.status,
                    body: bodyText,
                    headers: respHeaders,
                  });
                }
              })
              .catch((err: unknown) => {
                finishFetch();
                if (active.aborted) return;
                const msg = timedOut
                  ? 'TimeoutError: The operation timed out.'
                  : String((err as Error)?.message || err);
                postToGuest({
                  type: AE.IPC_FETCH_RESPONSE,
                  rpcId,
                  success: false,
                  error: msg,
                });
              });
          break;
        }
        default:
          break;
      }
    };

    const onMessage = (
      data: {
        type?: string;
        reqId?: string;
        error?: string;
        actionType?: string;
        payload?: HostRpcPayload;
        rpcId?: string;
      },
      source?: MessageEventSource | null,
    ) => {
      // Only the frame this session created may talk to the page: run host
      // RPCs, report ready, answer requests or paint canvases. Any other
      // window (another frame, a popup, the opener, the page itself) is
      // ignored. The frame's origin is opaque ("null"), so `event.origin`
      // can't tell it apart; its `WindowProxy` can.
      if (!frame || source == null || source !== frame.contentWindow) return;
      if (!data || typeof data !== 'object') return;
      if (data.type === AE.IPC_CANVAS_FRAME) {
        this.onCanvasFrame?.(data as Record<string, unknown>);
        return;
      }
      if (data.type === AE.IPC_SANDBOX_READY) {
        this.isolated = (data as {worker?: unknown}).worker === true;
        if (this.requireIsolated && !this.isolated) {
          // The frame has only the runner so far: guest code comes with the
          // queued requests. The next request tries again in a new frame.
          refused = true;
          terminate(NOT_ISOLATED);
          return;
        }
        refused = false;
        isReady = true;
        if (!this.isolated && !warnedNotIsolated) {
          warnedNotIsolated = true;
          console.warn(
            "[Aether Sandbox] No worker could start, so untrusted scripts share this page's thread and a loop in one can freeze it. Allow `blob:` in the page's `worker-src` policy.",
          );
        }
        queue.forEach((fn) => fn());
        queue = [];
      } else if (data.type === AE.IPC_HOST_RPC && data.actionType) {
        onHostRpc(
          data as {
            actionType: string;
            payload?: HostRpcPayload;
            rpcId?: string;
          },
        );
      } else if (data.reqId) {
        const req = pending.get(data.reqId);
        if (!req) return;
        clearTimeout(req.timer);
        pending.delete(data.reqId);
        if (data.error) req.reject(new Error(data.error));
        else req.resolve(data as SandboxResponse);
      }
    };

    // Whether the last frame was refused for `requireIsolated`.
    let refused = false;
    this.terminate = () => terminate('Sandbox terminated');
    const terminate = (reason: string) => {
      if (!frame) return;
      if (frame.parentNode) {
        try {
          frame.parentNode.removeChild(frame);
        } catch {}
      }
      // Removing the frame (or dropping a pre-attach frame) also ends its
      // session and resets state cleanly, even if it has not mounted yet.
      frame = null;
      isReady = false;
      this.isolated = false;
      loadedRoutes.clear();
      this.derives = false;
      this.epoch++;
      queue = [];
      inFlightHostIds.clear();
      if (inFlightFetches.size > 0) {
        const staleFetches = Array.from(inFlightFetches.values());
        inFlightFetches.clear();
        for (const f of staleFetches) {
          f.aborted = true;
          if (f.timer !== null) clearTimeout(f.timer);
          try {
            f.controller?.abort();
          } catch {}
        }
      }
      if (pending.size > 0) {
        const stale = Array.from(pending.values());
        pending.clear();
        for (const req of stale) {
          clearTimeout(req.timer);
          req.reject(new Error(reason));
        }
      }
    };

    // A fresh frame (first use, or after a teardown) has no route modules;
    // reload every route script this session has seen before using it. Only
    // the current route is activated: the others are only registered again,
    // so their reload neither makes their derived state the one that runs nor
    // decides `derives`.
    const ensureRoutes = (state: unknown) => {
      for (const src of routeScripts) {
        if (!loadedRoutes.has(src)) {
          this.loadRoute(src, state, src === this.currentRoute).catch(() => {});
        }
      }
    };

    this.postCanvas = (message, state) => {
      // A canvas draws again and again, so it doesn't try for another frame.
      if (refused) return;
      ensureRoutes(state ?? {});
      const send = () => postToGuest(message);
      if (isReady) {
        send();
      } else {
        queue.push(send);
        ensureIframe();
      }
    };

    this.postStateSync = (delta) => {
      if (!isReady || !this.derives) return;
      postToGuest({type: AE.IPC_STATE_SYNC, delta, sysInfo: sysInfo()});
    };

    this.postRequest = (message, transferables) =>
      new Promise((resolve, reject) => {
        const reqId = `sb_${Math.random().toString(36).slice(2)}_${Date.now()}`;
        const reqEpoch = this.epoch;
        message.reqId = reqId;
        const timer = setTimeout(() => {
          if (!pending.has(reqId)) return;
          pending.delete(reqId);
          const started = isReady;
          if (this.epoch === reqEpoch) this.terminate();
          reject(
            new Error(
              started
                ? `Sandbox evaluation timed out after ${this.timeoutMs}ms`
                : `Sandbox did not start within ${this.timeoutMs}ms`,
            ),
          );
        }, this.timeoutMs);
        pending.set(reqId, {resolve, reject, timer});
        const send = () => {
          if (pending.has(reqId)) {
            ensureIframe();
            postToGuest(message, transferables);
          }
        };
        if (isReady) {
          send();
        } else {
          queue.push(send);
          ensureIframe();
        }
      });

    this.loadRoute = (src, state, activate = true) => {
      if (!routeScripts.includes(src)) routeScripts.push(src);
      loadedRoutes.add(src);
      if (activate) this.currentRoute = src;
      this.routeLoadsInFlight++;
      const settled = () => {
        this.routeLoadsInFlight = Math.max(0, this.routeLoadsInFlight - 1);
      };
      const req = this.postRequest({
        type: 'LOAD_ROUTE',
        src,
        state: sandboxStateSnapshot(state),
        sysInfo: sysInfo(),
        activate,
      });
      req.then((res) => {
        settled();
        // A later activation may have overtaken this one; only the current
        // route's reply decides.
        if (activate && src === this.currentRoute) {
          this.derives = res?.hasDerive === true;
        }
        try {
          this.onRouteLoaded?.();
        } catch {}
      }, settled);
      return req;
    };

    this.callHandler = (id, state, guestEvent, props, flags) => {
      const safeState = sandboxStateSnapshot(state);
      ensureRoutes(safeState);
      return this.postRequest({
        type: 'CALL_HANDLER',
        id,
        state: safeState,
        guestEvent,
        props,
        flags,
        sysInfo: sysInfo(),
      });
    };
  }
}

export const SANDBOX_EVENT_FIELDS: readonly string[] = [
  'type',
  'timeStamp',
  'key',
  'code',
  'repeat',
  'altKey',
  'ctrlKey',
  'shiftKey',
  'metaKey',
  'button',
  'buttons',
  'clientX',
  'clientY',
  'pointerType',
  'deltaX',
  'deltaY',
  'direction',
  'defaultPrevented',
];

/** Data fields of a synthetic event payload delivered to the sandbox. */
export const SANDBOX_PAYLOAD_FIELDS: readonly string[] = [
  'args',
  'agentInvoked',
];

/** The largest payload field (as JSON) delivered to the sandbox. */
export const SANDBOX_PAYLOAD_MAX_CHARS = 64 * 1024;

function snapshotElement(el: unknown): Record<string, unknown> | undefined {
  if (!el || typeof el !== 'object') return undefined;
  const rec = el as Record<string, unknown>;
  if (typeof rec.tagName !== 'string') return undefined;
  const out: Record<string, unknown> = {id: rec.id, tagName: rec.tagName};
  for (const k of ['value', 'checked', 'name', 'selectedIndex']) {
    const v = rec[k];
    if (v != null && typeof v !== 'object' && typeof v !== 'function') {
      out[k] = v;
    }
  }
  if (rec.dataset) out.dataset = {...(rec.dataset as Record<string, unknown>)};
  return out;
}

/**
 * Extracts an allowlisted, structured-clone-safe snapshot of a DOM event for
 * delivery to the sandbox worker.
 */
export function snapshotEvent(
  event: unknown,
  currentTarget?: unknown,
): Record<string, unknown> | undefined {
  if (!event || typeof event !== 'object') return undefined;
  const rec = event as Record<string, unknown>;
  const out: Record<string, unknown> = {};
  for (const k of SANDBOX_EVENT_FIELDS) {
    const v = rec[k];
    if (v != null && typeof v !== 'object' && typeof v !== 'function') {
      out[k] = v;
    }
  }
  out.target = snapshotElement(rec.target);
  out.currentTarget = snapshotElement(currentTarget ?? rec.currentTarget);
  // A synthetic payload (not a DOM event) also carries its data fields:
  // an agent tool's `args` and `agentInvoked` (plugins/webmcp.ts), as plain
  // JSON, so a sandboxed `execute` reads `$event.args` like a trusted one.
  if (typeof rec.preventDefault !== 'function') {
    for (const k of SANDBOX_PAYLOAD_FIELDS) {
      if (!(k in rec)) continue;
      try {
        const json = JSON.stringify(rec[k]);
        if (json !== undefined && json.length <= SANDBOX_PAYLOAD_MAX_CHARS) {
          out[k] = JSON.parse(json, (key, v) =>
            key === '__proto__' ? undefined : v,
          );
        }
      } catch {}
    }
  }
  return out;
}

/**
 * Strips functions, DOM nodes, Events, and `window` references from an object
 * so it can be safely transferred over `postMessage`.
 */
export function toCloneable(value: unknown): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (!value || typeof value !== 'object') return out;
  const rec = value as Record<string, unknown>;
  const replacer = (_k: string, v: unknown) => {
    if (typeof v === 'function') return undefined;
    if (
      v &&
      typeof v === 'object' &&
      ((typeof Node !== 'undefined' && v instanceof Node) ||
        (typeof Event !== 'undefined' && v instanceof Event) ||
        (typeof window !== 'undefined' && v === window))
    ) {
      return undefined;
    }
    return v;
  };
  for (const k of Object.keys(rec)) {
    try {
      const json = JSON.stringify(rec[k], replacer);
      if (json !== undefined) out[k] = JSON.parse(json);
    } catch {}
  }
  return out;
}

function sandboxStateSnapshot(value: unknown): Record<string, unknown> {
  const snap = toCloneable(value);
  for (const k of Object.keys(snap)) {
    if (isClientStorageKey(k)) {
      delete snap[k];
    }
  }
  return snap;
}

/** Options for invoking a sandboxed handler (`prevent`/`stop` flags and target). */
export interface SandboxRunOptions {
  prevent?: boolean;
  stop?: boolean;
  currentTarget?: unknown;
}

/**
 * Invokes a registered handler `id` inside the sandbox iframe and applies any
 * returned `stateDelta` to the host page.
 */
export async function callSandboxHandler(
  id: string,
  state?: unknown,
  event?: unknown,
  props?: unknown,
  opts?: SandboxRunOptions,
): Promise<SandboxResponse> {
  const win = hostWin();
  const A = win?.Aether;
  if (!A?.sandbox) throw new Error('Sandbox plugin not initialized');
  const stateTarget = state || A._liveState || A.state || {};
  const isState =
    !props ||
    props === stateTarget ||
    props === A.state ||
    props === A._liveState;
  const res = await A.sandbox.callHandler(
    id,
    sandboxStateSnapshot(stateTarget),
    snapshotEvent(event, opts?.currentTarget),
    isState ? undefined : toCloneable(props),
    {prevent: !!opts?.prevent, stop: !!opts?.stop},
  );
  if (res?.stateDelta) applyDelta(win, res.stateDelta);
  return res;
}

/**
 * Loads an untrusted route's `.sandbox.js` module into the sandbox iframe and
 * applies any top-level `stateDelta` to the host page.
 */
export async function loadSandboxRouteScript(
  src: string,
): Promise<SandboxResponse | undefined> {
  const win = hostWin();
  const A = win?.Aether;
  if (!A?.sandbox) throw new Error('Sandbox plugin not initialized');
  if (
    // Under the app's base path, as the page names it (`route_script_url`).
    !src.startsWith(appAssetUrl(ROUTE_SCRIPTS_URL_PREFIX)) ||
    !src.endsWith('.sandbox.js')
  ) {
    throw new Error(
      `[Aether Security] Refusing to load ${src} into the sandbox: not a route sandbox script`,
    );
  }
  if (win) watchStateForSandbox(win);
  const res = await A.sandbox.loadRoute(
    new URL(src, document.baseURI).href,
    sandboxStateSnapshot(A._liveState || A.state || {}),
  );
  if (res?.stateDelta) applyDelta(win, res.stateDelta);
  return res;
}

function pageSandboxScript(): string | undefined {
  if (typeof document === 'undefined') return undefined;
  try {
    const sys = JSON.parse(
      document.getElementById(AE.ID_SYSTEM)?.textContent || '{}',
    );
    return typeof sys?.sandbox_script === 'string' && sys.sandbox_script
      ? sys.sandbox_script
      : undefined;
  } catch {
    return undefined;
  }
}

function rethrowAsync(err: unknown): void {
  setTimeout(() => {
    throw err;
  });
}

function listsId(el: Node | undefined, attr: string, id: string): boolean {
  const v = (el as Element | undefined)?.getAttribute?.(attr);
  return !!v && v.split(/\s+/).includes(id);
}

/**
 * Dispatches a `{sandbox: id}` manifest marker to the sandbox worker after
 * synchronously applying any `ae-prevent` / `ae-stop` modifiers on `event`.
 */
export function runSandboxed(
  id: string,
  target: {sandbox: string},
  element: Node | undefined,
  event: Event | undefined,
  props: Record<string, unknown>,
): Promise<unknown> {
  const flags = {
    prevent: listsId(element, AE.ATTR_PREVENT, id),
    stop: listsId(element, AE.ATTR_STOP, id),
    currentTarget: element,
  };
  if (event) {
    if (flags.prevent) event.preventDefault?.();
    if (flags.stop) event.stopPropagation?.();
  }
  const run = hostWin()?.Aether?.callSandboxHandler;
  if (typeof run !== 'function') {
    throw new Error(
      `[Aether Security] ${id} must run in the sandbox, but the sandbox runtime is not loaded; it was not run.`,
    );
  }
  return Promise.resolve(
    run(target.sandbox, undefined, event, props, flags),
  ).catch((err: unknown) => {
    rethrowAsync(err);
    return undefined;
  });
}

/**
 * Initializes the host-side `IframeSandbox` on `window.Aether` and loads the
 * current page's sandbox route script if present.
 */
export function initSandbox(
  ctx?: PluginContext & {allowedRpc?: string[]},
): void {
  const win = hostWin();
  if (!win || win.__ae_sandbox_initialized) return;
  win.__ae_sandbox_initialized = true;

  const sys = win[AE.ID_SYSTEM] as {allowed_rpc?: string[]} | undefined;
  const allowedRpc =
    ctx?.allowedRpc || win.Aether?.allowedRpc || sys?.allowed_rpc;

  win.Aether = win.Aether || {};
  win.Aether.helpers = win.Aether.helpers || {};
  win.Aether.sandbox = new IframeSandbox(5000, allowedRpc);
  win.Aether.callSandboxHandler = callSandboxHandler;
  win.Aether.loadSandboxRouteScript = loadSandboxRouteScript;

  let bootedRoute = false;
  const bootRoute = () => {
    if (bootedRoute) return;
    bootedRoute = true;
    const src = pageSandboxScript();
    if (src) {
      const load = win.Aether?.loadSandboxRouteScript || loadSandboxRouteScript;
      Promise.resolve(load(src)).catch(rethrowAsync);
    }
  };
  if (win.Aether.ready) {
    bootRoute();
  } else {
    win.addEventListener('aether:boot', bootRoute);
  }
}

registerPlugin('sandbox', {
  name: 'sandbox',
  init: initSandbox,
  runSandboxed,
  IframeSandbox,
});

if (typeof window !== 'undefined') {
  initSandbox();
}

export default {
  name: 'sandbox',
  init: initSandbox,
  IframeSandbox,
};
