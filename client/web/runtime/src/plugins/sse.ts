import {appAssetUrl} from '../app_base';
import {
  appLocationOrigin,
  attachment,
  AUTH_COOKIE,
  AUTH_NONE,
  currentPolicy,
  sendWithCredentials,
} from '../auth';
import {AE, gateStateKey, StateWriteSource} from '../constants';
import {effectiveOrigin, isRpcAllowed, isRuntimeRouteTrusted} from './common';

declare const IS_DEV: boolean;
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

// client/web/runtime/src/plugins/sse.ts
// Real-Time Server-Sent Events (SSE) Push and Declarative Channel Subscription Plugin for Aether Web

export interface SseSubscriptionOptions {
  endpoint?: string;
  reconnect?: boolean;
  onEvent?: (event: {event: string; data: string}) => void;
  onClose?: () => void;
  onStateDelta?: (delta: any) => void;
  onLayoutResponse?: (response: any) => void;
  onConnecting?: () => void;
  onError?: (error: any) => void;
  onConnected?: (info: any) => void;
}

export interface ActiveSubscription {
  channels: string[];
  eventSource: Pick<EventSource, 'close'>;
  endpoint: string;
  rawEndpoint?: string;
  listeners: Set<SseSubscriptionOptions>;
  status: 'active' | 'connecting' | 'offline';
  stopFallback?: () => void;
  cancelPendingOps?: () => void;
}

const activeSubscriptions = new Map<string, ActiveSubscription>();
let explicitSubSeq = 0;

function getSseClientId(): string {
  try {
    let id = sessionStorage.getItem('session.aether_client_id');
    if (!id) {
      id =
        'web_' +
        Math.random().toString(36).substring(2, 9) +
        Date.now().toString(36);
      sessionStorage.setItem('session.aether_client_id', id);
    }
    return id;
  } catch (_) {
    return 'web_' + Date.now().toString(36);
  }
}

function resolveStateValueForChannel(key: string): string | null {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const state = win?.Aether?.state;
  if (state && typeof state === 'object') {
    if (key in state && state[key] !== undefined && state[key] !== null) {
      const val = String(state[key]);
      if (val.length > 0) return val;
    }
    if (key.includes('.')) {
      let cur: any = state;
      for (const part of key.split('.')) {
        if (cur && typeof cur === 'object' && part in cur) {
          cur = cur[part];
        } else {
          cur = undefined;
          break;
        }
      }
      if (cur !== undefined && cur !== null) {
        const val = String(cur);
        if (val.length > 0) return val;
      }
    }
  }
  try {
    if (key.startsWith('session.')) {
      const stored =
        sessionStorage.getItem(key) ?? sessionStorage.getItem(key.slice(8));
      if (stored) return stored;
    } else if (key.startsWith('storage.')) {
      const stored =
        localStorage.getItem(key) ?? localStorage.getItem(key.slice(8));
      if (stored) return stored;
    }
  } catch (_) {}
  return null;
}

export function interpolateChannelName(raw: string): string {
  if (!raw.includes('${')) return raw;
  return raw.replace(/\$\{([^}]+)\}/g, (match, expr) => {
    const resolved = resolveStateValueForChannel(String(expr).trim());
    return resolved !== null ? resolved : match;
  });
}

const MAX_EXPLICIT_SSE_EVENT_BYTES = 1 << 20;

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

function subscribeExplicitEndpoint(
  rawEndpoint: string,
  options: SseSubscriptionOptions,
): () => void {
  const win = window as any;
  const isTrusted = isRuntimeRouteTrusted(win);
  const authTrusted = isTrusted && !isMcpGuestWindow(win);
  const allow = win?.Aether?.allowedRpc ?? win?.[AE.ID_SYSTEM]?.allowed_rpc;
  const safeError = (err: unknown) => {
    try {
      options.onError?.(err);
    } catch (_) {}
  };
  const cancelBody = (res: Response) => {
    try {
      Promise.resolve(res.body?.cancel?.()).catch(() => {});
    } catch (_) {}
  };
  let url: URL;
  try {
    url = new URL(
      appAssetUrl(rawEndpoint),
      effectiveOrigin() || window.location.href,
    );
  } catch (_) {
    safeError(new Error('Invalid SSE endpoint URL'));
    return () => {};
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    const err = new Error('SecurityError: Only http(s) URLs may be subscribed to');
    err.name = 'SecurityError';
    safeError(err);
    return () => {};
  }
  if (!isTrusted && !isRpcAllowed(url.toString(), allow)) {
    const err = new Error(
      `SecurityError: SSE subscription to '${url.toString()}' is blocked by RPC allowlist`,
    );
    err.name = 'SecurityError';
    safeError(err);
    return () => {};
  }
  if (typeof window.fetch !== 'function') {
    return () => {};
  }

  const autoReconnect = options.reconnect !== false;
  const subKey = `endpoint:${url.toString()}#${++explicitSubSeq}`;
  let closed = false;
  let controller: AbortController | null = null;
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  let lastEventId = '';
  let retryBaseMs = 1000;
  let attempt = 0;

  const stop = (notifyClose: boolean) => {
    if (closed) return;
    closed = true;
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    try {
      controller?.abort();
    } catch (_) {}
    controller = null;
    activeSubscriptions.delete(subKey);
    if (notifyClose) {
      try {
        options.onClose?.();
      } catch (_) {}
    }
  };

  const subscription: ActiveSubscription = {
    channels: [],
    eventSource: {close: () => stop(false)},
    endpoint: url.toString(),
    rawEndpoint,
    listeners: new Set([options]),
    status: 'connecting',
  };
  activeSubscriptions.set(subKey, subscription);

  const scheduleOrClose = () => {
    if (closed) return;
    if (!autoReconnect) {
      stop(true);
      return;
    }
    subscription.status = 'connecting';
    const delay = Math.min(30_000, retryBaseMs * (1 << Math.min(attempt++, 5)));
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      void pump();
    }, delay);
  };

  const pump = async () => {
    if (closed) return;
    controller = typeof AbortController === 'function' ? new AbortController() : null;
    const headers: Record<string, string> = {Accept: 'text/event-stream'};
    if (lastEventId) headers['Last-Event-ID'] = lastEventId;
    try {
      const fetchInit: RequestInit = {
        method: 'GET',
        headers,
        cache: 'no-store',
        credentials: isTrusted ? 'same-origin' : 'omit',
        ...(isTrusted ? {} : {redirect: 'error' as RequestRedirect}),
        ...(controller ? {signal: controller.signal} : {}),
      };
      const res = await sendWithCredentials(
        (i, r) => window.fetch(i, r),
        url.toString(),
        fetchInit,
        {kind: 'resource', trusted: authTrusted},
      );
      if (closed) return;
      if (url.protocol === 'https:' && res.url && !/^https:/i.test(res.url)) {
        cancelBody(res);
        const err = new Error('SecurityError: Redirect from https to http is not allowed');
        err.name = 'SecurityError';
        safeError(err);
        stop(true);
        return;
      }
      if (!isTrusted && res.url && !isRpcAllowed(res.url, allow)) {
        cancelBody(res);
        const err = new Error(
          `SecurityError: SSE redirect to '${res.url}' is blocked by RPC allowlist`,
        );
        err.name = 'SecurityError';
        safeError(err);
        stop(true);
        return;
      }
      if (!res.ok) {
        cancelBody(res);
        subscription.status = 'offline';
        safeError(new Error(`SSE subscribe failed with HTTP ${res.status}`));
        if (res.status === 400 || res.status === 401 || res.status === 403 || res.status === 404) {
          stop(true);
          return;
        }
        scheduleOrClose();
        return;
      }
      const ct = res.headers?.get?.('content-type');
      if (ct && !ct.toLowerCase().startsWith('text/event-stream')) {
        cancelBody(res);
        subscription.status = 'offline';
        safeError(new Error(`SSE subscribe rejected: Content-Type ${ct}`));
        scheduleOrClose();
        return;
      }
      attempt = 0;
      subscription.status = 'active';
      try {
        options.onConnected?.({transport: 'sse'});
      } catch (_) {}
      if (closed) return;

      let buf = '';
      let sawFirst = false;
      let evName = 'message';
      let dataLines: string[] = [];
      let dataBytes = 0;
      let hasData = false;
      let dropEvent = false;
      let discardingLine = false;
      const dispatch = () => {
        if (hasData && !dropEvent && !closed) {
          const ev = {event: evName || 'message', data: dataLines.join('\n')};
          try {
            options.onEvent?.(ev);
          } catch (_) {}
        }
        evName = 'message';
        dataLines = [];
        dataBytes = 0;
        hasData = false;
        dropEvent = false;
      };
      const feedLine = (line: string) => {
        if (!line) {
          dispatch();
          return;
        }
        if (line[0] === ':') return;
        const idx = line.indexOf(':');
        const field = idx < 0 ? line : line.slice(0, idx);
        let val = idx < 0 ? '' : line.slice(idx + 1);
        if (val[0] === ' ') val = val.slice(1);
        if (field === 'event') evName = val || 'message';
        else if (field === 'data') {
          hasData = true;
          dataBytes += val.length + 1;
          if (dataBytes > MAX_EXPLICIT_SSE_EVENT_BYTES) {
            dropEvent = true;
            dataLines = [];
          } else if (!dropEvent) {
            dataLines.push(val);
          }
        } else if (field === 'id' && !val.includes('\0')) lastEventId = val;
        else if (field === 'retry' && /^\d+$/.test(val)) {
          retryBaseMs = Math.max(100, Number(val));
        }
      };
      const feedText = (chunk: string) => {
        if (!sawFirst && chunk) {
          sawFirst = true;
          if (chunk.charCodeAt(0) === 0xfeff) chunk = chunk.slice(1);
        }
        buf += chunk;
        let start = 0;
        for (let i = 0; i < buf.length; i++) {
          const ch = buf.charCodeAt(i);
          if (ch === 10 || ch === 13) {
            if (ch === 13 && i + 1 === buf.length) break;
            if (discardingLine) {
              discardingLine = false;
            } else {
              feedLine(buf.slice(start, i));
            }
            if (ch === 13 && buf.charCodeAt(i + 1) === 10) i++;
            start = i + 1;
            if (closed) return;
          }
        }
        buf = buf.slice(start);
        if (buf.length > MAX_EXPLICIT_SSE_EVENT_BYTES) {
          buf = '';
          discardingLine = true;
          dropEvent = true;
        }
      };
      if (res.body && typeof res.body.getReader === 'function') {
        const reader = res.body.getReader();
        const dec = typeof TextDecoder !== 'undefined' ? new TextDecoder() : null;
        while (!closed) {
          const {done, value} = await reader.read();
          if (done) break;
          if (value) {
            feedText(dec ? dec.decode(value, {stream: true}) : String(value));
          }
        }
        if (dec && !closed) feedText(dec.decode());
        if (buf.endsWith('\r') && !closed) {
          if (discardingLine) discardingLine = false;
          else feedLine(buf.slice(0, -1));
        }
      } else {
        feedText(await res.text());
        if (buf.endsWith('\r') && !closed) {
          if (discardingLine) discardingLine = false;
          else feedLine(buf.slice(0, -1));
        }
      }
      scheduleOrClose();
    } catch (err) {
      if (closed) return;
      subscription.status = 'offline';
      safeError(err);
      scheduleOrClose();
    }
  };
  void pump();
  return () => stop(false);
}

/**
 * Subscribes to real-time server push events across one or more channels, or
 * to an explicit SSE endpoint verbatim when `channels` is empty/omitted.
 * Returns an unsubscribe callback.
 */
export function subscribe(
  channels:
    | string
    | string[]
    | null
    | undefined
    | SseSubscriptionOptions,
  options: SseSubscriptionOptions = {},
): () => void {
  if (typeof window === 'undefined') {
    return () => {};
  }

  const hasObjFirst =
    channels !== null &&
    channels !== undefined &&
    typeof channels === 'object' &&
    !Array.isArray(channels);
  const opts = hasObjFirst ? channels : options;
  const rawChannels = hasObjFirst
    ? []
    : Array.isArray(channels)
      ? channels
      : channels
        ? [channels]
        : [];
  const channelList = rawChannels
    .map((c) => interpolateChannelName(String(c == null ? '' : c).trim()))
    .filter((c) => c.length > 0);
  const rawEndpoint =
    typeof opts.endpoint === 'string' ? opts.endpoint.trim() : '';

  if (channelList.length === 0) {
    return rawEndpoint ? subscribeExplicitEndpoint(rawEndpoint, opts) : () => {};
  }

  if (typeof EventSource === 'undefined') {
    return () => {};
  }
  options = opts;

  const subKey = channelList.slice().sort().join(',');
  const existing = activeSubscriptions.get(subKey);
  if (existing) {
    console.debug(
      '📡 [Aether SSE]',
      `Reusing existing SSE subscription for channels: ${subKey}`,
    );
    existing.listeners.add(options);
    if (existing.status === 'active') {
      options.onConnected?.({reused: true});
    } else if (existing.status === 'connecting') {
      options.onConnecting?.();
    } else if (existing.status === 'offline') {
      options.onError?.(new Error('SSE subscription offline'));
    }
    return () => {
      existing.listeners.delete(options);
      if (existing.listeners.size === 0) {
        unsubscribe(subKey);
      }
    };
  }

  const win = window as any;
  const isTrusted = isRuntimeRouteTrusted(win);
  const authTrusted = isTrusted && !isMcpGuestWindow(win);
  const baseEndpoint = appAssetUrl(
    options.endpoint || '/_aether/api/v1/subscribe',
  );
  const baseOrigin = effectiveOrigin() || window.location.href;
  const url = new URL(baseEndpoint, baseOrigin);
  url.searchParams.set('channels', channelList.join(','));
  url.searchParams.set('platform', 'web');
  url.searchParams.set('route', window.location.pathname);

  const policy = currentPolicy();
  const appOrigin = appLocationOrigin();
  const authMode = policy
    ? attachment(policy, 'resource', url.toString(), appOrigin, 0, authTrusted)
    : AUTH_NONE;
  const crossOrigin = Boolean(appOrigin) && url.origin !== appOrigin;
  const hasProvider = Boolean(win?.Aether?.auth?.hasProvider?.());
  const needsSubscribeToken =
    authMode !== AUTH_NONE && (authMode !== AUTH_COOKIE || hasProvider);

  let closed = false;
  let currentEs: EventSource | null = null;
  let tokenAbort: AbortController | null = null;
  let tokenRetryTimer: any = null;
  let tokenRetryAttempt = 0;
  let lastKnownWorkspaceVersion = 0;
  let pollingTimer: any = null;
  let watchdogTimer: any = null;
  let connectingDebounceTimer: any = null;
  let offlineDebounceTimer: any = null;
  let isPollingActive = false;
  let consecutivePollFailures = 0;

  const listeners = new Set<SseSubscriptionOptions>([options]);
  const closeTransport = () => {
    closed = true;
    if (tokenRetryTimer) {
      clearTimeout(tokenRetryTimer);
      tokenRetryTimer = null;
    }
    try {
      tokenAbort?.abort();
    } catch (_) {}
    tokenAbort = null;
    try {
      currentEs?.close();
    } catch (_) {}
    currentEs = null;
  };
  const subscription: ActiveSubscription = {
    channels: channelList,
    eventSource: {close: closeTransport},
    endpoint: baseEndpoint,
    listeners,
    status: needsSubscribeToken ? 'connecting' : 'active',
  };

  const clearDebounceTimers = () => {
    if (connectingDebounceTimer) {
      clearTimeout(connectingDebounceTimer);
      connectingDebounceTimer = null;
    }
    if (offlineDebounceTimer) {
      clearTimeout(offlineDebounceTimer);
      offlineDebounceTimer = null;
    }
  };

  const notifyConnected = (info: any) => {
    clearDebounceTimers();
    consecutivePollFailures = 0;
    subscription.status = 'active';
    for (const l of subscription.listeners) {
      try {
        l.onConnected?.(info);
      } catch (_) {}
    }
  };

  const notifyConnecting = () => {
    if (subscription.status !== 'offline') {
      subscription.status = 'connecting';
    }
    for (const l of subscription.listeners) {
      try {
        l.onConnecting?.();
      } catch (_) {}
    }
  };

  const notifyOffline = (err: any) => {
    clearDebounceTimers();
    subscription.status = 'offline';
    for (const l of subscription.listeners) {
      try {
        l.onError?.(err);
      } catch (_) {}
    }
  };

  let pendingOps: any[] = [];
  let pendingOpsRaf: number | null = null;
  const cancelPendingOps = () => {
    if (pendingOpsRaf !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(pendingOpsRaf);
    }
    pendingOpsRaf = null;
    pendingOps = [];
  };
  const flushPendingOps = () => {
    if (pendingOpsRaf !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(pendingOpsRaf);
    }
    pendingOpsRaf = null;
    if (pendingOps.length === 0) return;
    const ops = pendingOps;
    pendingOps = [];
    applyPushOps(ops, subscription.listeners);
  };
  const queuePendingOps = (ops: any[]) => {
    for (const op of ops) pendingOps.push(op);
    if (typeof requestAnimationFrame === 'function') {
      if (pendingOpsRaf === null) {
        pendingOpsRaf = requestAnimationFrame(flushPendingOps);
      }
    } else {
      flushPendingOps();
    }
  };
  subscription.cancelPendingOps = cancelPendingOps;

  const stopPollingFallback = () => {
    if (watchdogTimer) {
      clearTimeout(watchdogTimer);
      watchdogTimer = null;
    }
    if (pollingTimer) {
      clearInterval(pollingTimer);
      pollingTimer = null;
    }
    clearDebounceTimers();
    isPollingActive = false;
  };
  subscription.stopFallback = stopPollingFallback;

  const broadcastPushMessage = (rawData: string, eventName?: string) => {
    if (eventName) {
      for (const l of subscription.listeners) {
        try {
          l.onEvent?.({event: eventName, data: rawData});
        } catch (_) {}
      }
    }
    handlePushMessage(
      rawData,
      subscription.listeners,
      queuePendingOps,
      flushPendingOps,
    );
  };

  const pollWorkspaceChanges = async () => {
    if (
      typeof document !== 'undefined' &&
      document.visibilityState === 'hidden'
    ) {
      return;
    }
    try {
      const cid = getSseClientId();
      const route = encodeURIComponent(window.location.pathname || '/');
      const res = await fetch(
        `${appAssetUrl('/_aether/api/dev/workspace/changes')}?since_version=${lastKnownWorkspaceVersion}&client_id=${cid}&platform=web&route=${route}&_t=${Date.now()}`,
        {cache: 'no-store'},
      );
      if (!res.ok) {
        consecutivePollFailures++;
        if (consecutivePollFailures === 1) {
          notifyConnecting();
        } else {
          notifyOffline(new Error(`Poll HTTP ${res.status}`));
        }
        return;
      }
      const data = await res.json();
      notifyConnected({transport: 'polling', version: data?.version});
      if (data && typeof data.version === 'number') {
        if (lastKnownWorkspaceVersion === 0) {
          lastKnownWorkspaceVersion = data.version;
          return;
        }
        if (data.version > lastKnownWorkspaceVersion) {
          lastKnownWorkspaceVersion = data.version;
          if (data.has_changes && Array.isArray(data.changes)) {
            for (const change of data.changes) {
              broadcastPushMessage(
                JSON.stringify({
                  ...change,
                  event: change.event || 'layout_update',
                }),
              );
            }
          }
        }
      }
    } catch (err) {
      consecutivePollFailures++;
      if (consecutivePollFailures === 1) {
        notifyConnecting();
      } else {
        notifyOffline(err);
      }
    }
  };

  const startPollingFallback = () => {
    // Dev-server workspace polling only. `IS_DEV` is the compile-time define
    // (esbuild `--define:IS_DEV=...`); a build without it never polls.
    if (isPollingActive || typeof IS_DEV === 'undefined' || !IS_DEV) {
      return;
    }
    isPollingActive = true;
    console.debug(
      '📡 [Aether SSE]',
      'Streaming connection buffered by proxy. Activating HTTP change polling.',
    );
    if (pollingTimer) clearInterval(pollingTimer);
    pollWorkspaceChanges();
    pollingTimer = setInterval(pollWorkspaceChanges, 1500);
  };

  const attachEventSource = (streamUrl: URL, usedToken: boolean) => {
    if (closed) return;
    const markStreamActive = () => {
      stopPollingFallback();
    };
    const logUrl = new URL(streamUrl.toString());
    if (logUrl.searchParams.has('token')) {
      logUrl.searchParams.set('token', '[redacted]');
    }
    console.debug(
      '📡 [Aether SSE]',
      `Opening SSE connection to "${logUrl.toString()}" for channels:`,
      channelList,
    );
    const esInit: EventSourceInit | undefined =
      crossOrigin && authMode === AUTH_COOKIE
        ? {withCredentials: true}
        : undefined;
    const es = esInit
      ? new EventSource(streamUrl.toString(), esInit)
      : new EventSource(streamUrl.toString());
    currentEs = es;

    if (options.reconnect !== false) {
      if (watchdogTimer) clearTimeout(watchdogTimer);
      watchdogTimer = setTimeout(() => {
        if (!closed && es.readyState !== EventSource.OPEN) {
          startPollingFallback();
        }
      }, 2500);
    }

    es.onopen = () => {
      tokenRetryAttempt = 0;
      markStreamActive();
      notifyConnected({transport: 'sse'});
    };

    es.addEventListener('connected', (e: MessageEvent) => {
      tokenRetryAttempt = 0;
      markStreamActive();
      try {
        const data = JSON.parse(e.data);
        console.debug('📡 [Aether SSE]', 'Connected to SSE push stream:', data);
        notifyConnected(data);
      } catch (_) {
        notifyConnected({transport: 'sse'});
      }
    });

    es.addEventListener('layout_response', (e: MessageEvent) => {
      markStreamActive();
      notifyConnected({transport: 'sse'});
      broadcastPushMessage(e.data, 'layout_response');
    });

    es.addEventListener('state_delta', (e: MessageEvent) => {
      markStreamActive();
      notifyConnected({transport: 'sse'});
      broadcastPushMessage(e.data, 'state_delta');
    });

    es.addEventListener('layout_update', (e: MessageEvent) => {
      markStreamActive();
      notifyConnected({transport: 'sse'});
      broadcastPushMessage(e.data, 'layout_update');
    });

    es.addEventListener('tree_patches', (e: MessageEvent) => {
      markStreamActive();
      notifyConnected({transport: 'sse'});
      broadcastPushMessage(e.data, 'tree_patches');
    });

    es.onmessage = (e: MessageEvent) => {
      markStreamActive();
      notifyConnected({transport: 'sse'});
      broadcastPushMessage(e.data, 'message');
    };

    es.onerror = (err) => {
      const snapshot = Array.from(subscription.listeners);
      const oneShot = snapshot.filter((l) => l.reconnect === false);
      if (oneShot.length > 0) {
        for (const l of oneShot) {
          if (!subscription.listeners.has(l)) continue;
          try {
            l.onError?.(err);
          } catch (_) {}
          const stillPresent = subscription.listeners.delete(l);
          if (stillPresent) {
            try {
              l.onClose?.();
            } catch (_) {}
          }
        }
        if (subscription.listeners.size === 0) {
          if (activeSubscriptions.get(subKey) === subscription) {
            unsubscribe(subKey);
          } else {
            subscription.cancelPendingOps?.();
            subscription.stopFallback?.();
            subscription.eventSource.close();
          }
          return;
        }
      }
      if (usedToken && !closed) {
        if (watchdogTimer) {
          clearTimeout(watchdogTimer);
          watchdogTimer = null;
        }
        try {
          es.close();
        } catch (_) {}
        if (currentEs === es) currentEs = null;
        if (subscription.listeners.size === 0) {
          if (activeSubscriptions.get(subKey) === subscription) {
            unsubscribe(subKey);
          }
          return;
        }
        const canReconnect = Array.from(subscription.listeners).some(
          (l) => l.reconnect !== false,
        );
        if (!canReconnect) {
          notifyOffline(err);
          return;
        }
        notifyConnecting();
        const delay = Math.min(30_000, 1000 * (1 << Math.min(tokenRetryAttempt++, 5)));
        if (tokenRetryTimer) clearTimeout(tokenRetryTimer);
        tokenRetryTimer = setTimeout(() => {
          tokenRetryTimer = null;
          void openWithSubscribeToken();
        }, delay);
        return;
      }
      console.debug(
        '📡 [Aether SSE]',
        'SSE stream encountered an error or reconnecting:',
        err,
      );
      startPollingFallback();
      if (!connectingDebounceTimer && subscription.status === 'active') {
        connectingDebounceTimer = setTimeout(() => {
          connectingDebounceTimer = null;
          if (es.readyState !== EventSource.OPEN && consecutivePollFailures > 0) {
            notifyConnecting();
          }
        }, 2000);
      }
      if (!offlineDebounceTimer) {
        offlineDebounceTimer = setTimeout(() => {
          offlineDebounceTimer = null;
          if (
            es.readyState !== EventSource.OPEN &&
            consecutivePollFailures >= 2
          ) {
            notifyOffline(err);
          }
        }, 5000);
      }
    };
  };

  const openWithSubscribeToken = async () => {
    if (closed) return;
    if (typeof window.fetch !== 'function') {
      attachEventSource(url, false);
      return;
    }
    const tokenUrl = new URL(url.toString());
    if (tokenUrl.pathname.endsWith('/subscribe')) {
      tokenUrl.pathname = `${tokenUrl.pathname}/token`;
    } else {
      tokenUrl.pathname = new URL(
        appAssetUrl('/_aether/api/v1/subscribe/token'),
        baseOrigin,
      ).pathname;
    }
    tokenUrl.search = '';
    tokenAbort =
      typeof AbortController === 'function' ? new AbortController() : null;
    try {
      const res = await sendWithCredentials(
        (i, r) => window.fetch(i, r),
        tokenUrl.toString(),
        {
          method: 'POST',
          cache: 'no-store',
          credentials: crossOrigin ? 'include' : 'same-origin',
          headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
          },
          body: JSON.stringify({channels: channelList}),
          ...(tokenAbort ? {signal: tokenAbort.signal} : {}),
        },
        {kind: 'resource', trusted: authTrusted},
      );
      if (closed) return;
      if (res.status === 404 || res.status === 405 || res.status === 501) {
        attachEventSource(url, false);
        return;
      }
      if (res.status === 401 || res.status === 403 || res.status === 400) {
        notifyOffline(new Error(`SSE subscribe token rejected with HTTP ${res.status}`));
        if (activeSubscriptions.get(subKey) === subscription) {
          unsubscribe(subKey);
        }
        return;
      }
      if (!res.ok) {
        throw new Error(`SSE subscribe token failed with HTTP ${res.status}`);
      }
      const data = await res.json();
      if (closed) return;
      const streamUrl = new URL(url.toString());
      const tok = typeof data?.token === 'string' ? data.token.trim() : '';
      if (tok) {
        streamUrl.searchParams.set('token', tok);
        attachEventSource(streamUrl, true);
      } else {
        attachEventSource(streamUrl, false);
      }
    } catch (err) {
      if (closed) return;
      const canReconnect = Array.from(subscription.listeners).some(
        (l) => l.reconnect !== false,
      );
      if (!canReconnect) {
        notifyOffline(err);
        if (activeSubscriptions.get(subKey) === subscription) {
          unsubscribe(subKey);
        }
        return;
      }
      notifyConnecting();
      const delay = Math.min(30_000, 1000 * (1 << Math.min(tokenRetryAttempt++, 5)));
      if (tokenRetryTimer) clearTimeout(tokenRetryTimer);
      tokenRetryTimer = setTimeout(() => {
        tokenRetryTimer = null;
        void openWithSubscribeToken();
      }, delay);
    }
  };

  activeSubscriptions.set(subKey, subscription);
  if (needsSubscribeToken) {
    void openWithSubscribeToken();
  } else {
    attachEventSource(url, false);
  }

  return () => {
    subscription.listeners.delete(options);
    if (subscription.listeners.size === 0) {
      unsubscribe(subKey);
    }
  };
}

const RESP_OPTS = {source: StateWriteSource.ServerResponse};

function applyPushOps(
  ops: any[],
  listeners: Set<SseSubscriptionOptions>,
) {
  const win = window as any;
  if (isRuntimeRouteTrusted(win)) {
    for (const op of ops) {
      const entityKey = op.entity_key || op.entityKey;
      if (
        entityKey &&
        typeof win.Aether?.entities?.patchEntity === 'function'
      ) {
        win.Aether.entities.patchEntity(entityKey, op);
      }
    }
  }
  if (typeof win.Aether?.applyJsonPatch === 'function') {
    win.Aether.applyJsonPatch(ops, RESP_OPTS);
  }
  for (const opt of listeners) {
    try {
      opt.onStateDelta?.(ops);
    } catch (_) {}
  }
}

function handlePushMessage(
  rawData: string,
  listeners: Set<SseSubscriptionOptions>,
  queueOps?: (ops: any[]) => void,
  flushOps?: () => void,
) {
  if (!rawData) return;
  try {
    const payload = JSON.parse(rawData);
    console.debug(
      '📡 [Aether SSE]',
      'Received real-time push payload:',
      payload,
    );

    const win = window as any;

    const treePatchesPayload =
      payload.tree_patches ??
      payload.treePatches ??
      payload.web_patches ??
      payload.webPatches;
    const runTreePatches = async (patchesData: unknown) => {
      if (!patchesData) return;
      let fn =
        win.AetherPlugins?.subtree?.applyTreePatches ??
        win.Aether?.applyTreePatches;
      if (typeof fn !== 'function') {
        const subtreeModule = 'aether/plugins/subtree';
        await import(/* @vite-ignore */ subtreeModule).catch(() => {});
        fn =
          win.AetherPlugins?.subtree?.applyTreePatches ??
          win.Aether?.applyTreePatches;
      }
      if (typeof fn === 'function') {
        await fn(patchesData);
      }
    };

    // 1. Check for RFC 6902 state patch operations
    if (
      Array.isArray(payload.state_delta) ||
      Array.isArray(payload.patch) ||
      Array.isArray(payload.operations)
    ) {
      const ops = payload.state_delta || payload.patch || payload.operations;
      const isOpsOnly =
        !treePatchesPayload &&
        !payload.entities &&
        !payload.entities_state &&
        !payload.dynamic_state &&
        !payload.reload &&
        !payload.lfh &&
        !payload.visual_tree &&
        !payload.route &&
        payload.event !== 'file_changed' &&
        payload.event !== 'layout_update';
      if (isOpsOnly && queueOps) {
        queueOps(ops);
        return;
      }
      flushOps?.();
      applyPushOps(ops, listeners);
      if (
        !payload.dynamic_state &&
        !payload.reload &&
        !payload.lfh &&
        !payload.visual_tree &&
        !payload.route &&
        payload.event !== 'file_changed' &&
        payload.event !== 'layout_update'
      ) {
        if (treePatchesPayload) {
          void runTreePatches(treePatchesPayload);
        }
        return;
      }
    } else {
      flushOps?.();
    }

    if (treePatchesPayload) {
      void runTreePatches(treePatchesPayload);
    }

    // Check for normalized entities payload
    if (
      (payload.entities || payload.entities_state) &&
      isRuntimeRouteTrusted(win)
    ) {
      const entitiesData = payload.entities || payload.entities_state;
      if (typeof win.Aether?.entities?.merge === 'function') {
        win.Aether.entities.merge(entitiesData);
      }
    }

    // 2. Check for dynamic state dictionary
    if (payload.dynamic_state && typeof payload.dynamic_state === 'object') {
      if (typeof win.Aether?.applyStateUpdate === 'function') {
        win.Aether.applyStateUpdate(payload.dynamic_state, RESP_OPTS);
      } else if (win.Aether?.state) {
        const trusted = isRuntimeRouteTrusted(win);
        for (const [k, v] of Object.entries(
          payload.dynamic_state as Record<string, unknown>,
        )) {
          if (gateStateKey(k, trusted, RESP_OPTS)) win.Aether.state[k] = v;
        }
      }
      for (const opt of listeners) {
        try {
          opt.onStateDelta?.(payload.dynamic_state);
        } catch (_) {}
      }
    }

    // 3. Full layout response / reload
    if (
      payload.reload ||
      payload.lfh ||
      payload.visual_tree ||
      payload.route ||
      payload.event === 'file_changed' ||
      payload.event === 'layout_update'
    ) {
      for (const opt of listeners) {
        try {
          opt.onLayoutResponse?.(payload);
        } catch (_) {}
      }
      if (payload.event === 'layout_update' || payload.reload) {
        const pathname = window.location.pathname || '/';
        const isStudioShell =
          pathname === '/_aether/studio' ||
          pathname.startsWith('/_aether/studio/');
        if (!isStudioShell || payload.route === '/_aether/studio') {
          // Hot reload notification in dev mode
          if (typeof win.AetherPlugins?.spa?.navigate === 'function') {
            win.AetherPlugins.spa.navigate(pathname, {reload: true});
          } else {
            window.location.reload();
          }
        }
      }
    }
  } catch (e) {
    console.debug(
      '📡 [Aether SSE]',
      'Failed to parse push payload JSON:',
      e,
      rawData,
    );
  }
}

/**
 * Unsubscribes from an active channel subscription by key.
 */
export function unsubscribe(subKey: string): void {
  const key = String(subKey || '').trim();
  if (!key) return;
  const closeOne = (k: string, sub: ActiveSubscription) => {
    console.debug(
      '📡 [Aether SSE]',
      `Closing SSE subscription for channels: ${k}`,
    );
    sub.cancelPendingOps?.();
    sub.stopFallback?.();
    sub.eventSource.close();
    activeSubscriptions.delete(k);
  };
  const sub = activeSubscriptions.get(key);
  if (sub) {
    closeOne(key, sub);
    return;
  }
  for (const [k, entry] of Array.from(activeSubscriptions.entries())) {
    if (entry.rawEndpoint === key || entry.endpoint === key) {
      closeOne(k, entry);
    }
  }
}

/**
 * Closes all active SSE channel subscriptions.
 */
export function unsubscribeAll(): void {
  for (const [key, sub] of activeSubscriptions.entries()) {
    sub.cancelPendingOps?.();
    sub.stopFallback?.();
    sub.eventSource.close();
  }
  activeSubscriptions.clear();
}

/**
 * Returns all active subscription channel descriptors.
 */
export function getActiveSubscriptions(): ActiveSubscription[] {
  return Array.from(activeSubscriptions.values());
}

/**
 * Auto-detects declared channels on the active DOM root element and subscribes.
 */
export function autoSubscribeFromDom(root: Element = document.body): void {
  const target =
    root.querySelector(
      `[${AE.ATTR_CHANNELS}], [data-${AE.ATTR_CHANNELS}], [channels]`,
    ) ||
    (root.hasAttribute(AE.ATTR_CHANNELS) ||
    root.hasAttribute(AE.ATTR_DATA_CHANNELS) ||
    root.hasAttribute('channels')
      ? root
      : null);

  if (target) {
    const raw =
      target.getAttribute(AE.ATTR_DATA_CHANNELS) ||
      target.getAttribute(AE.ATTR_CHANNELS) ||
      target.getAttribute('channels') ||
      '';
    if (raw) {
      const channels = raw
        .split(',')
        .map((s) => s.trim())
        .filter((s) => s.length > 0);
      if (channels.length > 0) {
        console.debug(
          '📡 [Aether SSE]',
          'Auto-subscribing to channels declared on layout screen:',
          channels,
        );
        subscribe(channels);
      }
    }
  }
}

// Auto-run DOM detection after DOMContentLoaded
if (typeof window !== 'undefined') {
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => autoSubscribeFromDom());
  } else {
    queueMicrotask(() => autoSubscribeFromDom());
  }
}

const ssePlugin = {
  name: 'sse',
  subscribe,
  unsubscribe,
  unsubscribeAll,
  getActiveSubscriptions,
  autoSubscribeFromDom,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.sse = ssePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('sse', ssePlugin);
  }
  win.Aether = win.Aether || {};
  win.Aether.subscribe = subscribe;
  win.Aether.unsubscribe = unsubscribe;
  win.Aether.unsubscribeAll = unsubscribeAll;
  win.Aether.getActiveSubscriptions = getActiveSubscriptions;
}
