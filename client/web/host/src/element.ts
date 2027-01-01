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

import {
  AETHER_HOST_PROTOCOL_VERSION,
  DEFAULT_HANDSHAKE_TIMEOUT_MS,
  MAX_EVENT_TYPE_BYTES,
  MAX_HOST_FN_ID_BYTES,
  MAX_HOST_RPC_ID_LEN,
  MAX_IN_FLIGHT_HOST_CALLS,
  cloneBoundedJson,
  isPlainRecord,
  sanitizeDimension,
  truncateError,
  utf8ByteLength,
  type AetherHostErrorCode,
  type AetherHostEventMap,
  type AetherHostFunction,
  type AetherHostStatus,
  type AetherHostTrust,
  type GuestToHostMessage,
  type HostToGuestMessage,
} from './protocol';

const hasOwn = Object.prototype.hasOwnProperty;

const SANDBOX_UNTRUSTED = 'allow-scripts allow-forms';
const SANDBOX_TRUSTED = 'allow-scripts allow-forms allow-same-origin';

interface TrustedTypesLike {
  createPolicy(name: string, rules: {createHTML: (s: string) => unknown}): {
    createHTML: (s: string) => unknown;
  };
}

let cachedHtmlPolicy: {createHTML: (s: string) => unknown} | null | undefined;
function toTrustedSrcdoc(html: string): string {
  if (cachedHtmlPolicy === undefined) {
    cachedHtmlPolicy = null;
    try {
      const tt = (globalThis as unknown as {trustedTypes?: TrustedTypesLike})
        .trustedTypes;
      if (tt && typeof tt.createPolicy === 'function') {
        cachedHtmlPolicy = tt.createPolicy('aether-host', {
          createHTML: (s: string) => s,
        });
      }
    } catch {
      cachedHtmlPolicy = null;
    }
  }
  return cachedHtmlPolicy ? (cachedHtmlPolicy.createHTML(html) as string) : html;
}

/**
 * Resolves and validates `serverUrl` + `route` to an `http:`/`https:` URL.
 * Rejects `javascript:`, `data:`, `blob:`, `file:`, and malformed inputs.
 */
export function resolveSurfaceUrl(
  serverUrl: string | null,
  route: string | null,
  baseHref?: string,
): {ok: true; href: string; origin: string} | {ok: false; reason: string} {
  const rawServer = (serverUrl ?? '').trim();
  const rawRoute = (route ?? '').trim();
  if (!rawServer && !rawRoute) {
    return {ok: false, reason: 'server-url or route is required'};
  }
  try {
    const base =
      rawServer ||
      baseHref ||
      (typeof document !== 'undefined' && document.baseURI) ||
      'http://localhost/';
    const baseParsed = new URL(base);
    if (baseParsed.protocol !== 'https:' && baseParsed.protocol !== 'http:') {
      return {ok: false, reason: `disallowed server-url scheme: ${baseParsed.protocol}`};
    }
    const target = rawRoute ? new URL(rawRoute, baseParsed) : baseParsed;
    if (target.protocol !== 'https:' && target.protocol !== 'http:') {
      return {ok: false, reason: `disallowed route scheme: ${target.protocol}`};
    }
    // When `server-url` is explicitly provided, do not allow `route` to jump origins.
    if (rawServer && target.origin !== baseParsed.origin) {
      return {
        ok: false,
        reason: `route origin (${target.origin}) must match server-url origin (${baseParsed.origin})`,
      };
    }
    return {ok: true, href: target.href, origin: target.origin};
  } catch (err) {
    return {ok: false, reason: err instanceof Error ? err.message : 'invalid URL'};
  }
}

const BaseHTMLElement: typeof HTMLElement =
  typeof HTMLElement !== 'undefined'
    ? HTMLElement
    : (class {} as unknown as typeof HTMLElement);

/**
 * `<aether-host>` embeds a compiled Aether surface inside an isolated `<iframe>`
 * with a per-load `MessageChannel` bridge for `data`, `hostFunctions`, events,
 * and auto-resizing.
 *
 * Supports two mutually exclusive loading modes:
 * - **URL mode:** `server-url` + `route` (or same-origin `route`).
 * - **Inline `srcdoc` mode (untrusted only):** set the JS-only `el.html` property
 *   to render ephemeral LLM-compiled HTML without a separate HTTP route.
 */
export class AetherHostElement extends BaseHTMLElement {
  static readonly observedAttributes = [
    'server-url',
    'route',
    'trust',
    'data',
    'auto-resize',
    'loading',
    'label',
    'timeout',
  ] as const;

  private shadow: ShadowRoot | null = null;
  private iframe: HTMLIFrameElement | null = null;
  private currentIframeTrust: AetherHostTrust | null = null;
  private port: MessagePort | null = null;
  private loadSeq = 0;
  private handshakeSentForSeq = 0;
  private onloadHandledForSeq = 0;
  private guestReadyHandledForSeq = 0;
  private targetOrigin = '*';
  private handshakeTimer: ReturnType<typeof setTimeout> | null = null;
  private inFlightCalls = 0;
  private connected = false;
  private _status: AetherHostStatus = 'idle';
  private _data: Record<string, unknown> = {};
  private _html: string | null = null;
  private _hostFunctions: Record<string, AetherHostFunction> = Object.create(null);

  private readonly onWindowMessage = (ev: MessageEvent): void => {
    const iframe = this.iframe;
    if (!iframe || ev.source !== iframe.contentWindow) return;
    const expectedOrigin = this.targetOrigin === '*' ? 'null' : this.targetOrigin;
    if (ev.origin !== expectedOrigin) return;
    const msg = ev.data as Partial<GuestToHostMessage> | null;
    if (
      msg &&
      msg.type === 'ae-host:guest-ready' &&
      msg.version === AETHER_HOST_PROTOCOL_VERSION &&
      this._status === 'loading' &&
      this.guestReadyHandledForSeq !== this.loadSeq
    ) {
      // Guest script initialized (either before `onload`, or asynchronously after
      // `onload` dropped the initial init). Deliver the handshake at most once
      // in response to `guest-ready` per `loadSeq`.
      this.guestReadyHandledForSeq = this.loadSeq;
      this.sendHandshake(this.loadSeq);
    }
  };

  get status(): AetherHostStatus {
    return this._status;
  }

  get serverUrl(): string | null {
    return this.getAttribute('server-url');
  }
  set serverUrl(value: string | null) {
    if (value === null) this.removeAttribute('server-url');
    else this.setAttribute('server-url', value);
  }

  get route(): string | null {
    return this.getAttribute('route');
  }
  set route(value: string | null) {
    if (value === null) this.removeAttribute('route');
    else this.setAttribute('route', value);
  }

  get trust(): AetherHostTrust {
    return this.getAttribute('trust') === 'trusted' ? 'trusted' : 'untrusted';
  }
  set trust(value: AetherHostTrust) {
    this.setAttribute('trust', value === 'trusted' ? 'trusted' : 'untrusted');
  }

  get autoResize(): boolean {
    return this.getAttribute('auto-resize') !== 'false';
  }
  set autoResize(value: boolean) {
    this.setAttribute('auto-resize', value ? 'true' : 'false');
  }

  get loading(): 'eager' | 'lazy' {
    return this.getAttribute('loading') === 'lazy' ? 'lazy' : 'eager';
  }
  set loading(value: 'eager' | 'lazy') {
    this.setAttribute('loading', value === 'lazy' ? 'lazy' : 'eager');
  }

  get label(): string {
    return this.getAttribute('label') || 'Aether surface';
  }
  set label(value: string) {
    this.setAttribute('label', value);
  }

  get timeout(): number {
    const raw = Number(this.getAttribute('timeout'));
    return Number.isFinite(raw) && raw > 0 ? raw : DEFAULT_HANDSHAKE_TIMEOUT_MS;
  }
  set timeout(value: number) {
    this.setAttribute('timeout', String(value));
  }

  get data(): Record<string, unknown> {
    return this._data;
  }
  set data(value: Record<string, unknown>) {
    if (!isPlainRecord(value)) {
      this.emitError('INVALID_DATA', 'data must be a plain object', false);
      return;
    }
    const cloned = cloneBoundedJson(value);
    if (!cloned.ok) {
      this.emitError('INVALID_DATA', `data rejected: ${cloned.reason}`, false);
      return;
    }
    this._data = cloned.value as Record<string, unknown>;
    if (this._status === 'ready' && this.port) {
      this.postToGuest({type: 'ae-host:data', data: this._data});
    }
  }

  /**
   * Inline HTML rendered via `iframe.srcdoc` (JS-only, never an HTML attribute).
   * Strictly requires `trust="untrusted"` because `srcdoc` with
   * `allow-same-origin` would inherit the host page's origin.
   */
  get html(): string | null {
    return this._html;
  }
  set html(value: string | null) {
    if (value !== null && typeof value !== 'string') {
      throw new TypeError('aether-host: html must be a string or null');
    }
    if (value !== null && this.trust === 'trusted') {
      const msg =
        'aether-host: inline html (srcdoc) cannot be used with trust="trusted" ' +
        '(srcdoc + allow-same-origin inherits the host page origin).';
      this.emitError('TRUST_CONFLICT', msg, false);
      throw new Error(msg);
    }
    this._html = value;
    if (this.connected) this.reload();
  }

  /** JS-only allowlist of host functions callable by the embedded surface. */
  get hostFunctions(): Record<string, AetherHostFunction> {
    return this._hostFunctions;
  }
  set hostFunctions(value: Record<string, AetherHostFunction>) {
    const next: Record<string, AetherHostFunction> = Object.create(null);
    if (value && typeof value === 'object') {
      for (const key of Object.keys(value)) {
        if (!hasOwn.call(value, key)) continue;
        if (utf8ByteLength(key) > MAX_HOST_FN_ID_BYTES) continue;
        const fn = value[key];
        if (typeof fn === 'function') next[key] = fn;
      }
    }
    this._hostFunctions = next;
  }

  connectedCallback(): void {
    this.connected = true;
    this.ensureShadow();
    if (typeof window !== 'undefined') {
      window.addEventListener('message', this.onWindowMessage);
    }
    const dataAttr = this.getAttribute('data');
    if (dataAttr !== null && Object.keys(this._data).length === 0) {
      this.applyDataAttribute(dataAttr);
    }
    if (this._html !== null || this.serverUrl || this.route) {
      this.reload();
    }
  }

  disconnectedCallback(): void {
    this.connected = false;
    this.teardownChannel();
    if (typeof window !== 'undefined') {
      window.removeEventListener('message', this.onWindowMessage);
    }
  }

  attributeChangedCallback(
    name: string,
    oldValue: string | null,
    newValue: string | null,
  ): void {
    if (oldValue === newValue) return;
    if (name === 'data') {
      this.applyDataAttribute(newValue);
      return;
    }
    if (name === 'label') {
      if (this.iframe) this.iframe.title = this.label;
      return;
    }
    if (name === 'loading') {
      if (this.iframe) this.iframe.loading = this.loading;
      return;
    }
    if (name === 'auto-resize' || name === 'timeout') {
      return;
    }
    if (name === 'trust') {
      if (this.trust === 'trusted' && this._html !== null) {
        this._html = null;
        this.emitError(
          'TRUST_CONFLICT',
          'Cleared inline html because trust was switched to "trusted".',
          false,
        );
      }
      if (this.connected) this.reload();
      return;
    }
    if ((name === 'server-url' || name === 'route') && this.connected) {
      if (this._html === null) this.reload();
    }
  }

  /** Reloads the embedded surface with a fresh `MessageChannel`. */
  reload(): void {
    if (!this.connected) return;
    this.ensureShadow();
    this.teardownChannel();
    const seq = ++this.loadSeq;
    this.handshakeSentForSeq = 0;
    this.onloadHandledForSeq = 0;
    this.guestReadyHandledForSeq = 0;
    this.inFlightCalls = 0;

    if (this._html !== null) {
      if (this.trust === 'trusted') {
        this.setStatus('error');
        this.emitError(
          'TRUST_CONFLICT',
          'Inline html (srcdoc) is forbidden when trust="trusted".',
          false,
        );
        return;
      }
      const iframe = this.ensureIframe('untrusted');
      this.targetOrigin = '*';
      this.setStatus('loading');
      iframe.onload = () => this.handleIframeLoad(seq);
      iframe.removeAttribute('src');
      iframe.srcdoc = toTrustedSrcdoc(this._html);
      this.startHandshakeTimer(seq);
      return;
    }

    if (!this.serverUrl && !this.route) {
      this.setStatus('idle');
      return;
    }

    const resolved = resolveSurfaceUrl(this.serverUrl, this.route);
    if (!resolved.ok) {
      this.setStatus('error');
      this.emitError('INVALID_URL', resolved.reason, false);
      return;
    }

    const trust = this.trust;
    const iframe = this.ensureIframe(trust);
    this.targetOrigin = trust === 'trusted' ? resolved.origin : '*';
    this.setStatus('loading');
    iframe.onload = () => {
      if (this.loadSeq === seq) this.sendHandshake(seq);
    };
    iframe.removeAttribute('srcdoc');
    iframe.src = resolved.href;
    this.startHandshakeTimer(seq);
  }

  /** Sends a host event into the embedded surface (`Aether.onHostEvent`). */
  emitHostEvent(type: string, payload?: unknown): void {
    if (typeof type !== 'string' || !type || utf8ByteLength(type) > MAX_EVENT_TYPE_BYTES) {
      return;
    }
    if (!this.port || this._status !== 'ready') return;
    const cloned = cloneBoundedJson(payload === undefined ? null : payload);
    if (!cloned.ok) return;
    this.postToGuest({
      type: 'ae-host:host-event',
      eventType: type,
      payload: cloned.value,
    });
  }

  private ensureShadow(): void {
    if (this.shadow || typeof this.attachShadow !== 'function') return;
    const shadow = this.attachShadow({mode: 'open'});
    const style = document.createElement('style');
    style.textContent =
      ':host{display:block;width:100%}' +
      'iframe{display:block;width:100%;height:100%;border:0;min-height:1px}';
    shadow.appendChild(style);
    this.shadow = shadow;
  }

  private ensureIframe(trust: AetherHostTrust): HTMLIFrameElement {
    if (this.iframe && this.currentIframeTrust === trust) {
      return this.iframe;
    }
    if (this.iframe && this.iframe.parentNode) {
      this.iframe.onload = null;
      this.iframe.parentNode.removeChild(this.iframe);
    }
    const iframe = document.createElement('iframe');
    iframe.setAttribute(
      'sandbox',
      trust === 'trusted' ? SANDBOX_TRUSTED : SANDBOX_UNTRUSTED,
    );
    iframe.title = this.label;
    iframe.loading = this.loading;
    this.shadow?.appendChild(iframe);
    this.iframe = iframe;
    this.currentIframeTrust = trust;
    return iframe;
  }

  private handleIframeLoad(seq: number): void {
    if (this.loadSeq !== seq) return;
    if (this.onloadHandledForSeq === seq) {
      // A second `load` without `reload()` means the iframe self-navigated.
      // Revoke the channel and refuse to re-send `data` or `hostFunctions`.
      this.guestReadyHandledForSeq = seq;
      this.handshakeSentForSeq = seq;
      this.teardownChannel();
      return;
    }
    this.onloadHandledForSeq = seq;
    // If an early `ae-host:guest-ready` already delivered the handshake (or
    // completed it), do not close the active port or send a duplicate init.
    if (this.handshakeSentForSeq !== seq && this._status === 'loading') {
      this.sendHandshake(seq);
    }
  }

  private sendHandshake(seq: number): void {
    if (this.loadSeq !== seq || !this.iframe?.contentWindow) return;
    this.closePort();
    const channel = new MessageChannel();
    const port = channel.port1;
    this.port = port;
    this.handshakeSentForSeq = seq;
    port.onmessage = (ev: MessageEvent) => {
      if (this.loadSeq !== seq || this.port !== port) return;
      this.handleGuestMessage(ev.data, seq, port);
    };
    if (typeof port.start === 'function') port.start();
    const init: HostToGuestMessage = {
      type: 'ae-host:init',
      version: AETHER_HOST_PROTOCOL_VERSION,
      data: this._data,
      trust: this._html !== null ? 'untrusted' : this.trust,
    };
    try {
      this.iframe.contentWindow.postMessage(init, this.targetOrigin, [channel.port2]);
    } catch (err) {
      this.closePort();
      this.setStatus('error');
      this.emitError(
        'PROTOCOL_ERROR',
        err instanceof Error ? err.message : 'failed to post init handshake',
        true,
      );
    }
  }

  private handleGuestMessage(raw: unknown, seq: number, port: MessagePort): void {
    if (!raw || typeof raw !== 'object') return;
    const msg = raw as Partial<GuestToHostMessage>;
    switch (msg.type) {
      case 'ae-host:ready': {
        this.clearHandshakeTimer();
        const width = sanitizeDimension(msg.width);
        const height = sanitizeDimension(msg.height);
        this.applyAutoResize(height);
        this.setStatus('ready');
        this.fire('aether-ready', {
          route: this._html !== null ? 'inline' : this.route ?? '',
          width,
          height,
        });
        break;
      }
      case 'ae-host:resize': {
        const width = sanitizeDimension(msg.width);
        const height = sanitizeDimension(msg.height);
        this.applyAutoResize(height);
        this.fire('aether-resize', {width, height});
        break;
      }
      case 'ae-host:complete': {
        const cloned = cloneBoundedJson(msg.result);
        this.fire('aether-complete', {result: cloned.ok ? cloned.value : null});
        break;
      }
      case 'ae-host:event': {
        if (
          typeof msg.eventType !== 'string' ||
          !msg.eventType ||
          utf8ByteLength(msg.eventType) > MAX_EVENT_TYPE_BYTES
        ) {
          return;
        }
        const cloned = cloneBoundedJson(msg.payload);
        if (!cloned.ok) return;
        this.fire('aether-event', {type: msg.eventType, payload: cloned.value});
        break;
      }
      case 'ae-host:error': {
        this.clearHandshakeTimer();
        this.setStatus('error');
        this.emitError(
          'GUEST_ERROR',
          truncateError(typeof msg.message === 'string' ? msg.message : 'guest error'),
          true,
        );
        break;
      }
      case 'ae-host:host-call': {
        void this.handleHostCall(msg.id, msg.fn, msg.args, seq, port);
        break;
      }
      default:
        break;
    }
  }

  private async handleHostCall(
    id: unknown,
    fnName: unknown,
    args: unknown,
    seq: number,
    port: MessagePort,
  ): Promise<void> {
    if (typeof id !== 'string' || !id || id.length > MAX_HOST_RPC_ID_LEN) return;
    const reply = (payload: HostToGuestMessage) => {
      if (this.loadSeq !== seq || this.port !== port) return;
      try {
        port.postMessage(payload);
      } catch {
        // Port closed.
      }
    };
    if (
      typeof fnName !== 'string' ||
      !fnName ||
      utf8ByteLength(fnName) > MAX_HOST_FN_ID_BYTES
    ) {
      reply({type: 'ae-host:host-result', id, ok: false, error: 'invalid function id'});
      return;
    }
    if (this.inFlightCalls >= MAX_IN_FLIGHT_HOST_CALLS) {
      reply({type: 'ae-host:host-result', id, ok: false, error: 'too many concurrent host calls'});
      return;
    }
    if (!hasOwn.call(this._hostFunctions, fnName)) {
      reply({
        type: 'ae-host:host-result',
        id,
        ok: false,
        error: `host function "${fnName}" is not registered`,
      });
      return;
    }
    const clonedArgs = cloneBoundedJson(args === undefined ? null : args);
    if (!clonedArgs.ok) {
      reply({
        type: 'ae-host:host-result',
        id,
        ok: false,
        error: `invalid arguments: ${clonedArgs.reason}`,
      });
      return;
    }
    this.inFlightCalls++;
    try {
      const fn = this._hostFunctions[fnName];
      const result = await fn(clonedArgs.value, {
        route: this._html !== null ? 'inline' : this.route ?? '',
        trust: this._html !== null ? 'untrusted' : this.trust,
      });
      const clonedRes = cloneBoundedJson(result === undefined ? null : result);
      if (!clonedRes.ok) {
        reply({
          type: 'ae-host:host-result',
          id,
          ok: false,
          error: `invalid return value: ${clonedRes.reason}`,
        });
        return;
      }
      reply({type: 'ae-host:host-result', id, ok: true, value: clonedRes.value});
    } catch (err) {
      reply({
        type: 'ae-host:host-result',
        id,
        ok: false,
        error: truncateError(err instanceof Error ? err.message : String(err)),
      });
    } finally {
      this.inFlightCalls = Math.max(0, this.inFlightCalls - 1);
    }
  }

  private applyDataAttribute(raw: string | null): void {
    if (raw === null || raw.trim() === '') {
      this.data = {};
      return;
    }
    try {
      const parsed: unknown = JSON.parse(raw);
      if (!isPlainRecord(parsed)) {
        this.emitError('INVALID_DATA', 'data attribute must be a JSON object', false);
        return;
      }
      this.data = parsed;
    } catch (err) {
      this.emitError(
        'INVALID_DATA',
        `invalid JSON in data attribute: ${err instanceof Error ? err.message : String(err)}`,
        false,
      );
    }
  }

  private applyAutoResize(height: number): void {
    if (this.autoResize && height > 0 && this.iframe) {
      this.iframe.style.height = `${height}px`;
    }
  }

  private startHandshakeTimer(seq: number): void {
    this.clearHandshakeTimer();
    this.handshakeTimer = setTimeout(() => {
      if (this.loadSeq !== seq || this._status !== 'loading') return;
      this.closePort();
      this.setStatus('error');
      this.emitError(
        'TIMEOUT',
        `Guest surface did not complete handshake within ${this.timeout} ms.`,
        true,
      );
    }, this.timeout);
  }

  private clearHandshakeTimer(): void {
    if (this.handshakeTimer !== null) {
      clearTimeout(this.handshakeTimer);
      this.handshakeTimer = null;
    }
  }

  private closePort(): void {
    if (!this.port) return;
    try {
      this.port.onmessage = null;
      this.port.close();
    } catch {
      // ignore
    }
    this.port = null;
  }

  private teardownChannel(): void {
    this.clearHandshakeTimer();
    this.closePort();
    if (this.iframe) this.iframe.onload = null;
  }

  private postToGuest(msg: HostToGuestMessage): void {
    if (!this.port) return;
    try {
      this.port.postMessage(msg);
    } catch {
      // ignore
    }
  }

  private setStatus(status: AetherHostStatus): void {
    this._status = status;
  }

  private emitError(
    code: AetherHostErrorCode,
    message: string,
    retryable: boolean,
  ): void {
    this.fire('aether-error', {code, message, retryable});
  }

  private fire<K extends keyof AetherHostEventMap>(
    type: K,
    detail: AetherHostEventMap[K]['detail'],
  ): void {
    this.dispatchEvent(new CustomEvent(type, {detail, bubbles: true, composed: true}));
  }

  addEventListener<K extends keyof AetherHostEventMap>(
    type: K,
    listener: (this: AetherHostElement, ev: AetherHostEventMap[K]) => void,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void {
    super.addEventListener(type, listener, options);
  }

  removeEventListener<K extends keyof AetherHostEventMap>(
    type: K,
    listener: (this: AetherHostElement, ev: AetherHostEventMap[K]) => void,
    options?: boolean | EventListenerOptions,
  ): void;
  removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | EventListenerOptions,
  ): void;
  removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | EventListenerOptions,
  ): void {
    super.removeEventListener(type, listener, options);
  }
}

/** Registers `<aether-host>` (or `tagName`) in `customElements` if not yet defined. */
export function defineAetherHost(tagName = 'aether-host'): void {
  if (typeof customElements === 'undefined') return;
  if (!customElements.get(tagName)) {
    customElements.define(tagName, AetherHostElement);
  }
}

export interface AetherHostJSXAttributes {
  'server-url'?: string;
  route?: string;
  trust?: AetherHostTrust;
  data?: string | Record<string, unknown>;
  'auto-resize'?: boolean | 'true' | 'false' | '';
  loading?: 'eager' | 'lazy';
  label?: string;
  timeout?: number | string;
  id?: string;
  class?: string;
  className?: string;
  style?: unknown;
  [key: string]: unknown;
}

declare global {
  interface HTMLElementTagNameMap {
    'aether-host': AetherHostElement;
  }
  namespace JSX {
    interface IntrinsicElements {
      'aether-host': AetherHostJSXAttributes;
    }
  }
}
