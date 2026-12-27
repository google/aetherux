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
 * client/web/runtime/src/plugins/iframe.ts
 *
 * Dedicated Aether runtime bridge plugin for <Html> iframe guest viewports.
 * Manages bidirectional IPC, params observation, and action event dispatch.
 * It also hosts MCP App embeds (`<McpApp>`): see "MCP App embeds" below.
 */

import {appAssetUrl} from '../app_base';
import {AE, isSafeBoundUrl} from '../constants';
import {settleSuspense, suspendSuspense, suspenseSourceId} from '../suspense';
import {trustedAttrValue} from '../trusted_types';

// ---------------------------------------------------------------------------
// MCP App embeds
// ---------------------------------------------------------------------------

/**
 * The web host of MCP App embeds (`<McpApp>`, `UIScreen.mcp_app_embeds`):
 * resolution of each embed, its slot state, its lifecycle actions and the
 * host side of the SEP-1865 JSON-RPC bridge to the embedded app. Bundled into
 * this lazy plugin, which the SSR marks required on every page with an embed.
 *
 * The SSR (`client/web/ssr/src/html/mcp_apps.rs`) renders each embed's frame
 * as an empty `<iframe sandbox="allow-scripts" data-ae-mcp-app="<id>">` shell
 * and the screen's embeds as a JSON table inside the root:
 *
 *   <script type="application/json" ae-mcp-apps>[{"i": id, "s": server,
 *     "u": uri | null, "ue": uri expr id | null, "in": input expr id | null,
 *     "re": result expr id | null, "tr": tool-call result expr id | null,
 *     "dm": display mode, "a": {trigger: action id}}]</script>
 *
 * For each embed whose frame is mounted, the host:
 *
 *  1. resolves the URI (the literal, or the expression's value; re-resolved
 *     when the value changes, cancelling a resolution in flight) through the
 *     app's `mcp.readResource` host function when one is registered (its
 *     result is always untrusted) or the Aether server's
 *     `GET /_aether/api/v1/mcp_apps/resolve` (same origin);
 *  2. writes the slot state `mcp_apps.<id>.status` (`loading` -> `ready` |
 *     `error`), `.format`, `.error`, `.kind`;
 *  3. runs the embed's `onLoad` (`$event = {format}`) or `onError`
 *     (`$event = {error, kind}`) action, and hands a failure to the nearest
 *     error boundary, whose reset re-resolves the embed;
 *  4. loads the frame: `src` (or `srcdoc` for inline HTML), always
 *     `sandbox="allow-scripts"` (an opaque origin), `allow` only for a
 *     trusted embed's permissions, and starts the handshake clock on load;
 *  5. bridges the app (SEP-1865): answers `ui/initialize`, becomes ready on
 *     `ui/notifications/initialized`, then sends `tool-input` / `tool-result`
 *     (again whenever their value changes), routes `tools/call`,
 *     `ui/message`, `ui/update-model-context` and `ui/open-link` to the
 *     embed's actions, applies `size-changed`, and answers everything else
 *     with a JSON-RPC error.
 *
 * Every message from an embed's frame is consumed here, so JSON-RPC traffic
 * never reaches the frame's generic `ae-message` action. A message is
 * accepted only when its `source` is the window of the frame it claims, and
 * only for the document the host loaded (a resolution in flight, or a failed
 * embed, answers nothing).
 *
 * Everything the module needs from the page comes through `McpAppHostDeps`,
 * so its logic runs (and is specified) without a DOM.
 */

/** The frame attribute naming the embed it renders. */
export const ATTR_MCP_APP = 'data-ae-mcp-app';
/** The attribute of the JSON table of a screen's embeds. */
export const ATTR_MCP_APPS_TABLE = 'ae-mcp-apps';
/** The runtime-owned state prefix of the slot state. */
export const MCP_APPS_STATE_PREFIX = 'mcp_apps.';
/** The SEP-1865 protocol version the host speaks. */
export const MCP_APP_PROTOCOL_VERSION = '2026-01-26';
/** How long a loaded frame has to send `ui/initialize`. */
export const MCP_APP_HANDSHAKE_TIMEOUT_MS = 10_000;
/** The Aether server's resolver endpoint (contract C2). */
export const MCP_APP_RESOLVE_PATH = '/_aether/api/v1/mcp_apps/resolve';
/** The host function an embedding app registers to resolve embeds itself. */
export const MCP_APP_READ_RESOURCE_FN = 'mcp.readResource';
/** The tallest frame an app may ask for, in CSS pixels. */
export const MCP_APP_MAX_HEIGHT_PX = 20_000;

/** Why an embed failed (contract C3). */
export type McpAppErrorKind =
  | 'resolve'
  | 'format'
  | 'policy'
  | 'handshake'
  | 'crashed'
  | 'render';

const ERROR_KINDS: ReadonlySet<string> = new Set([
  'resolve',
  'format',
  'policy',
  'handshake',
  'crashed',
  'render',
]);

/** One entry of the SSR's embed table. */
export interface McpAppSpec {
  i: string;
  s: string;
  u: string | null;
  ue: string | null;
  in: string | null;
  re: string | null;
  tr: string | null;
  dm: string;
  a: Record<string, string>;
}

/** What a resolver returns (contract C2's resolve JSON). */
export interface McpAppResolution {
  format: string;
  url?: string;
  html?: string;
  meta?: {permissions?: unknown; [k: string]: unknown};
  trusted?: boolean;
}

/** The page context `ui/initialize` and `host-context-changed` carry. */
export interface McpAppHostContextBase {
  theme: 'light' | 'dark';
  variables: Record<string, string>;
}

/** The minimal frame surface the host uses (an `HTMLIFrameElement`). */
export interface McpAppFrame {
  readonly isConnected: boolean;
  readonly contentWindow: unknown;
  readonly style: {height: string; display?: string};
  getAttribute(name: string): string | null;
  setAttribute(name: string, value: string): void;
  removeAttribute(name: string): void;
  addEventListener(type: string, cb: () => void): void;
  removeEventListener(type: string, cb: () => void): void;
  closest?(selector: string): unknown;
}

/** What the host needs from the page. */
export interface McpAppHostDeps {
  /** Evaluates a manifest expression, with `$event` bound when given. */
  evalExpr(id: string, event?: Record<string, unknown>): unknown;
  /** Runs a manifest action with `$event`. May throw. */
  executeAction(
    id: string,
    frame: McpAppFrame | undefined,
    event: Record<string, unknown>,
  ): unknown;
  /** Writes state keys (null clears a value). */
  setState(delta: Record<string, unknown>): void;
  /** The app's `mcp.readResource` host function, when registered. */
  readResource(): ((args: Record<string, unknown>) => unknown) | undefined;
  /** `fetch`, for the Aether server's resolver. */
  fetch?: (
    url: string,
    init: {
      headers: Record<string, string>;
      credentials: 'same-origin';
      signal?: unknown;
    },
  ) => Promise<{ok: boolean; status: number; json(): Promise<unknown>}>;
  /** An `AbortController`, when the platform has one. */
  createAbort?: () => {signal: unknown; abort(): void};
  /** The page's origin (`location.origin`). */
  origin(): string;
  /** The page's theme and design-token variables. */
  hostContext(): McpAppHostContextBase;
  /** Opens an http(s) URL in a new browsing context. */
  openUrl(url: string): void;
  /** Posts a message to a frame's window (target origin `*`: it is opaque). */
  post(target: unknown, message: unknown): void;
  /** The runtime's version, for `hostInfo`. */
  clientVersion(): string;
  /**
   * Hands a failure to the nearest error boundary, registering `onReset` to
   * run when that boundary resets; false when the frame has no boundary.
   */
  triggerBoundary?(
    frame: McpAppFrame,
    error: Error,
    onReset: () => void,
  ): boolean;
  /** Logs a host diagnostic. */
  warn?(message: string, detail?: unknown): void;
  setTimeout(cb: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
  /**
   * Holds the pending SUSPENSE `frame` is in on `source` (an embed's first
   * resolution, README §7 rule 4d); defaults to `suspendSuspense`.
   */
  suspend?(frame: McpAppFrame, source: string): void;
  /** Settles `source`; defaults to `settleSuspense`. */
  settle?(source: string): void;
}

function defaultSuspend(frame: McpAppFrame, source: string): void {
  suspendSuspense(frame as unknown as Element, source);
}

/** A failure with its contract kind. */
export class McpAppError extends Error {
  constructor(
    message: string,
    readonly kind: McpAppErrorKind,
  ) {
    super(message);
    this.name = 'McpAppError';
  }
}

/** Whether `id` is a valid embed id (`[A-Za-z0-9_-]+`). */
export function isValidEmbedId(id: unknown): id is string {
  return typeof id === 'string' && /^[A-Za-z0-9_-]+$/.test(id);
}

/** JSON with sorted object keys, for deep-equality checks; `undefined` when not JSON. */
export function stableJson(value: unknown): string | undefined {
  const seen = new Set<unknown>();
  const walk = (v: unknown): unknown => {
    if (v === null || typeof v !== 'object') return v;
    if (seen.has(v)) throw new TypeError('cyclic');
    seen.add(v);
    try {
      if (Array.isArray(v)) return v.map(walk);
      const out: Record<string, unknown> = {};
      for (const k of Object.keys(v as object).sort()) {
        out[k] = walk((v as Record<string, unknown>)[k]);
      }
      return out;
    } finally {
      seen.delete(v);
    }
  };
  try {
    return JSON.stringify(walk(value));
  } catch {
    return undefined;
  }
}

/** A plain JSON copy of `value` (state proxies, dates and functions dropped). */
function jsonCopy(value: unknown): unknown {
  const json = stableJson(value);
  return json === undefined ? undefined : JSON.parse(json);
}

/** Permissions-Policy names of SEP-1865 `_meta.ui.permissions`. */
const PERMISSION_FEATURES: Record<string, string> = {
  camera: 'camera',
  microphone: 'microphone',
  geolocation: 'geolocation',
  clipboardWrite: 'clipboard-write',
};

/**
 * The frame's `allow` value: the known permissions of a trusted embed, empty
 * for an untrusted one or when none is known. Unknown names are denied.
 */
export function frameAllowList(permissions: unknown, trusted: boolean): string {
  if (!trusted || !Array.isArray(permissions)) return '';
  const features: string[] = [];
  for (const p of permissions) {
    const f = typeof p === 'string' ? PERMISSION_FEATURES[p] : undefined;
    if (f && !features.includes(f)) features.push(f);
  }
  return features.join('; ');
}

/** `url` resolved against `origin` when it is http(s); null otherwise. */
export function httpUrl(url: unknown, origin: string): string | null {
  if (typeof url !== 'string' || !url.trim()) return null;
  try {
    const parsed = new URL(url, origin || 'http://aether.invalid/');
    if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') {
      return null;
    }
    return parsed.href;
  } catch {
    return null;
  }
}

/**
 * Checks a resolver's answer. HTML only (the web renders every format as
 * HTML); a URL must be http(s); a host-function answer is never trusted.
 */
export function validateResolution(
  raw: unknown,
  origin: string,
  fromHostFunction: boolean,
): {url: string | null; html: string | null; allow: string; trusted: boolean} {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) {
    throw new McpAppError('The resolver returned no resolution.', 'resolve');
  }
  const r = raw as McpAppResolution & {error?: unknown; kind?: unknown};
  if (typeof r.error === 'string') {
    throw new McpAppError(
      r.error,
      typeof r.kind === 'string' && ERROR_KINDS.has(r.kind)
        ? (r.kind as McpAppErrorKind)
        : 'resolve',
    );
  }
  if (r.format !== 'html') {
    throw new McpAppError(
      `Unsupported embed format ${JSON.stringify(r.format)}; this client renders "html".`,
      'format',
    );
  }
  const trusted = !fromHostFunction && r.trusted === true;
  const allow = frameAllowList(r.meta?.permissions, trusted);
  if (r.url !== undefined && r.url !== null && r.url !== '') {
    const url = httpUrl(r.url, origin);
    if (!url) {
      throw new McpAppError('The embed URL is not an http(s) URL.', 'policy');
    }
    return {url, html: null, allow, trusted};
  }
  if (typeof r.html === 'string' && r.html) {
    return {url: null, html: r.html, allow, trusted};
  }
  throw new McpAppError(
    'The resolution has neither a url nor html.',
    'resolve',
  );
}

/** A `result_expr` value as a CallToolResult-shaped object. */
export function toolResultParams(value: unknown): Record<string, unknown> {
  if (
    value &&
    typeof value === 'object' &&
    !Array.isArray(value) &&
    (Array.isArray((value as {content?: unknown}).content) ||
      'structuredContent' in (value as object))
  ) {
    return value as Record<string, unknown>;
  }
  const text = typeof value === 'string' ? value : (stableJson(value) ?? '');
  const out: Record<string, unknown> = {content: [{type: 'text', text}]};
  if (value && typeof value === 'object' && !Array.isArray(value)) {
    out.structuredContent = value;
  }
  return out;
}

interface RpcMessage {
  jsonrpc: '2.0';
  id?: string | number | null;
  method?: string;
  params?: unknown;
  result?: unknown;
  error?: unknown;
}

function isRpc(data: unknown): data is RpcMessage {
  return (
    !!data &&
    typeof data === 'object' &&
    (data as {jsonrpc?: unknown}).jsonrpc === '2.0'
  );
}

/** A JSON-RPC error. */
class RpcError extends Error {
  constructor(
    readonly code: number,
    message: string,
  ) {
    super(message);
  }
}

const RPC_INVALID_REQUEST = -32600;
const RPC_METHOD_NOT_FOUND = -32601;
const RPC_INVALID_PARAMS = -32602;
const RPC_INTERNAL_ERROR = -32603;

type Status = 'idle' | 'loading' | 'ready' | 'error';

/** One embed on the page. */
class EmbedController {
  frame: McpAppFrame | null = null;
  status: Status = 'idle';
  /** The URI the current (or last) resolution is for. */
  uri: string | null = null;
  /** Bumped by every resolution and teardown; stale answers are dropped. */
  generation = 0;
  abort: {abort(): void} | null = null;
  /** The document the frame shows came from this generation (null: none). */
  loadedGeneration: number | null = null;
  initialized = false;
  ready = false;
  handshakeTimer: unknown = null;
  loadListener: (() => void) | null = null;
  lastInput: string | undefined;
  lastResult: string | undefined;
  lastTheme: string | undefined;
  nextRequestId = 1;
  /** A resolution finished (or failed) once: later ones suspend nothing. */
  settledOnce = false;
  /** The embed as a suspension source while its first resolution runs. */
  suspenseSource: string | null = null;

  constructor(
    readonly spec: McpAppSpec,
    readonly table: {readonly isConnected: boolean},
    /** Finds the embed's mounted frame (null when it is not mounted). */
    readonly findFrame: (id: string) => McpAppFrame | null,
    /** Re-resolves the embed; handed to its error boundary's reset. */
    readonly onReset: () => void,
  ) {}
}

/** The SSR table's entries, validated; malformed entries are dropped. */
export function parseEmbedTable(text: string): McpAppSpec[] {
  let raw: unknown;
  try {
    raw = JSON.parse(text || '[]');
  } catch {
    return [];
  }
  if (!Array.isArray(raw)) return [];
  const str = (v: unknown): string | null =>
    typeof v === 'string' && v ? v : null;
  const out: McpAppSpec[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== 'object') continue;
    const e = entry as Record<string, unknown>;
    if (!isValidEmbedId(e['i'])) continue;
    const a: Record<string, string> = {};
    const actions = e['a'];
    if (actions && typeof actions === 'object') {
      for (const [k, v] of Object.entries(actions)) {
        if (typeof v === 'string' && v) a[k] = v;
      }
    }
    const spec: McpAppSpec = {
      i: e['i'] as string,
      s: typeof e['s'] === 'string' ? e['s'] : '',
      u: str(e['u']),
      ue: str(e['ue']),
      in: str(e['in']),
      re: str(e['re']),
      tr: str(e['tr']),
      dm: str(e['dm']) ?? 'inline',
      a,
    };
    if (!spec.u && !spec.ue) continue;
    out.push(spec);
  }
  return out;
}

/** The host of every embed on the page. */
export class McpAppHost {
  private readonly embeds: EmbedController[] = [];
  private syncing = false;
  private resync = false;

  constructor(private readonly deps: McpAppHostDeps) {}

  /** The live embeds' ids, for tests and diagnostics. */
  embedIds(): string[] {
    return this.embeds.map((c) => c.spec.i);
  }

  /** The status of an embed, for tests and diagnostics. */
  statusOf(id: string): Status | undefined {
    return this.embeds.find((c) => c.spec.i === id)?.status;
  }

  /**
   * Takes the embeds of one SSR table: `findFrame(id)` returns the embed's
   * mounted frame (or null). Tables already taken are ignored; embeds of
   * tables that left the document are disposed.
   */
  addTable(
    table: {readonly isConnected: boolean; readonly textContent: string | null},
    findFrame: (id: string) => McpAppFrame | null,
  ): void {
    this.prune();
    if (this.embeds.some((c) => c.table === table)) {
      this.sync();
      return;
    }
    for (const spec of parseEmbedTable(table.textContent || '')) {
      if (this.embeds.some((c) => c.spec.i === spec.i && c.table.isConnected)) {
        this.deps.warn?.(
          `Two embeds on the page have the id ${spec.i}; the second is ignored.`,
        );
        continue;
      }
      this.embeds.push(
        new EmbedController(spec, table, findFrame, () => this.retry(spec.i)),
      );
    }
    this.sync();
  }

  /** Disposes the embeds whose table left the document. */
  prune(): void {
    for (let i = this.embeds.length - 1; i >= 0; i--) {
      const c = this.embeds[i];
      if (c.table.isConnected) continue;
      this.embeds.splice(i, 1);
      this.dispose(c);
    }
  }

  /**
   * Brings every embed up to date: (re-)finds its frame, re-resolves when its
   * URI changed, and re-sends input / result / host context that changed.
   * Called after every state transaction.
   */
  sync(): void {
    if (this.syncing) {
      this.resync = true;
      return;
    }
    this.syncing = true;
    try {
      this.prune();
      for (let pass = 0; pass < 4; pass++) {
        this.resync = false;
        for (const c of [...this.embeds]) this.syncOne(c);
        if (!this.resync) break;
      }
    } finally {
      this.syncing = false;
    }
  }

  private syncOne(c: EmbedController): void {
    if (!c.table.isConnected) return;
    if (!c.frame || !c.frame.isConnected) {
      const frame = c.findFrame(c.spec.i);
      if (frame !== c.frame) {
        this.detachFrame(c);
        c.frame = frame;
        // A (re)mounted frame shows nothing yet: resolve for it.
        c.uri = null;
        c.status = 'idle';
      }
    }
    if (!c.frame || !c.frame.isConnected) return;
    const uri = this.evaluateUri(c);
    // `idle` (never resolved, or reset) resolves even an absent URI, so that
    // a missing URI is reported once; afterwards only a change re-resolves.
    if (uri !== c.uri || c.status === 'idle') {
      this.resolve(c, uri);
      return;
    }
    if (c.ready) this.sendChanges(c);
  }

  private evaluateUri(c: EmbedController): string | null {
    if (c.spec.u) return c.spec.u;
    if (!c.spec.ue) return null;
    let v: unknown;
    try {
      v = this.deps.evalExpr(c.spec.ue);
    } catch {
      v = null;
    }
    return typeof v === 'string' && v ? v : null;
  }

  /** The current value of a manifest expression, as plain JSON; undefined on failure. */
  private value(id: string | null, event?: Record<string, unknown>): unknown {
    if (!id) return undefined;
    try {
      return jsonCopy(this.deps.evalExpr(id, event));
    } catch {
      return undefined;
    }
  }

  private writeState(
    c: EmbedController,
    fields: Record<string, unknown>,
  ): void {
    const delta: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(fields)) {
      delta[`${MCP_APPS_STATE_PREFIX}${c.spec.i}.${k}`] = v;
    }
    try {
      this.deps.setState(delta);
    } catch (err) {
      this.deps.warn?.('Could not write the embed slot state', err);
    }
  }

  private runAction(
    c: EmbedController,
    trigger: string,
    event: Record<string, unknown>,
  ): boolean {
    const id = c.spec.a[trigger];
    if (!id) return false;
    this.deps.executeAction(id, c.frame ?? undefined, event);
    return true;
  }

  /** Stops talking to the frame's current document (teardown first, if it was live). */
  private unload(c: EmbedController, teardown: boolean): void {
    if (teardown && c.frame && c.ready) {
      this.request(c, 'ui/resource-teardown', {});
    }
    if (c.handshakeTimer !== null) {
      this.deps.clearTimeout(c.handshakeTimer);
      c.handshakeTimer = null;
    }
    if (c.loadListener && c.frame) {
      c.frame.removeEventListener('load', c.loadListener);
    }
    c.loadListener = null;
    c.abort?.abort();
    c.abort = null;
    c.loadedGeneration = null;
    c.initialized = false;
    c.ready = false;
    c.lastInput = undefined;
    c.lastResult = undefined;
    c.lastTheme = undefined;
  }

  private detachFrame(c: EmbedController): void {
    this.unload(c, true);
    c.generation++;
  }

  private dispose(c: EmbedController): void {
    this.detachFrame(c);
    c.frame = null;
    this.settleSuspenseOf(c);
  }

  /** Holds the frame's pending SUSPENSE while the embed first resolves. */
  private suspendFor(c: EmbedController): void {
    if (c.settledOnce || !c.frame) return;
    const source = suspenseSourceId(c.frame as unknown as Element, 'mcp');
    c.suspenseSource = source;
    (this.deps.suspend ?? defaultSuspend)(c.frame, source);
  }

  private settleSuspenseOf(c: EmbedController): void {
    const source = c.suspenseSource;
    if (!source) return;
    c.suspenseSource = null;
    (this.deps.settle ?? settleSuspense)(source);
  }

  /** Re-resolves an embed from scratch (an error boundary was reset). */
  retry(id: string): void {
    const c = this.embeds.find((e) => e.spec.i === id);
    if (!c) return;
    c.uri = null;
    c.status = 'idle';
    this.sync();
  }

  /** Sends `ui/resource-teardown` to every live app (the page is going away). */
  teardownAll(): void {
    for (const c of this.embeds) {
      if (c.ready) this.request(c, 'ui/resource-teardown', {});
    }
  }

  private resolve(c: EmbedController, uri: string | null): void {
    this.unload(c, true);
    const generation = ++c.generation;
    c.uri = uri;
    c.status = 'loading';
    this.writeState(c, {
      status: 'loading',
      format: 'html',
      error: null,
      kind: null,
    });
    this.suspendFor(c);
    if (!uri || !uri.startsWith('ui://')) {
      this.fail(
        c,
        generation,
        new McpAppError(
          uri
            ? `Not a ui:// resource URI: ${uri}`
            : 'The embed has no resource URI.',
          'resolve',
        ),
      );
      return;
    }
    const readResource = this.deps.readResource();
    let pending: Promise<unknown>;
    const fromHost = !!readResource;
    if (readResource) {
      pending = Promise.resolve().then(() =>
        readResource({
          server: c.spec.s,
          uri,
          accept: ['html'],
          embedId: c.spec.i,
        }),
      );
    } else if (this.deps.fetch) {
      const abort = this.deps.createAbort?.() ?? null;
      c.abort = abort;
      const query = new URLSearchParams({uri});
      if (c.spec.s) query.set('server', c.spec.s);
      query.set('accept', 'html');
      // Under the app's base path, like every other app endpoint.
      const url = `${this.deps.origin()}${appAssetUrl(MCP_APP_RESOLVE_PATH)}?${query.toString()}`;
      pending = this.deps
        .fetch(url, {
          headers: {Accept: 'application/json'},
          credentials: 'same-origin',
          signal: abort?.signal,
        })
        .then(
          async (res) => {
            let body: unknown;
            try {
              body = await res.json();
            } catch {
              body = undefined;
            }
            if (!res.ok) {
              const b = (body ?? {}) as {error?: unknown; kind?: unknown};
              throw new McpAppError(
                typeof b.error === 'string'
                  ? b.error
                  : `The resolver answered HTTP ${res.status}.`,
                typeof b.kind === 'string' && ERROR_KINDS.has(b.kind)
                  ? (b.kind as McpAppErrorKind)
                  : 'resolve',
              );
            }
            return body;
          },
          (err: unknown) => {
            throw new McpAppError(
              `The resolver could not be reached: ${String((err as Error)?.message ?? err)}`,
              'resolve',
            );
          },
        );
    } else {
      pending = Promise.reject(
        new McpAppError('No resolver is available on this page.', 'resolve'),
      );
    }
    pending.then(
      (raw) => {
        if (generation !== c.generation) return;
        c.abort = null;
        let checked: ReturnType<typeof validateResolution>;
        try {
          checked = validateResolution(raw, this.deps.origin(), fromHost);
        } catch (err) {
          this.fail(c, generation, err);
          return;
        }
        this.load(c, generation, checked);
      },
      (err) => {
        if (generation !== c.generation) return;
        c.abort = null;
        this.fail(c, generation, err);
      },
    );
  }

  private load(
    c: EmbedController,
    generation: number,
    r: ReturnType<typeof validateResolution>,
  ): void {
    const frame = c.frame;
    if (!frame || !frame.isConnected) return;
    // Whatever the markup says: an opaque origin, and only the trusted
    // permissions. `sandbox` applies to the navigation started below.
    frame.setAttribute('sandbox', 'allow-scripts');
    if (r.allow) frame.setAttribute('allow', r.allow);
    else frame.removeAttribute('allow');
    frame.setAttribute('loading', 'lazy');
    const onLoad = () => {
      if (generation !== c.generation || c.loadListener !== onLoad) return;
      frame.removeEventListener('load', onLoad);
      c.loadListener = null;
      if (!c.initialized && c.handshakeTimer === null) {
        c.handshakeTimer = this.deps.setTimeout(() => {
          c.handshakeTimer = null;
          if (generation !== c.generation || c.initialized) return;
          this.fail(
            c,
            generation,
            new McpAppError(
              `The app did not send ui/initialize within ${MCP_APP_HANDSHAKE_TIMEOUT_MS / 1000} s.`,
              'handshake',
            ),
          );
        }, MCP_APP_HANDSHAKE_TIMEOUT_MS);
      }
    };
    c.loadListener = onLoad;
    frame.addEventListener('load', onLoad);
    // The app may speak before its `load` event (its scripts run first).
    c.loadedGeneration = generation;
    if (r.url) {
      frame.removeAttribute('srcdoc');
      frame.setAttribute('src', r.url);
    } else if (r.html) {
      frame.removeAttribute('src');
      frame.setAttribute(
        'srcdoc',
        trustedAttrValue(frame as unknown as Element, 'srcdoc', r.html),
      );
    }
    c.status = 'ready';
    this.writeState(c, {
      status: 'ready',
      format: 'html',
      error: null,
      kind: null,
    });
    c.settledOnce = true;
    this.settleSuspenseOf(c);
    try {
      this.runAction(c, 'onLoad', {format: 'html'});
    } catch (err) {
      this.deps.warn?.(`onLoad of embed ${c.spec.i} failed`, err);
    }
  }

  private fail(c: EmbedController, generation: number, err: unknown): void {
    if (generation !== c.generation) return;
    const error =
      err instanceof McpAppError
        ? err
        : new McpAppError(String((err as Error)?.message ?? err), 'resolve');
    this.unload(c, c.ready);
    c.generation++;
    c.status = 'error';
    this.writeState(c, {
      status: 'error',
      format: 'html',
      error: error.message,
      kind: error.kind,
    });
    c.settledOnce = true;
    this.settleSuspenseOf(c);
    try {
      this.runAction(c, 'onError', {error: error.message, kind: error.kind});
    } catch (actionErr) {
      this.deps.warn?.(`onError of embed ${c.spec.i} failed`, actionErr);
    }
    const frame = c.frame;
    if (!frame) return;
    // The failed app's document goes: the embed keeps its reserved box.
    frame.removeAttribute('srcdoc');
    frame.removeAttribute('allow');
    frame.setAttribute('src', 'about:blank');
    const caught = this.deps.triggerBoundary?.(frame, error, c.onReset);
    if (!caught) {
      this.deps.warn?.(
        `Embed ${c.spec.i} failed (${error.kind}): ${error.message}. Wrap it in an <ErrorBoundary> to show a fallback.`,
      );
    }
  }

  private post(c: EmbedController, message: Record<string, unknown>): void {
    const win = c.frame?.contentWindow;
    if (!win) return;
    try {
      this.deps.post(win, {jsonrpc: '2.0', ...message});
    } catch (err) {
      this.deps.warn?.('Could not post to the embed', err);
    }
  }

  private notify(c: EmbedController, method: string, params: unknown): void {
    this.post(c, {method, params});
  }

  private request(c: EmbedController, method: string, params: unknown): void {
    this.post(c, {id: `aether-${c.nextRequestId++}`, method, params});
  }

  private hostContext(c: EmbedController): Record<string, unknown> {
    const base = this.deps.hostContext();
    return {
      theme: base.theme,
      displayMode: c.spec.dm || 'inline',
      availableDisplayModes: ['inline'],
      styles: {variables: base.variables},
    };
  }

  /** Sends the input, result and host context that changed since they were last sent. */
  private sendChanges(c: EmbedController): void {
    if (c.spec.in) {
      const input = this.value(c.spec.in);
      const json = input === undefined ? undefined : stableJson(input);
      if (json !== undefined && json !== c.lastInput && input !== null) {
        c.lastInput = json;
        this.notify(c, 'ui/notifications/tool-input', {arguments: input});
      }
    }
    if (c.spec.re) {
      const result = this.value(c.spec.re);
      const json = result === undefined ? undefined : stableJson(result);
      if (json !== undefined && json !== c.lastResult && result !== null) {
        c.lastResult = json;
        this.notify(
          c,
          'ui/notifications/tool-result',
          toolResultParams(result),
        );
      }
    }
    const theme = this.deps.hostContext().theme;
    if (c.lastTheme !== undefined && theme !== c.lastTheme) {
      c.lastTheme = theme;
      const ctx = this.hostContext(c);
      this.notify(c, 'ui/notifications/host-context-changed', {
        theme: ctx.theme,
        styles: ctx.styles,
      });
    }
  }

  /**
   * Handles a `message` event. Returns true when it came from an embed's
   * frame (it is then fully consumed here, whatever it carried).
   */
  handleMessage(event: {source: unknown; data: unknown}): boolean {
    if (!event.source) return false;
    const c = this.embeds.find(
      (e) => e.frame && e.frame.contentWindow === event.source,
    );
    if (!c) return false;
    // Only the document this host loaded speaks for the embed.
    if (c.status !== 'ready' || c.loadedGeneration !== c.generation) {
      return true;
    }
    const data = event.data;
    if (!isRpc(data)) return true;
    if (typeof data.method !== 'string') return true; // A response to a host request.
    const isRequest = data.id !== undefined && data.id !== null;
    if (!isRequest) {
      this.handleNotification(c, data.method, data.params);
      return true;
    }
    const id = data.id as string | number;
    const generation = c.generation;
    const reply = (result: unknown) => {
      if (generation !== c.generation) return;
      this.post(c, {id, result});
    };
    const replyError = (code: number, message: string) => {
      if (generation !== c.generation) return;
      this.post(c, {id, error: {code, message}});
    };
    try {
      const result = this.handleRequest(c, data.method, data.params);
      reply(result);
    } catch (err) {
      if (err instanceof RpcError) {
        replyError(err.code, err.message);
      } else {
        replyError(RPC_INTERNAL_ERROR, String((err as Error)?.message ?? err));
      }
    }
    return true;
  }

  private handleNotification(
    c: EmbedController,
    method: string,
    params: unknown,
  ): void {
    if (method === 'ui/notifications/initialized') {
      if (!c.initialized || c.ready) return;
      c.ready = true;
      c.lastTheme = this.deps.hostContext().theme;
      this.sendChanges(c);
      return;
    }
    if (method === 'ui/notifications/size-changed') {
      const h = (params as {height?: unknown} | null)?.height;
      if (typeof h === 'number' && Number.isFinite(h) && h >= 0 && c.frame) {
        c.frame.style.height = `${Math.min(Math.ceil(h), MCP_APP_MAX_HEIGHT_PX)}px`;
      }
    }
  }

  private handleRequest(
    c: EmbedController,
    method: string,
    params: unknown,
  ): unknown {
    if (method === 'ui/initialize') {
      if (c.handshakeTimer !== null) {
        this.deps.clearTimeout(c.handshakeTimer);
        c.handshakeTimer = null;
      }
      c.initialized = true;
      return {
        protocolVersion: MCP_APP_PROTOCOL_VERSION,
        hostInfo: {name: 'aetherux', version: this.deps.clientVersion()},
        hostCapabilities: {openLinks: {}, serverTools: {}, logging: {}},
        hostContext: this.hostContext(c),
      };
    }
    if (method === 'ping') return {};
    if (!c.initialized) {
      throw new RpcError(RPC_INVALID_REQUEST, 'Send ui/initialize first.');
    }
    const event =
      params && typeof params === 'object' && !Array.isArray(params)
        ? (jsonCopy(params) as Record<string, unknown>)
        : null;
    switch (method) {
      case 'tools/call': {
        if (!event || typeof event.name !== 'string') {
          throw new RpcError(
            RPC_INVALID_PARAMS,
            'tools/call needs {name, arguments}.',
          );
        }
        this.runAction(c, 'onToolCall', event);
        if (!c.spec.tr) return {};
        const result = this.value(c.spec.tr, event);
        return result === undefined || result === null ? {} : result;
      }
      case 'ui/message':
        this.runAction(c, 'onMessage', event ?? {});
        return {};
      case 'ui/update-model-context':
        this.runAction(c, 'onContextUpdate', event ?? {});
        return {};
      case 'ui/open-link': {
        const url = httpUrl(event?.url, this.deps.origin());
        if (!url) {
          throw new RpcError(
            RPC_INVALID_PARAMS,
            'Only http(s) links can be opened.',
          );
        }
        if (!this.runAction(c, 'onOpenLink', {url})) this.deps.openUrl(url);
        return {};
      }
      case 'ui/request-display-mode':
        return {mode: 'inline'};
      default:
        throw new RpcError(RPC_METHOD_NOT_FOUND, `Method not found: ${method}`);
    }
  }
}

/** SEP-1865 style variables, from the page's design tokens. */
const STYLE_VARIABLES: ReadonlyArray<[string, string]> = [
  ['--color-background-primary', '--color-surface'],
  ['--color-background-secondary', '--color-surface-container'],
  ['--color-text-primary', '--color-text'],
  ['--color-text-secondary', '--color-text-muted'],
  ['--color-border-primary', '--color-border'],
  ['--color-ring-primary', '--color-focus-ring'],
  ['--color-text-danger', '--color-error'],
  ['--color-text-success', '--color-success'],
  ['--color-text-warning', '--color-warning'],
  ['--color-text-info', '--color-primary'],
  ['--font-sans', '--font-sans'],
  ['--border-radius-md', '--radius-md'],
  ['--border-radius-full', '--radius-full'],
];

/** The SEP-1865 style variables of the page's current design tokens. */
export function readStyleVariables(
  read: (cssVar: string) => string,
): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [name, token] of STYLE_VARIABLES) {
    const v = (read(token) || '').trim();
    if (v) out[name] = v;
  }
  return out;
}

// ---------------------------------------------------------------------------
// <Html> frames
// ---------------------------------------------------------------------------

export interface IframeState {
  isReady: boolean;
  pendingParams: any | null;
  lastSentParamsJson: string | null;
  lastStorageResetEpoch?: number;
  /** Whether the frame is an MCP App embed's (`data-ae-mcp-app`). */
  isMcpApp: boolean;
  /** The embed id of an MCP App frame; empty otherwise. */
  embedId: string;
}

const iframeStateMap = new WeakMap<HTMLIFrameElement, IframeState>();
let isGlobalListenerAttached = false;
const observedMutationRoots = new WeakSet<Node>();
let detectedStaticStudio = false;
let isStudioFetchShimmed = false;

function isStaticStudioHost(): boolean {
  if (detectedStaticStudio) return true;
  if (
    typeof document !== 'undefined' &&
    document.documentElement?.hasAttribute('data-ae-static-studio')
  ) {
    detectedStaticStudio = true;
    return true;
  }
  if (typeof window !== 'undefined') {
    const pathname = window.location?.pathname || '';
    if (pathname.endsWith('.html') && pathname.includes('studio')) {
      detectedStaticStudio = true;
      return true;
    }
  }
  return false;
}

function resolveStudioSimulatorSrc(rawSrc: string): string {
  if (!rawSrc || !isStaticStudioHost()) return rawSrc;
  const qIdx = rawSrc.indexOf('?');
  const hIdx = rawSrc.indexOf('#');
  let splitIdx = -1;
  if (qIdx >= 0 && hIdx >= 0) splitIdx = Math.min(qIdx, hIdx);
  else if (qIdx >= 0) splitIdx = qIdx;
  else if (hIdx >= 0) splitIdx = hIdx;

  const pathPart = splitIdx >= 0 ? rawSrc.slice(0, splitIdx) : rawSrc;
  const suffix = splitIdx >= 0 ? rawSrc.slice(splitIdx) : '';
  if (
    !pathPart.startsWith('/_aether/') ||
    pathPart.startsWith('/_aether/studio/') ||
    pathPart.startsWith('/_aether/api/') ||
    pathPart.startsWith('/_aether/scripts/') ||
    pathPart.startsWith('/_aether/styles/')
  ) {
    return rawSrc;
  }
  const stripped = pathPart
    .replace(/^\/_aether/, '')
    .replace(/\.(tsx|ts|jsx|js|kt|kts|md|html)$/, '');
  const cleanRoute = stripped === '' || stripped === '/' ? '/index' : stripped;
  return `${cleanRoute}.html${suffix}`;
}

function syncStaticSimulatorViewportParams(
  iframe: HTMLIFrameElement,
  params: Record<string, unknown> | null | undefined,
): void {
  if (
    iframe.id !== 'simulator_viewport_iframe' ||
    !params ||
    typeof params !== 'object'
  ) {
    return;
  }
  try {
    const doc = iframe.contentDocument;
    const win = iframe.contentWindow as
      | (Window & {
          __AE_HOST_BRIDGE_ACTIVE__?: boolean;
          Aether?: {
            state?: Record<string, unknown>;
            clearStorage?: () => void;
            clearSession?: () => void;
          };
        })
      | null;
    if (!doc || !doc.documentElement) return;
    // If host_bridge.js is already active in the guest, it handles aether:params itself.
    if (win?.__AE_HOST_BRIDGE_ACTIVE__) return;

    const frameState = getOrCreateIframeState(iframe);
    const rawResetEpoch = params['storageResetEpoch'];
    if (typeof rawResetEpoch === 'number' && Number.isFinite(rawResetEpoch)) {
      const prevResetEpoch = frameState.lastStorageResetEpoch;
      frameState.lastStorageResetEpoch = rawResetEpoch;
      if (prevResetEpoch !== undefined && rawResetEpoch > prevResetEpoch) {
        try {
          win?.Aether?.clearStorage?.();
          win?.Aether?.clearSession?.();
        } catch (_) {}
        try {
          win?.location?.reload();
        } catch (_) {}
        return;
      }
    }

    const htmlEl = doc.documentElement;
    const applyDelta = (
      win?.Aether as {
        applyStateDelta?: (d: Record<string, unknown>, o?: unknown) => void;
      } | undefined
    )?.applyStateDelta;
    if (params['theme']) {
      let resolvedTheme = String(params['theme']);
      if (resolvedTheme === 'system') {
        resolvedTheme = win?.matchMedia?.('(prefers-color-scheme: dark)')
          ?.matches
          ? 'dark'
          : 'light';
      }
      htmlEl.setAttribute('data-theme', resolvedTheme);
      htmlEl.style.colorScheme = resolvedTheme;
      if (typeof applyDelta === 'function') {
        applyDelta({'sys.theme': resolvedTheme}, {allowSys: true});
      } else if (win?.Aether?.state && typeof win.Aether.state === 'object') {
        win.Aether.state['sys.theme'] = resolvedTheme;
      }
    }
    if (params['platform']) {
      const plat = String(params['platform']);
      htmlEl.setAttribute('data-platform', plat);
      if (typeof applyDelta === 'function') {
        applyDelta({'sys.platform': plat}, {allowSys: true});
      } else if (win?.Aether?.state && typeof win.Aether.state === 'object') {
        win.Aether.state['sys.platform'] = plat;
      }
    }
    const scaleVal = params['fontScale'] ?? params['scale'];
    if (scaleVal !== undefined && scaleVal !== null) {
      const num = Number(scaleVal);
      if (!isNaN(num) && num > 0) {
        htmlEl.style.fontSize = `${num * 100}%`;
      }
    }
  } catch (_) {}
}

function ensureStudioStaticFetchShim(
  root: Document | HTMLElement = document,
): void {
  if (isStudioFetchShimmed || typeof window === 'undefined') return;
  const hasStudioFrames =
    isStaticStudioHost() ||
    Boolean(
      root?.querySelector?.(
        '#simulator_viewport_iframe, #studio_codemirror_iframe',
      ),
    );
  if (!hasStudioFrames) return;
  const win = window;
  if (typeof win.fetch !== 'function') return;
  isStudioFetchShimmed = true;
  const origFetch = win.fetch.bind(window);
  win.fetch = (input: RequestInfo | URL, init?: RequestInit) => {
    const urlStr =
      typeof input === 'string'
        ? input
        : input instanceof URL
          ? input.toString()
          : (input as Request)?.url || '';
    if (
      !urlStr.includes('/_aether/api/dev/') &&
      !urlStr.includes('/_aether/dev/api/')
    ) {
      return origFetch(input, init);
    }
    const method = (
      init?.method ||
      (typeof input === 'object' && 'method' in input ? input.method : 'GET') ||
      'GET'
    ).toUpperCase();

    if (isStaticStudioHost() && method !== 'GET' && method !== 'HEAD') {
      return Promise.resolve(
        new Response('{"status":"ok"}', {
          status: 200,
          headers: {'Content-Type': 'application/json'},
        }),
      );
    }

    return origFetch(input, init).then(async (res: Response) => {
      if (
        res.ok &&
        urlStr.includes('/_aether/api/dev/workspace/files') &&
        urlStr.includes('mode=browse_dir')
      ) {
        try {
          const cloned = res.clone();
          const data = await cloned.json();
          if (
            data &&
            data.static_snapshot === true &&
            data.directories &&
            typeof data.directories === 'object'
          ) {
            detectedStaticStudio = true;
            const parsedUrl = new URL(urlStr, window.location.href);
            const reqPath = (parsedUrl.searchParams.get('path') || '').replace(
              /^\/+|\/+$/g,
              '',
            );
            const dirItems = data.directories[reqPath] || [];
            return new Response(JSON.stringify(dirItems), {
              status: 200,
              headers: {'Content-Type': 'application/json'},
            });
          }
        } catch (_) {}
      }
      return res;
    });
  };
}

/**
 * Posts `message` to a frame's window. The target origin is `*`: a sandboxed
 * frame without `allow-same-origin` has an opaque origin no other value
 * matches. The plugin's one post sink (test/sink_ledger.json).
 */
function postToFrame(target: Window, message: unknown): void {
  target.postMessage(message, '*');
}

let mcpHost: McpAppHost | null = null;
let mcpWatchAttached = false;

/** The parts of the page's `window.Aether` (and plugins) the MCP App host uses. */
interface McpAppPageWindow {
  Aether?: {
    state?: Record<string, unknown>;
    version?: unknown;
    evalExpr?: (
      id: string,
      state?: unknown,
      element?: unknown,
      props?: unknown,
      event?: unknown,
    ) => unknown;
    executeAction?: (id: string, element?: unknown, event?: unknown) => unknown;
    applyStateUpdateImmediate?: (delta: Record<string, unknown>) => void;
    applyStateUpdate?: (delta: Record<string, unknown>) => void;
    host?: ((id: string, args?: Record<string, unknown>) => unknown) & {
      isRegistered?: (id: string) => boolean;
    };
    watch?: (key: string, cb: () => void) => unknown;
  };
  AetherPlugins?: {
    actions?: {
      executeAction?: (
        id: string,
        element?: unknown,
        event?: unknown,
      ) => unknown;
    };
  };
}

function pageWindow(): McpAppPageWindow & Window {
  return window as unknown as McpAppPageWindow & Window;
}

/** The page's theme, as SEP-1865 names it. */
function pageTheme(): 'light' | 'dark' {
  const win = pageWindow();
  let theme = String(
    win.Aether?.state?.[AE.KEY_SYS_THEME] ??
      document.documentElement?.getAttribute('data-theme') ??
      '',
  );
  if (theme === 'system' || !theme) {
    theme = win.matchMedia?.('(prefers-color-scheme: dark)')?.matches
      ? 'dark'
      : 'light';
  }
  return theme === 'dark' ? 'dark' : 'light';
}

/** Error-boundary resets that re-resolve failed embeds, per boundary element. */
const boundaryResetHooks = new WeakMap<Element, Set<() => void>>();

function triggerEmbedBoundary(
  frame: McpAppFrame,
  error: Error,
  onReset: () => void,
): boolean {
  const boundary = frame.closest?.(
    `[${AE.ATTR_ERROR_BOUNDARY}], [data-${AE.ATTR_ERROR_BOUNDARY}]`,
  ) as (Element & Record<string, unknown>) | null | undefined;
  const trigger = boundary?.[AE.EXPANDO_TRIGGER_ERROR];
  if (!boundary || typeof trigger !== 'function') {
    return false;
  }
  let hooks = boundaryResetHooks.get(boundary);
  if (!hooks) {
    hooks = new Set();
    boundaryResetHooks.set(boundary, hooks);
    const original = boundary[AE.EXPANDO_RESET_ERROR];
    const pending = hooks;
    boundary[AE.EXPANDO_RESET_ERROR] = (...args: unknown[]) => {
      const res =
        typeof original === 'function'
          ? original.apply(boundary, args)
          : undefined;
      const run = Array.from(pending);
      pending.clear();
      for (const hook of run) hook();
      return res;
    };
  }
  hooks.add(onReset);
  (trigger as (err: Error) => void).call(boundary, error);
  return true;
}

/** The page's MCP App host, created on first use. */
export function getMcpAppHost(): McpAppHost {
  if (mcpHost) return mcpHost;
  const win = pageWindow();
  mcpHost = new McpAppHost({
    evalExpr: (id, event) =>
      win.Aether?.evalExpr?.(
        id,
        win.Aether?.state,
        undefined,
        undefined,
        event,
      ),
    executeAction: (id, frame, event) => {
      const actions = win.AetherPlugins?.actions || win.Aether;
      return actions?.executeAction?.(id, frame, event);
    },
    setState: (delta) => {
      if (typeof win.Aether?.applyStateUpdateImmediate === 'function') {
        win.Aether.applyStateUpdateImmediate(delta);
      } else if (typeof win.Aether?.applyStateUpdate === 'function') {
        win.Aether.applyStateUpdate(delta);
      }
    },
    readResource: () => {
      const host = win.Aether?.host;
      if (
        typeof host !== 'function' ||
        !host.isRegistered?.(MCP_APP_READ_RESOURCE_FN)
      ) {
        return undefined;
      }
      return (args: Record<string, unknown>) =>
        host(MCP_APP_READ_RESOURCE_FN, args);
    },
    fetch:
      typeof win.fetch === 'function'
        ? (url, init) => win.fetch(url, init as RequestInit)
        : undefined,
    createAbort:
      typeof AbortController === 'function'
        ? () => new AbortController()
        : undefined,
    origin: () => window.location?.origin || '',
    hostContext: () => {
      const style =
        typeof getComputedStyle === 'function' && document.documentElement
          ? getComputedStyle(document.documentElement)
          : null;
      return {
        theme: pageTheme(),
        variables: readStyleVariables(
          (name) => style?.getPropertyValue(name) ?? '',
        ),
      };
    },
    openUrl: (url) => {
      window.open(url, '_blank', 'noopener,noreferrer');
    },
    post: (target, message) => postToFrame(target as Window, message),
    clientVersion: () => String(win.Aether?.version ?? ''),
    triggerBoundary: triggerEmbedBoundary,
    warn: (message, detail) => {
      console.warn('🖼️ [Aether McpApp]', message, detail ?? '');
    },
    setTimeout: (cb, ms) => window.setTimeout(cb, ms),
    clearTimeout: (handle) => window.clearTimeout(handle as number),
  });
  return mcpHost;
}

/**
 * Hands the page's embed tables to the MCP App host (each table once), and
 * keeps the host in step with state changes and page unload.
 */
export function initMcpApps(): void {
  if (typeof document === 'undefined') return;
  const tables = document.querySelectorAll(`script[${ATTR_MCP_APPS_TABLE}]`);
  if (!tables.length && !mcpHost) return;
  const host = getMcpAppHost();
  tables.forEach((table) => {
    const scope: ParentNode = table.parentElement ?? document;
    host.addTable(table, (id) => {
      if (!isValidEmbedId(id)) return null;
      const frame = scope.querySelector<HTMLIFrameElement>(
        `iframe[${ATTR_MCP_APP}="${id}"]`,
      );
      if (frame) getOrCreateIframeState(frame);
      return frame;
    });
  });
  host.prune();
  if (!mcpWatchAttached) {
    const win = pageWindow();
    if (typeof win.Aether?.watch === 'function') {
      mcpWatchAttached = true;
      win.Aether.watch('*', () => mcpHost?.sync());
    }
    window.addEventListener('pagehide', () => mcpHost?.teardownAll());
  }
}

export function getOrCreateIframeState(iframe: HTMLIFrameElement): IframeState {
  let state = iframeStateMap.get(iframe);
  if (!state) {
    const embedId = iframe.getAttribute?.(ATTR_MCP_APP) ?? '';
    state = {
      isReady: false,
      pendingParams: null,
      lastSentParamsJson: null,
      isMcpApp: isValidEmbedId(embedId),
      embedId: isValidEmbedId(embedId) ? embedId : '',
    };
    iframeStateMap.set(iframe, state);
  }
  return state;
}

/**
 * Sends a params payload to the iframe's contentWindow.
 * If the iframe is not yet ready, buffers the payload.
 */
export function sendParamsToIframe(
  iframe: HTMLIFrameElement,
  params: any,
  force = false,
): void {
  const state = getOrCreateIframeState(iframe);
  let json: string;
  try {
    json = JSON.stringify(params);
  } catch (e) {
    console.debug('🖼️ [Aether Iframe] Failed to stringify params:', e);
    return;
  }

  if (!force && state.lastSentParamsJson === json) {
    return; // De-duplicate redundant updates
  }

  if (!state.isReady) {
    console.debug(
      '🖼️ [Aether Iframe] Iframe not ready yet; buffering params:',
      params,
    );
    state.pendingParams = params;
    return;
  }

  if (iframe.contentWindow) {
    console.debug(
      '🖼️ [Aether Iframe] Posting aether:params to iframe:',
      params,
    );
    postToFrame(iframe.contentWindow, {type: AE.IPC_IFRAME_PARAMS, params});
    if (isStaticStudioHost()) {
      syncStaticSimulatorViewportParams(iframe, params);
    }
    state.lastSentParamsJson = json;
    state.pendingParams = null;
  }
}

const IMAGE_LONG_PRESS_MS = 500;
const IMAGE_LONG_PRESS_MOVE_SLOP_PX = 10;
const IMAGE_LONG_PRESS_DEDUP_MS = 600;
const attachedImageLongPressDocs = new WeakSet<Document>();
const mountedIframes = new WeakSet<HTMLIFrameElement>();

/**
 * Validates that an image `src` reported from `<Html onImageLongPress>` uses a
 * safe web, data-image, blob, or relative URL (never `javascript:`, `vbscript:`,
 * or `file:`).
 */
export function isSafeImageLongPressUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) return false;
  if (/[\x00-\x1f\x7f]/.test(trimmed)) return false;
  if (trimmed.startsWith('//')) return true;
  if (trimmed.startsWith('/') || trimmed.startsWith('./') || trimmed.startsWith('../')) {
    return true;
  }
  const schemeMatch = /^([a-zA-Z][a-zA-Z0-9+.-]*):/.exec(trimmed);
  if (!schemeMatch) return true;
  const scheme = schemeMatch[1].toLowerCase();
  if (scheme === 'http' || scheme === 'https' || scheme === 'blob') return true;
  if (scheme === 'data') {
    return /^data:image\//i.test(trimmed);
  }
  return false;
}

function findLongPressImg(target: EventTarget | null): HTMLImageElement | null {
  let cur = target as Node | null;
  while (cur) {
    if (
      cur.nodeType === 1 &&
      ((cur as Element).tagName || '').toUpperCase() === 'IMG'
    ) {
      return cur as HTMLImageElement;
    }
    cur = cur.parentNode;
  }
  return null;
}

/**
 * Attaches host-side `<img>` long-press and context-menu listeners inside a
 * same-origin `<Html>` iframe's `contentDocument` when the iframe declares
 * `ae-image-long-press`. Fails closed (no-op) for cross-origin or opaque
 * sandboxed frames where `contentDocument` is inaccessible.
 */
export function attachImageLongPressListeners(iframe: HTMLIFrameElement): void {
  if (!iframe.getAttribute(AE.ATTR_IMAGE_LONG_PRESS)) return;
  let doc: Document | null = null;
  try {
    doc = iframe.contentDocument;
  } catch (_) {
    return;
  }
  if (!doc || attachedImageLongPressDocs.has(doc)) return;
  attachedImageLongPressDocs.add(doc);

  let pressTimer: ReturnType<typeof setTimeout> | null = null;
  let startX = 0;
  let startY = 0;
  let lastTouchDispatchedAt = 0;

  const clearPressTimer = () => {
    if (pressTimer !== null) {
      clearTimeout(pressTimer);
      pressTimer = null;
    }
  };

  const dispatchForImg = (img: HTMLImageElement): boolean => {
    if (!iframe.isConnected) return false;
    try {
      if (img.ownerDocument !== iframe.contentDocument) return false;
    } catch (_) {
      return false;
    }
    const actionHash = iframe.getAttribute(AE.ATTR_IMAGE_LONG_PRESS);
    if (!actionHash) return false;
    const rawSrc = (
      img.getAttribute('src') ||
      img.currentSrc ||
      img.src ||
      ''
    ).trim();
    if (!isSafeImageLongPressUrl(rawSrc)) return false;
    const alt = img.getAttribute('alt') || '';
    const win = typeof window !== 'undefined' ? (window as any) : null;
    const actionsPlugin = win?.AetherPlugins?.actions || win?.Aether;
    if (typeof actionsPlugin?.executeAction !== 'function') return false;
    actionsPlugin.executeAction(actionHash, iframe, {src: rawSrc, alt});
    return true;
  };

  doc.addEventListener(
    'contextmenu',
    (e: Event) => {
      if (!iframe.getAttribute(AE.ATTR_IMAGE_LONG_PRESS)) return;
      const img = findLongPressImg(e.target);
      if (!img) return;
      clearPressTimer();
      const now = Date.now();
      if (now - lastTouchDispatchedAt < IMAGE_LONG_PRESS_DEDUP_MS) {
        e.preventDefault();
        return;
      }
      if (dispatchForImg(img)) {
        e.preventDefault();
      }
    },
    true,
  );

  doc.addEventListener(
    'touchstart',
    (e: Event) => {
      if (!iframe.getAttribute(AE.ATTR_IMAGE_LONG_PRESS)) return;
      const te = e as TouchEvent;
      if (!te.touches || te.touches.length !== 1) {
        clearPressTimer();
        return;
      }
      const img = findLongPressImg(e.target);
      if (!img) {
        clearPressTimer();
        return;
      }
      clearPressTimer();
      startX = te.touches[0].clientX;
      startY = te.touches[0].clientY;
      pressTimer = setTimeout(() => {
        pressTimer = null;
        if (dispatchForImg(img)) {
          lastTouchDispatchedAt = Date.now();
        }
      }, IMAGE_LONG_PRESS_MS);
    },
    {capture: true, passive: true},
  );

  doc.addEventListener(
    'touchmove',
    (e: Event) => {
      if (pressTimer === null) return;
      const te = e as TouchEvent;
      if (!te.touches || te.touches.length !== 1) {
        clearPressTimer();
        return;
      }
      const dx = te.touches[0].clientX - startX;
      const dy = te.touches[0].clientY - startY;
      if (
        dx * dx + dy * dy >
        IMAGE_LONG_PRESS_MOVE_SLOP_PX * IMAGE_LONG_PRESS_MOVE_SLOP_PX
      ) {
        clearPressTimer();
      }
    },
    {capture: true, passive: true},
  );

  doc.addEventListener('touchend', clearPressTimer, {
    capture: true,
    passive: true,
  });
  doc.addEventListener('touchcancel', clearPressTimer, {
    capture: true,
    passive: true,
  });
  try {
    doc.defaultView?.addEventListener('pagehide', clearPressTimer);
  } catch (_) {}
}

/**
 * Initializes an iframe element: sets up load listener and initial params.
 */
export function mountIframe(iframe: HTMLIFrameElement): void {
  const state = getOrCreateIframeState(iframe);
  if (mountedIframes.has(iframe)) {
    attachImageLongPressListeners(iframe);
    return;
  }
  mountedIframes.add(iframe);

  if (iframe.id === 'simulator_viewport_iframe' && isStaticStudioHost()) {
    const initialSrc = iframe.getAttribute('src') || '';
    const resolvedSrc = resolveStudioSimulatorSrc(initialSrc);
    if (resolvedSrc && resolvedSrc !== initialSrc) {
      iframe.setAttribute('src', resolvedSrc);
    }
  }

  const handleLoad = () => {
    console.debug(
      '🖼️ [Aether Iframe] Iframe loaded:',
      iframe.id || '<anonymous>',
    );
    state.isReady = true;
    attachImageLongPressListeners(iframe);

    // Send initial params from ae-params attribute if present
    const rawParams = iframe.getAttribute(AE.ATTR_PARAMS);
    if (rawParams) {
      try {
        const parsed = JSON.parse(rawParams);
        sendParamsToIframe(iframe, parsed, true);
      } catch (err) {
        console.debug(
          '🖼️ [Aether Iframe] Failed to parse initial ae-params:',
          err,
        );
      }
    } else if (state.pendingParams) {
      sendParamsToIframe(iframe, state.pendingParams, true);
    }

    if (iframe.id === 'simulator_viewport_iframe' && isStaticStudioHost()) {
      try {
        const guestWin = iframe.contentWindow as
          | (Window & {__AE_HOST_BRIDGE_ACTIVE__?: boolean})
          | null;
        if (!guestWin?.__AE_HOST_BRIDGE_ACTIVE__) {
          const guestPath = normalizeRoutePath(
            guestWin?.location?.pathname || iframe.getAttribute('src') || '',
          );
          const actionHash = iframe.getAttribute(AE.ATTR_MESSAGE);
          const hostWin =
            typeof window !== 'undefined'
              ? (window as Window & {
                  AetherPlugins?: {
                    actions?: {
                      executeAction?: (...args: unknown[]) => void;
                    };
                  };
                  Aether?: {executeAction?: (...args: unknown[]) => void};
                })
              : null;
          const actionsPlugin =
            hostWin?.AetherPlugins?.actions || hostWin?.Aether;
          if (
            actionHash &&
            typeof actionsPlugin?.executeAction === 'function'
          ) {
            actionsPlugin.executeAction(actionHash, iframe, {
              data: {type: 'AE_NAVIGATE', path: guestPath},
              origin: hostWin?.location?.origin || '',
            });
          }
        }
      } catch (_) {}
    }
  };

  iframe.addEventListener('load', handleLoad);

  try {
    if (
      iframe.contentDocument &&
      (iframe.contentDocument.readyState === 'complete' ||
        iframe.contentDocument.readyState === 'interactive')
    ) {
      Promise.resolve().then(handleLoad);
    }
  } catch (_) {}
}

/**
 * Global message listener forwarding guest messages to Aether actions.
 */
export function ensureGlobalMessageListener(): void {
  if (isGlobalListenerAttached) return;
  isGlobalListenerAttached = true;

  window.addEventListener('message', (event: MessageEvent) => {
    if (!event.source) return;

    // 0. An MCP App embed's frame speaks SEP-1865 JSON-RPC to its host only:
    // its messages never reach the generic handling below (no readiness
    // flag, no `ae-message` action).
    if (mcpHost?.handleMessage(event)) return;

    // Find the Aether iframe matching event.source
    const iframes = document.querySelectorAll<HTMLIFrameElement>('iframe');
    let targetIframe: HTMLIFrameElement | null = null;
    for (let i = 0; i < iframes.length; i++) {
      if (iframes[i].contentWindow === event.source) {
        targetIframe = iframes[i];
        break;
      }
    }

    if (!targetIframe) return; // Ignore messages from third-party or untracked frames

    const state = getOrCreateIframeState(targetIframe);
    state.isReady = true;
    const data = event.data;

    // 1. Handle guest handshake (IPC_IFRAME_READY = 'aether:ready')
    if (data && typeof data === 'object' && data.type === AE.IPC_IFRAME_READY) {
      console.debug(
        '🖼️ [Aether Iframe] Received aether:ready handshake from iframe:',
        targetIframe.id,
      );
      state.isReady = true;
      const rawParams = targetIframe.getAttribute(AE.ATTR_PARAMS);
      if (rawParams) {
        try {
          const parsed = JSON.parse(rawParams);
          sendParamsToIframe(targetIframe, parsed, true);
        } catch (_) {}
      } else if (state.pendingParams) {
        sendParamsToIframe(targetIframe, state.pendingParams, true);
      }
      return;
    }

    // 2. Handle guest event message (IPC_IFRAME_MESSAGE = 'aether:message' or raw payload)
    const actionHash = targetIframe.getAttribute(AE.ATTR_MESSAGE);
    if (actionHash) {
      const payload =
        data && typeof data === 'object' && data.type === AE.IPC_IFRAME_MESSAGE
          ? data.data
          : data;

      console.debug(
        '🖼️ [Aether Iframe] Dispatching iframe action:',
        actionHash,
        payload,
      );
      const win = window as any;
      const actionsPlugin = win.AetherPlugins?.actions || win.Aether;
      if (typeof actionsPlugin?.executeAction === 'function') {
        actionsPlugin.executeAction(actionHash, targetIframe, {
          data: payload,
          origin: event.origin,
        });
      }
    }
  });
}

const IFRAME_MOUNT_SELECTOR = `iframe[${AE.ATTR_PARAMS}], iframe[${AE.ATTR_MESSAGE}], iframe[${AE.ATTR_IMAGE_LONG_PRESS}]`;

function mountIframesInNode(node: Node): void {
  if (node.nodeType !== 1) return;
  const el = node as Element;
  if (el.tagName === 'IFRAME' && el.matches?.(IFRAME_MOUNT_SELECTOR)) {
    mountIframe(el as HTMLIFrameElement);
  }
  const nested = el.querySelectorAll?.<HTMLIFrameElement>(IFRAME_MOUNT_SELECTOR);
  nested?.forEach((iframe) => mountIframe(iframe));
}

/**
 * Attaches MutationObserver to track dynamic updates to [ae-params],
 * [ae-image-long-press], and dynamically mounted iframes (SPA / conditionals).
 */
export function ensureMutationObserver(
  root: Document | HTMLElement = document,
): void {
  if (typeof MutationObserver !== 'function') return;
  const targetNode: Node | null =
    root && root.nodeType === 9
      ? (root as Document).body || (root as Document).documentElement
      : root;
  if (!targetNode || observedMutationRoots.has(targetNode)) return;
  observedMutationRoots.add(targetNode);

  const observer = new MutationObserver((mutations) => {
    for (const m of mutations) {
      if (m.type === 'childList') {
        m.addedNodes.forEach((n) => mountIframesInNode(n));
        continue;
      }
      if (m.type === 'attributes' && m.attributeName === AE.ATTR_PARAMS) {
        const iframe = m.target as HTMLIFrameElement;
        const raw = iframe.getAttribute(AE.ATTR_PARAMS);
        if (raw) {
          try {
            const parsed = JSON.parse(raw);
            sendParamsToIframe(iframe, parsed);
          } catch (_) {}
        }
      } else if (
        m.type === 'attributes' &&
        m.attributeName === AE.ATTR_IMAGE_LONG_PRESS
      ) {
        const target = m.target as Element;
        if (target.tagName === 'IFRAME') {
          mountIframe(target as HTMLIFrameElement);
        }
      }
    }
  });

  observer.observe(targetNode, {
    attributes: true,
    childList: true,
    subtree: true,
    attributeFilter: [
      AE.ATTR_PARAMS as string,
      AE.ATTR_IMAGE_LONG_PRESS as string,
    ],
  });
}

function normalizeRoutePath(path: string): string {
  const clean = (path || '')
    .split('?')[0]
    .split('#')[0]
    .replace(/^\/_aether(?=\/|$)/, '')
    .replace(/\.(tsx|ts|jsx|js|kt|kts|md|html)$/, '');
  return clean === '' || clean === '/' ? '/index' : clean;
}

export function handleIframeSrcAttribute(el: HTMLElement, val: any): void {
  // An empty `src` is removed, as in React and the kernel's own `src` sink:
  // `src=""` makes the browser request the current document URL.
  if (val == null || val === '') {
    el.removeAttribute('src');
    return;
  }
  let strVal = typeof val === 'object' ? JSON.stringify(val) : String(val);
  // This handler owns the `src` spec for every element, so it is the one
  // place a bound frame or image source is written; the URL policy applies
  // here exactly as it does in the generic attribute sinks.
  if (!isSafeBoundUrl(el, 'src', strVal)) {
    strVal = AE.SECURITY_URL_INVALID;
  }

  if (el.tagName !== 'IFRAME') {
    // Under the app's base path, as the kernel's own `src` sink does.
    const resolveUrl =
      typeof window !== 'undefined'
        ? (window as any).Aether?.resolveBoundUrl
        : undefined;
    if (typeof resolveUrl === 'function') strVal = resolveUrl('src', strVal);
    if (el.getAttribute('src') !== strVal) {
      el.setAttribute('src', trustedAttrValue(el, 'src', strVal));
    }
    return;
  }

  const iframe = el as HTMLIFrameElement;
  if (iframe.id === 'simulator_viewport_iframe' && isStaticStudioHost()) {
    strVal = resolveStudioSimulatorSrc(strVal);
  }
  let livePath = '';
  try {
    livePath = iframe.contentWindow?.location?.pathname || '';
  } catch (_) {}

  const currentPath = livePath || iframe.getAttribute('src') || '';
  if (normalizeRoutePath(strVal) === normalizeRoutePath(currentPath)) {
    return;
  }

  if (iframe.getAttribute('src') !== strVal) {
    iframe.setAttribute('src', strVal);
  }
}

/**
 * Applies a Trusted Types-wrapped `srcdoc` attribute to an iframe element.
 */
export function handleIframeSrcdocAttribute(
  el: HTMLElement,
  val: unknown,
): void {
  if (val == null) {
    el.removeAttribute('srcdoc');
    return;
  }
  const strVal = typeof val === 'object' ? JSON.stringify(val) : String(val);
  if (el.getAttribute('srcdoc') !== strVal) {
    el.setAttribute('srcdoc', trustedAttrValue(el, 'srcdoc', strVal));
  }
  if (
    el.tagName === 'IFRAME' &&
    el.getAttribute(AE.ATTR_IMAGE_LONG_PRESS)
  ) {
    mountIframe(el as HTMLIFrameElement);
  }
}

/**
 * Plugin Initializer.
 */
export function initIframePlugin(rootOrContext: any = document): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (win?.Aether) {
    if (!win.Aether.attributeHandlers) {
      win.Aether.attributeHandlers = {};
    }
    win.Aether.attributeHandlers['src'] = handleIframeSrcAttribute;
    win.Aether.attributeHandlers['srcdoc'] = handleIframeSrcdocAttribute;
  }

  const root: Document | HTMLElement =
    rootOrContext && typeof rootOrContext.querySelectorAll === 'function'
      ? rootOrContext
      : rootOrContext?.root &&
          typeof rootOrContext.root.querySelectorAll === 'function'
        ? rootOrContext.root
        : document;

  ensureStudioStaticFetchShim(root);
  ensureGlobalMessageListener();
  ensureMutationObserver(root);
  initMcpApps();

  const iframes = root.querySelectorAll<HTMLIFrameElement>(
    `iframe[${AE.ATTR_PARAMS}], iframe[${AE.ATTR_MESSAGE}], iframe[${AE.ATTR_IMAGE_LONG_PRESS}]`,
  );
  iframes.forEach((iframe) => mountIframe(iframe));
}

export const iframePlugin = {
  name: 'iframe',
  init: initIframePlugin,
  mount: mountIframe,
  sendParams: sendParamsToIframe,
  getOrCreateIframeState,
  handleIframeSrcAttribute,
  handleIframeSrcdocAttribute,
  attachImageLongPressListeners,
};

// Global Registration
if (typeof window !== 'undefined') {
  const win = window as any;
  if (win.Aether) {
    if (!win.Aether.attributeHandlers) {
      win.Aether.attributeHandlers = {};
    }
    win.Aether.attributeHandlers['src'] = handleIframeSrcAttribute;
    win.Aether.attributeHandlers['srcdoc'] = handleIframeSrcdocAttribute;
    if (typeof win.Aether.registerPlugin === 'function') {
      win.Aether.registerPlugin('iframe', iframePlugin);
    }
  }
}
