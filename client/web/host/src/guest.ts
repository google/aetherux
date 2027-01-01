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
  cloneBoundedJson,
  isPlainRecord,
  type AetherHostTrust,
  type GuestToHostMessage,
  type HostToGuestMessage,
} from './protocol';

export interface AetherHostGuestBridge {
  readonly trust: AetherHostTrust;
  getData(): Record<string, unknown>;
  invoke(fn: string, args?: unknown): Promise<unknown>;
  complete(result?: unknown): void;
  emit(eventType: string, payload?: unknown): void;
  error(message: string, code?: string): void;
  onData(cb: (data: Record<string, unknown>) => void): () => void;
  onEvent(cb: (type: string, payload: unknown) => void): () => void;
  dispose(): void;
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (err: Error) => void;
}

interface AetherGlobalLike {
  emitHostEvent?: (type: string, payload?: unknown) => void;
}

function measureDocument(): {width: number; height: number} {
  if (typeof document === 'undefined' || !document.documentElement) {
    return {width: 0, height: 0};
  }
  const el = document.documentElement;
  return {
    width: Math.ceil(el.scrollWidth || el.clientWidth || 0),
    height: Math.ceil(el.scrollHeight || el.clientHeight || 0),
  };
}

let activeBridge: AetherHostGuestBridge | null = null;

/**
 * Installs the guest-side bridge inside a framed Aether surface hosted by
 * `<aether-host>`. Safe no-op when not running inside an `<iframe>` or when
 * already installed.
 */
export function installAetherHostGuest(): AetherHostGuestBridge | null {
  if (typeof window === 'undefined' || !window.parent || window.parent === window) {
    return null;
  }
  if (activeBridge) return activeBridge;

  let port: MessagePort | null = null;
  let trust: AetherHostTrust = 'untrusted';
  let data: Record<string, unknown> = {};
  let nextId = 1;
  let resizeRaf = 0;
  let observer: ResizeObserver | null = null;
  let disposed = false;

  const pending = new Map<string, PendingCall>();
  const dataListeners = new Set<(d: Record<string, unknown>) => void>();
  const eventListeners = new Set<(type: string, payload: unknown) => void>();

  const send = (msg: GuestToHostMessage): void => {
    if (!port || disposed) return;
    try {
      port.postMessage(msg);
    } catch {
      // ignore
    }
  };

  const scheduleResize = (): void => {
    if (!port || disposed || resizeRaf) return;
    const raf =
      typeof requestAnimationFrame === 'function'
        ? requestAnimationFrame
        : (cb: () => void) => setTimeout(cb, 16) as unknown as number;
    resizeRaf = raf(() => {
      resizeRaf = 0;
      const {width, height} = measureDocument();
      send({type: 'ae-host:resize', width, height});
    });
  };

  const handlePortMessage = (ev: MessageEvent): void => {
    if (disposed || !ev.data || typeof ev.data !== 'object') return;
    const msg = ev.data as Partial<HostToGuestMessage>;
    if (msg.type === 'ae-host:data' && isPlainRecord(msg.data)) {
      const cloned = cloneBoundedJson(msg.data);
      if (!cloned.ok || !isPlainRecord(cloned.value)) return;
      data = cloned.value;
      for (const cb of dataListeners) cb(data);
      window.dispatchEvent(new CustomEvent('aether-host-data', {detail: data}));
      return;
    }
    if (msg.type === 'ae-host:host-event' && typeof msg.eventType === 'string') {
      const cloned = cloneBoundedJson(msg.payload);
      const payload = cloned.ok ? cloned.value : null;
      for (const cb of eventListeners) cb(msg.eventType, payload);
      const aether = (window as unknown as {Aether?: AetherGlobalLike}).Aether;
      if (aether && typeof aether.emitHostEvent === 'function') {
        try {
          aether.emitHostEvent(msg.eventType, payload);
        } catch {
          // ignore
        }
      }
      window.dispatchEvent(
        new CustomEvent('aether-host-event', {
          detail: {type: msg.eventType, payload},
        }),
      );
      return;
    }
    if (msg.type === 'ae-host:host-result' && typeof msg.id === 'string') {
      const entry = pending.get(msg.id);
      if (!entry) return;
      pending.delete(msg.id);
      if (msg.ok === true) entry.resolve(msg.value);
      else {
        const errText =
          'error' in msg && typeof msg.error === 'string' ? msg.error : 'host call failed';
        entry.reject(new Error(errText));
      }
    }
  };

  const onWindowMessage = (ev: MessageEvent): void => {
    if (disposed || ev.source !== window.parent) return;
    const msg = ev.data as Partial<HostToGuestMessage> | null;
    if (
      !msg ||
      msg.type !== 'ae-host:init' ||
      msg.version !== AETHER_HOST_PROTOCOL_VERSION ||
      !ev.ports ||
      !ev.ports[0]
    ) {
      return;
    }
    if (port) {
      try {
        port.onmessage = null;
        port.close();
      } catch {
        // ignore
      }
    }
    port = ev.ports[0];
    trust = msg.trust === 'trusted' ? 'trusted' : 'untrusted';
    if (isPlainRecord(msg.data)) {
      const cloned = cloneBoundedJson(msg.data);
      if (cloned.ok && isPlainRecord(cloned.value)) data = cloned.value;
    }
    port.onmessage = handlePortMessage;
    if (typeof port.start === 'function') port.start();

    if (typeof ResizeObserver !== 'undefined' && document.documentElement) {
      observer?.disconnect();
      observer = new ResizeObserver(scheduleResize);
      observer.observe(document.documentElement);
    }

    const {width, height} = measureDocument();
    send({type: 'ae-host:ready', width, height});
    for (const cb of dataListeners) cb(data);
    window.dispatchEvent(new CustomEvent('aether-host-data', {detail: data}));
  };

  const bridge: AetherHostGuestBridge = {
    get trust() {
      return trust;
    },
    getData() {
      return data;
    },
    invoke(fn: string, args?: unknown): Promise<unknown> {
      if (!port || disposed) {
        return Promise.reject(new Error('aether-host guest bridge is not connected'));
      }
      const id = `c${nextId++}`;
      return new Promise((resolve, reject) => {
        pending.set(id, {resolve, reject});
        send({type: 'ae-host:host-call', id, fn, args});
      });
    },
    complete(result?: unknown): void {
      send({type: 'ae-host:complete', result});
    },
    emit(eventType: string, payload?: unknown): void {
      send({type: 'ae-host:event', eventType, payload});
    },
    error(message: string, code?: string): void {
      send({type: 'ae-host:error', message, code});
    },
    onData(cb) {
      dataListeners.add(cb);
      return () => dataListeners.delete(cb);
    },
    onEvent(cb) {
      eventListeners.add(cb);
      return () => eventListeners.delete(cb);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      observer?.disconnect();
      observer = null;
      if (port) {
        try {
          port.onmessage = null;
          port.close();
        } catch {
          // ignore
        }
        port = null;
      }
      for (const entry of pending.values()) {
        entry.reject(new Error('aether-host guest bridge disposed'));
      }
      pending.clear();
      window.removeEventListener('message', onWindowMessage);
      activeBridge = null;
    },
  };

  activeBridge = bridge;
  (window as unknown as {AetherHostBridge?: AetherHostGuestBridge}).AetherHostBridge =
    bridge;
  window.addEventListener('message', onWindowMessage);

  // Notify parent in case its iframe `load` event already fired before this script ran.
  try {
    window.parent.postMessage(
      {type: 'ae-host:guest-ready', version: AETHER_HOST_PROTOCOL_VERSION},
      '*',
    );
  } catch {
    // ignore
  }
  return bridge;
}
