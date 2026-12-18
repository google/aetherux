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

// client/web/runtime/src/plugins/mcp_app_guest.ts
//
// The guest side of an MCP App (SEP-1865, `text/html;profile=mcp-app`): runs
// an Aether screen inside the sandboxed frame an MCP host (an agent UI, or an
// Aether `<McpApp>` embed) gives it, and bridges the screen to that host over
// JSON-RPC 2.0 `postMessage`.
//
//   1. Handshake: sends `ui/initialize` (protocolVersion "2026-01-26"),
//      applies the reply's `hostContext` (theme, `styles.variables` as CSS
//      custom properties on `:root`, `styles.css.fonts`), then sends
//      `ui/notifications/initialized`.
//   2. State: the host's notifications become the reserved `mcp.*` keys the
//      screen reads -- `mcp.input`, `mcp.result`, `mcp.hostContext`,
//      `mcp.isStreaming`, `mcp.cancelled`.
//   3. API: `Aether.mcpApp.{callTool, sendMessage, updateModelContext,
//      requestDisplayMode, openLink, downloadFile, requestTeardown,
//      onTeardown}`, and the host function `callTool` for declarative
//      handlers (`Aether.host('callTool', {name, arguments})`).
//   4. Size: a `ResizeObserver` reports `ui/notifications/size-changed`.
//   5. Teardown: answers the host's `ui/resource-teardown` after running the
//      registered teardown callbacks.
//
// Message hygiene. The guest talks only to `window.parent`, and only at the
// parent's own origin (`location.ancestorOrigins[0]`, else the referrer's
// origin): it never posts to a wildcard origin. It accepts a message only when
// `event.source` is `window.parent` and `event.origin` is that origin. Values
// the host sends are copied into plain JSON (no prototype keys, bounded depth)
// before they reach the state store. When the parent's origin cannot be
// determined (an opaque-origin host, or a host that strips the referrer on a
// browser without `ancestorOrigins`), the bridge stays off and says so.
//
// Activation: `window.__AE_MCP_APP__ === true` (set by the producer bundle,
// tools/build_app.py `dist/_aether/mcp_apps/`), or a framed page loaded with
// `?aether_mcp_app=1`. Lazy and internal (plugins.json): never in an app's
// runtime; the producer bundle inlines it.

const win = (typeof window !== 'undefined'
  ? window
  : {}) as unknown as GuestWindow & {
  Aether?: Record<string, unknown>;
  AetherPlugins?: Record<string, unknown>;
};

/** The SEP-1865 protocol version the guest speaks. */
export const MCP_APP_PROTOCOL_VERSION = '2026-01-26';
/** Query parameter that turns the guest on for a framed page. */
export const MCP_APP_QUERY_PARAM = 'aether_mcp_app';
/** The `appInfo` the guest reports in `ui/initialize`. */
export const MCP_APP_GUEST_INFO = {name: 'aetherux', version: '1.0.0'};

/** The reserved state keys the guest writes. */
export const MCP_STATE = {
  input: 'mcp.input',
  result: 'mcp.result',
  hostContext: 'mcp.hostContext',
  isStreaming: 'mcp.isStreaming',
  cancelled: 'mcp.cancelled',
} as const;

/** How long a request to the host may stay unanswered. */
export const MCP_REQUEST_TIMEOUT_MS = 120_000;
/** How long teardown callbacks may run before the guest answers anyway. */
export const MCP_TEARDOWN_TIMEOUT_MS = 3_000;

const JSONRPC = '2.0';
const METHOD_NOT_FOUND = -32601;
const INVALID_PARAMS = -32602;
const MAX_JSON_DEPTH = 32;
const MAX_CSS_VARIABLE_VALUE = 1024;
const MAX_HOST_FONTS_CSS = 65_536;
const CSS_VARIABLE_NAME = /^--[A-Za-z0-9_-]{1,128}$/;
const HOST_FONTS_STYLE_ID = '__AE_MCP_HOST_FONTS__';
const DISPLAY_MODES = new Set(['inline', 'fullscreen', 'pip']);
const OPEN_LINK_SCHEMES = new Set(['http:', 'https:', 'mailto:', 'tel:']);
const FORBIDDEN_JSON_KEYS = new Set(['__proto__', 'prototype', 'constructor']);

type JsonValue = boolean | number | string | JsonArray | JsonObject;
interface JsonArray extends Array<JsonValue | null> {}
interface JsonObject {
  [key: string]: JsonValue | null;
}

/** The window surface the guest uses; a real `window` in the page. */
export interface GuestWindow {
  parent: {postMessage(msg: unknown, targetOrigin: string): void};
  postMessage?(msg: unknown, targetOrigin: string): void;
  location: {
    search: string;
    ancestorOrigins?: {length: number; [i: number]: string};
  };
  document: Document;
  addEventListener(type: 'message', fn: (e: MessageEvent) => void): void;
  removeEventListener(type: 'message', fn: (e: MessageEvent) => void): void;
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
  requestAnimationFrame?(fn: () => void): unknown;
  ResizeObserver?: new (cb: () => void) => {
    observe(target: Element): void;
    disconnect(): void;
  };
  CustomEvent?: new (type: string) => Event;
  dispatchEvent?(e: Event): boolean;
  Aether?: {
    _applyTheme?(theme: string): void;
    applyStateUpdateImmediate?(delta: Record<string, unknown>): void;
    applyStateUpdate?(delta: Record<string, unknown>): void;
    state?: Record<string, unknown>;
    host?: {
      register?(
        id: string,
        fn: (callInfo: {args?: Record<string, unknown>}) => unknown,
        opts?: {allowUntrusted?: boolean},
      ): void;
      isRegistered?(id: string): boolean;
    };
    mcpApp?: unknown;
    registerPlugin?(name: string, plugin: unknown): void;
  };
  __AE_MCP_APP__?: unknown;
  __AE_MCP_NATIVE_HOST__?: unknown;
  innerWidth?: number;
}

interface Pending {
  resolve: (v: unknown) => void;
  reject: (e: Error) => void;
  timer: unknown;
}

/** The error a rejected `Aether.mcpApp` call carries. */
export class McpAppError extends Error {
  constructor(
    message: string,
    readonly code?: number,
    readonly data?: unknown,
  ) {
    super(message);
    this.name = 'McpAppError';
  }
}

/**
 * Whether the page runs as an MCP App: the producer bundle's flag, or a framed
 * page opened with `?aether_mcp_app=1`. A top-level page never does unless a
 * native host (`__AE_MCP_NATIVE_HOST__`, set by Android `McpAppHost.kt` and iOS
 * `AetherMcpAppHost.swift`) shimmed its `postMessage`.
 */
export function isMcpAppGuest(w: GuestWindow): boolean {
  if (!w || !w.parent) return false;
  if (w.parent === w && w.__AE_MCP_NATIVE_HOST__ !== true) return false;
  if (w.__AE_MCP_APP__ === true) return true;
  try {
    return (
      new URLSearchParams(w.location?.search || '').get(MCP_APP_QUERY_PARAM) ===
      '1'
    );
  } catch (_) {
    return false;
  }
}

/**
 * The parent's origin, the only origin the guest posts to and accepts:
 * `location.ancestorOrigins[0]` where the browser has it, else the origin of
 * `document.referrer` (the embedding document), or `'*'` when hosted in a
 * native WebView (`__AE_MCP_NATIVE_HOST__`). `null` when none names a real
 * (non-opaque) origin.
 */
export function resolveHostOrigin(w: GuestWindow): string | null {
  if (w?.__AE_MCP_NATIVE_HOST__ === true) return '*';
  const real = (o: unknown): string | null => {
    if (typeof o !== 'string' || !o || o === 'null') return null;
    try {
      const u = new URL(o);
      if (u.protocol !== 'https:' && u.protocol !== 'http:') return null;
      return u.origin;
    } catch (_) {
      return null;
    }
  };
  const ancestors = w.location?.ancestorOrigins;
  if (ancestors && ancestors.length > 0) {
    // The immediate parent is authoritative when the browser reports it, even
    // when it is opaque: the referrer could name a grandparent.
    return real(ancestors[0]);
  }
  return real(w.document?.referrer);
}

/**
 * A plain-JSON copy of `value`: objects and arrays rebuilt key by key without
 * prototype keys, non-JSON leaves (functions, symbols, non-finite numbers,
 * DOM objects) dropped, and nesting capped at `MAX_JSON_DEPTH`. Everything the
 * host sends goes through this before it reaches the state store.
 */
export function toPlainJson(
  value: unknown,
  depth = 0,
): JsonValue | null | undefined {
  if (value === null) return null;
  switch (typeof value) {
    case 'string':
    case 'boolean':
      return value as string | boolean;
    case 'number':
      return Number.isFinite(value) ? (value as number) : undefined;
    case 'object':
      break;
    default:
      return undefined;
  }
  if (depth >= MAX_JSON_DEPTH) return undefined;
  if (Array.isArray(value)) {
    const out: JsonArray = [];
    for (const item of value) {
      const v = toPlainJson(item, depth + 1);
      out.push(v === undefined ? null : v);
    }
    return out;
  }
  const tag = Object.prototype.toString.call(value);
  if (tag === '[object Date]') {
    const t = (value as Date).getTime();
    return Number.isNaN(t) ? null : new Date(t).toISOString();
  }
  // A plain object of any realm (structured clone builds the receiver's own;
  // a same-process host may hand over another realm's): its prototype is
  // null or an `Object.prototype`, whose own prototype is null.
  const proto = Object.getPrototypeOf(value);
  if (
    tag !== '[object Object]' ||
    (proto !== null && Object.getPrototypeOf(proto) !== null)
  ) {
    return undefined;
  }
  const out: JsonObject = {};
  for (const key of Object.keys(value as object)) {
    if (FORBIDDEN_JSON_KEYS.has(key)) continue;
    const v = toPlainJson((value as Record<string, unknown>)[key], depth + 1);
    if (v !== undefined) out[key] = v;
  }
  return out;
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return !!v && typeof v === 'object' && !Array.isArray(v);
}

/**
 * Applies a host context to the document: the theme (through the `system`
 * plugin's `Aether._applyTheme` when it is loaded, and the `sys.theme` key),
 * `styles.variables` as custom properties on `:root`, and `styles.css.fonts`
 * as one owned `<style>` element. Unknown or malformed entries are skipped.
 * Returns the state delta to write (`sys.theme`, when the theme is valid).
 */
export function applyHostContext(
  w: GuestWindow,
  ctx: Record<string, unknown>,
): Record<string, unknown> {
  const delta: Record<string, unknown> = {};
  const doc = w.document;
  const root = doc?.documentElement as HTMLElement | undefined;
  const theme = ctx.theme;
  if (theme === 'light' || theme === 'dark') {
    delta['sys.theme'] = theme;
    if (typeof w.Aether?._applyTheme === 'function') {
      w.Aether._applyTheme(theme);
    } else if (root) {
      root.setAttribute('data-theme', theme);
      root.style.colorScheme = theme;
      root.classList.toggle('theme-dark', theme === 'dark');
      root.classList.toggle('theme-light', theme === 'light');
    }
  }
  const styles = isPlainObject(ctx.styles) ? ctx.styles : null;
  const vars =
    styles && isPlainObject(styles.variables) ? styles.variables : null;
  if (vars && root) {
    for (const [name, value] of Object.entries(vars)) {
      if (!CSS_VARIABLE_NAME.test(name)) continue;
      if (value === undefined || value === null) {
        root.style.removeProperty(name);
      } else if (
        typeof value === 'string' &&
        value.length <= MAX_CSS_VARIABLE_VALUE
      ) {
        root.style.setProperty(name, value);
      }
    }
  }
  const fonts =
    styles && isPlainObject(styles.css) ? styles.css.fonts : undefined;
  if (typeof fonts === 'string' && fonts.length <= MAX_HOST_FONTS_CSS && doc) {
    let el = doc.getElementById(HOST_FONTS_STYLE_ID);
    if (!el) {
      el = doc.createElement('style');
      el.id = HOST_FONTS_STYLE_ID;
      (doc.head || doc.documentElement).appendChild(el);
    }
    // Text, not markup: a stylesheet's text cannot add elements or scripts.
    el.textContent = fonts;
  }
  return delta;
}

/** The SEP-1865 guest bridge for one page. */
export class McpAppGuest {
  readonly hostOrigin: string;
  private nextId = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly teardownCallbacks = new Set<() => unknown>();
  /** Requests made before the host answered `ui/initialize`. */
  private readonly queued: Array<() => void> = [];
  private hostContextValue: Record<string, unknown> = {};
  private initialized = false;
  private stopped = false;
  private resizeObserver: {
    observe(el: Element): void;
    disconnect(): void;
  } | null = null;
  private resizeScheduled = false;
  private lastSize = '';
  private readonly listener = (e: MessageEvent) => this.onMessage(e);

  constructor(
    private readonly w: GuestWindow,
    hostOrigin: string,
  ) {
    this.hostOrigin = hostOrigin;
  }

  /** Whether the host answered `ui/initialize` and the guest said `initialized`. */
  get isInitialized(): boolean {
    return this.initialized;
  }

  /** Whether the guest stopped (torn down, or the handshake failed). */
  get isStopped(): boolean {
    return this.stopped;
  }

  /** The current host context (a plain-JSON copy). */
  get hostContext(): Record<string, unknown> {
    return this.hostContextValue;
  }

  /** Starts listening and sends `ui/initialize`. Resolves after the handshake. */
  start(): Promise<void> {
    this.w.addEventListener('message', this.listener);
    return this.send(
      'ui/initialize',
      {
        protocolVersion: MCP_APP_PROTOCOL_VERSION,
        appInfo: {...MCP_APP_GUEST_INFO},
        appCapabilities: {availableDisplayModes: ['inline']},
      },
      true,
    ).then(
      (result) => {
        if (this.stopped) return;
        const res = isPlainObject(result) ? result : {};
        if (typeof res.protocolVersion !== 'string') {
          console.warn(
            '[Aether MCP App] ui/initialize reply has no protocolVersion; continuing',
          );
        }
        this.setHostContext(res.hostContext, true);
        this.initialized = true;
        this.notify('ui/notifications/initialized', {});
        this.observeSize();
        for (const flush of this.queued.splice(0)) flush();
      },
      (err) => {
        // Stopped on purpose (teardown) before the host answered: nothing to do.
        if (this.stopped) return;
        // No handshake, no bridge: calls waiting for it fail instead of hanging.
        this.stop('The MCP host did not complete ui/initialize');
        throw err;
      },
    );
  }

  /** Stops listening, rejects outstanding requests, stops size reports. */
  stop(reason = 'The MCP App was torn down'): void {
    if (this.stopped) return;
    this.stopped = true;
    this.w.removeEventListener('message', this.listener);
    this.resizeObserver?.disconnect?.();
    this.resizeObserver = null;
    for (const [id, p] of this.pending) {
      this.w.clearTimeout(p.timer);
      p.reject(new McpAppError(reason));
      this.pending.delete(id);
    }
    for (const flush of this.queued.splice(0)) flush();
  }

  /**
   * Sends a JSON-RPC request; resolves with its `result`, rejects with an
   * `McpAppError` for an `error` reply, a timeout or a stopped guest. Requests
   * made before the handshake wait for it (SEP-1865: the app sends nothing
   * but `ui/initialize` before `initialized`).
   */
  request(method: string, params: Record<string, unknown>): Promise<unknown> {
    return this.send(method, params, false);
  }

  /** Sends a JSON-RPC notification (dropped once stopped). */
  notify(method: string, params: Record<string, unknown>): void {
    if (this.stopped) return;
    this.post({jsonrpc: JSONRPC, method, params});
  }

  /** Registers a callback run before the guest answers `ui/resource-teardown`. */
  onTeardown(fn: () => unknown): () => void {
    this.teardownCallbacks.add(fn);
    return () => this.teardownCallbacks.delete(fn);
  }

  /** Handles one `message` event; exposed for tests. */
  onMessage(event: MessageEvent): void {
    if (this.stopped) return;
    // Only the parent, and only at its origin (or an empty/null origin when a
    // native WebView host shim dispatches synthetic MessageEvents). Anything
    // else -- a nested frame, a popup, another tab, a message replayed by a
    // different origin that took over the parent -- is ignored.
    const originMatches =
      this.hostOrigin === '*'
        ? event.origin === '' || event.origin === 'null'
        : event.origin === this.hostOrigin;
    if (event.source !== this.w.parent || !originMatches) {
      return;
    }
    const msg = event.data;
    if (!isPlainObject(msg) || msg.jsonrpc !== JSONRPC) return;
    const hasId =
      typeof msg.id === 'number' ||
      (typeof msg.id === 'string' && msg.id !== '');
    if (typeof msg.method === 'string') {
      if (hasId) {
        this.onRequest(msg.id, msg.method, msg.params);
      } else {
        this.onNotification(msg.method, msg.params);
      }
      return;
    }
    if (hasId && ('result' in msg || 'error' in msg)) {
      const p = this.pending.get(msg.id as number);
      if (!p) return;
      this.pending.delete(msg.id as number);
      this.w.clearTimeout(p.timer);
      if ('error' in msg && msg.error != null) {
        const err = isPlainObject(msg.error) ? msg.error : {};
        p.reject(
          new McpAppError(
            typeof err.message === 'string' ? err.message : 'MCP host error',
            typeof err.code === 'number' ? err.code : undefined,
            toPlainJson(err.data),
          ),
        );
      } else {
        p.resolve(toPlainJson(msg.result) ?? {});
      }
    }
  }

  private send(
    method: string,
    params: Record<string, unknown>,
    beforeInit: boolean,
  ): Promise<unknown> {
    if (this.stopped) {
      return Promise.reject(new McpAppError('The MCP App was torn down'));
    }
    return new Promise((resolve, reject) => {
      const go = () => {
        if (this.stopped) {
          reject(new McpAppError('The MCP App was torn down'));
          return;
        }
        const id = this.nextId++;
        const timer = this.w.setTimeout(() => {
          if (this.pending.delete(id)) {
            reject(new McpAppError(`${method}: the host did not answer`));
          }
        }, MCP_REQUEST_TIMEOUT_MS);
        this.pending.set(id, {resolve, reject, timer});
        this.post({jsonrpc: JSONRPC, id, method, params});
      };
      if (beforeInit || this.initialized) go();
      else this.queued.push(go);
    });
  }

  private post(message: Record<string, unknown>): void {
    try {
      this.w.parent.postMessage(message, this.hostOrigin);
    } catch (err) {
      console.warn('[Aether MCP App] postMessage to the host failed:', err);
    }
  }

  // Replies bypass the `stopped` check: the `ui/resource-teardown` answer is
  // sent after the guest stopped.
  private respond(id: unknown, result: unknown): void {
    this.post({jsonrpc: JSONRPC, id, result});
  }

  private respondError(id: unknown, code: number, message: string): void {
    this.post({jsonrpc: JSONRPC, id, error: {code, message}});
  }

  private onRequest(id: unknown, method: string, params: unknown): void {
    switch (method) {
      case 'ui/resource-teardown':
        void this.teardown().then(() => this.respond(id, {}));
        return;
      case 'ping':
        this.respond(id, {});
        return;
      default:
        this.respondError(id, METHOD_NOT_FOUND, `Method not found: ${method}`);
    }
  }

  private onNotification(method: string, raw: unknown): void {
    const params = isPlainObject(raw) ? raw : {};
    switch (method) {
      case 'ui/notifications/tool-input-partial':
        this.write({
          [MCP_STATE.input]: toPlainJson(params.arguments) ?? {},
          [MCP_STATE.isStreaming]: true,
          [MCP_STATE.cancelled]: false,
        });
        return;
      case 'ui/notifications/tool-input':
        this.write({
          [MCP_STATE.input]: toPlainJson(params.arguments) ?? {},
          [MCP_STATE.isStreaming]: false,
          [MCP_STATE.cancelled]: false,
        });
        return;
      case 'ui/notifications/tool-result':
        this.write({
          [MCP_STATE.result]: toPlainJson(params) ?? {},
          [MCP_STATE.isStreaming]: false,
        });
        return;
      case 'ui/notifications/tool-cancelled':
        this.write({
          [MCP_STATE.cancelled]: true,
          [MCP_STATE.isStreaming]: false,
        });
        return;
      case 'ui/notifications/host-context-changed':
        this.setHostContext(params, false);
        return;
      default:
      // Unknown notifications are ignored (JSON-RPC: no reply).
    }
  }

  /** Replaces (initialize) or merges (host-context-changed) the context. */
  private setHostContext(raw: unknown, replace: boolean): void {
    const next = toPlainJson(raw);
    const ctx = isPlainObject(next) ? next : {};
    this.hostContextValue = replace ? ctx : {...this.hostContextValue, ...ctx};
    const delta = applyHostContext(this.w, ctx);
    delta[MCP_STATE.hostContext] = this.hostContextValue;
    this.write(delta);
  }

  private write(delta: Record<string, unknown>): void {
    const aether = this.w.Aether;
    const apply =
      aether?.applyStateUpdateImmediate ?? aether?.applyStateUpdate ?? null;
    if (typeof apply === 'function') {
      try {
        (apply as (d: Record<string, unknown>, o?: unknown) => void).call(
          aether,
          delta,
          {allowSys: true},
        );
      } catch (err) {
        console.warn('[Aether MCP App] state update failed:', err);
      }
    }
  }

  private async teardown(): Promise<void> {
    const callbacks = Array.from(this.teardownCallbacks);
    this.teardownCallbacks.clear();
    const runs = callbacks.map((fn) => {
      try {
        return Promise.resolve(fn()).catch((err) =>
          console.warn('[Aether MCP App] teardown callback failed:', err),
        );
      } catch (err) {
        console.warn('[Aether MCP App] teardown callback failed:', err);
        return Promise.resolve();
      }
    });
    await new Promise<void>((resolve) => {
      const timer = this.w.setTimeout(resolve, MCP_TEARDOWN_TIMEOUT_MS);
      Promise.all(runs).then(() => {
        this.w.clearTimeout(timer);
        resolve();
      });
    });
    try {
      const Ev = this.w.CustomEvent;
      if (
        typeof Ev === 'function' &&
        typeof this.w.dispatchEvent === 'function'
      ) {
        this.w.dispatchEvent(new Ev('aether:mcp-app-teardown'));
      }
    } catch (_) {}
    this.stop();
  }

  /** Reports the document's size, once per frame and only when it changed. */
  private observeSize(): void {
    const RO = this.w.ResizeObserver;
    const doc = this.w.document;
    if (typeof RO !== 'function' || !doc?.documentElement) return;
    const measure = () => {
      this.resizeScheduled = false;
      if (this.stopped) return;
      const html = doc.documentElement as HTMLElement;
      // Height at max-content, so content taller than the frame is reported
      // in full instead of being clamped to the frame (as ext-apps measures).
      const prev = html.style.height;
      html.style.height = 'max-content';
      const height = Math.ceil(html.getBoundingClientRect().height);
      html.style.height = prev;
      const width = Math.ceil(
        this.w.innerWidth ?? html.getBoundingClientRect().width,
      );
      const key = `${width}x${height}`;
      if (key === this.lastSize) return;
      this.lastSize = key;
      this.notify('ui/notifications/size-changed', {width, height});
    };
    const schedule = () => {
      if (this.resizeScheduled || this.stopped) return;
      this.resizeScheduled = true;
      if (typeof this.w.requestAnimationFrame === 'function') {
        this.w.requestAnimationFrame(measure);
      } else {
        this.w.setTimeout(measure, 16);
      }
    };
    const observer = new RO(schedule);
    this.resizeObserver = observer;
    observer.observe(doc.documentElement);
    if (doc.body) observer.observe(doc.body);
    schedule();
  }
}

function inactive(): Promise<never> {
  return Promise.reject(
    new McpAppError('This page is not running as an MCP App'),
  );
}

/** The `Aether.mcpApp` API over a guest (or an inactive stub when null). */
export function createMcpAppApi(getGuest: () => McpAppGuest | null) {
  const call = (method: string, params: Record<string, unknown>) => {
    const g = getGuest();
    return g ? g.request(method, params) : inactive();
  };
  return {
    /** Whether the page runs as an MCP App with a connected host. */
    get isActive(): boolean {
      const g = getGuest();
      return !!g && !g.isStopped;
    },
    /** The host context the host last sent (`mcp.hostContext`). */
    get hostContext(): Record<string, unknown> | null {
      return getGuest()?.hostContext ?? null;
    },
    /** `tools/call`: runs a tool of the app's MCP server through the host. */
    callTool(
      name: string,
      args: Record<string, unknown> = {},
    ): Promise<unknown> {
      if (typeof name !== 'string' || !name) {
        return Promise.reject(
          new McpAppError('callTool: a tool name is required', INVALID_PARAMS),
        );
      }
      return call('tools/call', {name, arguments: toPlainJson(args) ?? {}});
    },
    /** `ui/message`: adds a user message to the conversation. */
    sendMessage(content: string | unknown[]): Promise<unknown> {
      const blocks =
        typeof content === 'string'
          ? [{type: 'text', text: content}]
          : toPlainJson(content);
      if (!Array.isArray(blocks)) {
        return Promise.reject(
          new McpAppError(
            'sendMessage: content must be text or content blocks',
            INVALID_PARAMS,
          ),
        );
      }
      return call('ui/message', {role: 'user', content: blocks});
    },
    /** `ui/update-model-context`: replaces what the model knows about the app. */
    updateModelContext(
      context:
        | string
        | {content?: unknown[]; structuredContent?: Record<string, unknown>},
    ): Promise<unknown> {
      const params =
        typeof context === 'string'
          ? {content: [{type: 'text', text: context}]}
          : toPlainJson(context);
      if (!isPlainObject(params)) {
        return Promise.reject(
          new McpAppError(
            'updateModelContext: expected text or {content, structuredContent}',
            INVALID_PARAMS,
          ),
        );
      }
      return call('ui/update-model-context', params as Record<string, unknown>);
    },
    /** `ui/request-display-mode`: resolves with the mode the host granted. */
    requestDisplayMode(
      mode: 'inline' | 'fullscreen' | 'pip',
    ): Promise<unknown> {
      if (!DISPLAY_MODES.has(mode)) {
        return Promise.reject(
          new McpAppError(
            `requestDisplayMode: unknown mode ${JSON.stringify(mode)}`,
            INVALID_PARAMS,
          ),
        );
      }
      return call('ui/request-display-mode', {mode});
    },
    /** `ui/open-link`: asks the host to open an http(s), mailto or tel URL. */
    openLink(url: string): Promise<unknown> {
      let parsed: URL;
      try {
        parsed = new URL(String(url));
      } catch (_) {
        return Promise.reject(
          new McpAppError('openLink: not an absolute URL', INVALID_PARAMS),
        );
      }
      if (!OPEN_LINK_SCHEMES.has(parsed.protocol)) {
        return Promise.reject(
          new McpAppError(
            `openLink: ${parsed.protocol} URLs are not allowed`,
            INVALID_PARAMS,
          ),
        );
      }
      return call('ui/open-link', {url: parsed.href});
    },
    /** `ui/download-file`: hands the host resources to save. */
    downloadFile(contents: unknown[]): Promise<unknown> {
      const list = toPlainJson(contents);
      if (!Array.isArray(list)) {
        return Promise.reject(
          new McpAppError(
            'downloadFile: contents must be an array',
            INVALID_PARAMS,
          ),
        );
      }
      return call('ui/download-file', {contents: list});
    },
    /** `ui/notifications/request-teardown`: asks the host to close the app. */
    requestTeardown(): void {
      getGuest()?.notify('ui/notifications/request-teardown', {});
    },
    /**
     * Runs `fn` (awaited, up to a few seconds) before the guest answers the
     * host's `ui/resource-teardown`. Returns an unsubscribe function.
     */
    onTeardown(fn: () => unknown): () => void {
      const g = getGuest();
      return g ? g.onTeardown(fn) : () => false;
    },
  };
}

/** Surface exposed on `Aether.mcpApp` for an MCP App screen. */
export type McpAppApi = ReturnType<typeof createMcpAppApi>;

let guest: McpAppGuest | null = null;
let started = false;

/**
 * Starts the bridge for this page once: returns the guest, or null when the
 * page is not an MCP App or the host's origin is unknown.
 */
export function startMcpAppGuest(w: GuestWindow = win): McpAppGuest | null {
  if (started) return guest;
  started = true;
  if (!isMcpAppGuest(w)) return null;
  const origin = resolveHostOrigin(w);
  if (!origin) {
    console.warn(
      '[Aether MCP App] the host frame origin is unknown (opaque, or no ' +
        'ancestorOrigins / referrer); the MCP App bridge is off.',
    );
    return null;
  }
  const g = new McpAppGuest(w, origin);
  guest = g;
  g.start().catch((err) =>
    console.warn('[Aether MCP App] ui/initialize failed:', err),
  );
  // Declarative handlers reach `tools/call` as a host function; an app that
  // registered its own `callTool` keeps it.
  const host = w.Aether?.host;
  if (
    host &&
    typeof host.register === 'function' &&
    !host.isRegistered?.('callTool')
  ) {
    host.register(
      'callTool',
      (callInfo: {args?: Record<string, unknown>}) => {
        const args = callInfo?.args ?? {};
        const name = args.name;
        const toolArgs = isPlainObject(args.arguments) ? args.arguments : {};
        if (typeof name !== 'string' || !name) return undefined;
        return g.request('tools/call', {
          name,
          arguments: toPlainJson(toolArgs) ?? {},
        });
      },
      {allowUntrusted: true},
    );
  }
  return g;
}

/** Test seam: forgets the page's guest so a spec can start another. */
export function resetMcpAppGuestForTests(): void {
  guest?.stop();
  guest = null;
  started = false;
}

const mcpAppGuestPlugin = {
  name: 'mcp_app_guest',
  /** The reserved keys exist (unset input/result) before the host speaks. */
  seedState(): Record<string, unknown> | undefined {
    if (!isMcpAppGuest(win)) return undefined;
    return {[MCP_STATE.isStreaming]: false, [MCP_STATE.cancelled]: false};
  },
  // After the page hydrated (at boot, or on arrival as a lazy chunk): the
  // state store and the host-function registry exist by then.
  afterHydrate(): void {
    startMcpAppGuest(win);
  },
};

if (typeof window !== 'undefined') {
  win.Aether = win.Aether ?? {};
  win.Aether.mcpApp = createMcpAppApi(() => guest);
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.mcp_app_guest = mcpAppGuestPlugin;
  win.Aether.registerPlugin?.('mcp_app_guest', mcpAppGuestPlugin);
}
