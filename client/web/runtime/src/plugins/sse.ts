import {appAssetUrl} from '../app_base';
import {AE, gateStateKey, StateWriteSource} from '../constants';
import {effectiveOrigin, isRuntimeRouteTrusted} from './common';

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
  onStateDelta?: (delta: any) => void;
  onLayoutResponse?: (response: any) => void;
  onConnecting?: () => void;
  onError?: (error: any) => void;
  onConnected?: (info: any) => void;
}

export interface ActiveSubscription {
  channels: string[];
  eventSource: EventSource;
  endpoint: string;
  listeners: Set<SseSubscriptionOptions>;
  status: 'active' | 'connecting' | 'offline';
  stopFallback?: () => void;
  cancelPendingOps?: () => void;
}

const activeSubscriptions = new Map<string, ActiveSubscription>();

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

/**
 * Subscribes to real-time server push events across one or more channels.
 * Automatically falls back to versioned HTTP change polling when streaming
 * responses are buffered or blocked by an intermediate corporate proxy.
 * Returns an unsubscribe callback.
 */
export function subscribe(
  channels: string | string[],
  options: SseSubscriptionOptions = {},
): () => void {
  if (typeof window === 'undefined' || typeof EventSource === 'undefined') {
    return () => {};
  }

  const channelList = (Array.isArray(channels) ? channels : [channels])
    .map((c) => interpolateChannelName(c.trim()))
    .filter((c) => c.length > 0);

  if (channelList.length === 0) {
    return () => {};
  }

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

  const baseEndpoint = appAssetUrl(
    options.endpoint || '/_aether/api/v1/subscribe',
  );
  const url = new URL(
    baseEndpoint,
    effectiveOrigin() || window.location.href,
  );
  url.searchParams.set('channels', channelList.join(','));
  url.searchParams.set('platform', 'web');
  url.searchParams.set('route', window.location.pathname);

  console.debug(
    '📡 [Aether SSE]',
    `Opening SSE connection to "${url.toString()}" for channels:`,
    channelList,
  );

  const es = new EventSource(url.toString());
  let lastKnownWorkspaceVersion = 0;
  let pollingTimer: any = null;
  let watchdogTimer: any = null;
  let connectingDebounceTimer: any = null;
  let offlineDebounceTimer: any = null;
  let isPollingActive = false;
  let consecutivePollFailures = 0;

  const listeners = new Set<SseSubscriptionOptions>([options]);
  const subscription: ActiveSubscription = {
    channels: channelList,
    eventSource: es,
    endpoint: baseEndpoint,
    listeners,
    status: 'active',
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

  const broadcastPushMessage = (rawData: string) => {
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

  watchdogTimer = setTimeout(() => {
    if (es.readyState !== EventSource.OPEN) {
      startPollingFallback();
    }
  }, 2500);

  const markStreamActive = () => {
    stopPollingFallback();
  };

  activeSubscriptions.set(subKey, subscription);

  es.onopen = () => {
    markStreamActive();
    notifyConnected({transport: 'sse'});
  };

  es.addEventListener('connected', (e: MessageEvent) => {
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
    broadcastPushMessage(e.data);
  });

  es.addEventListener('state_delta', (e: MessageEvent) => {
    markStreamActive();
    notifyConnected({transport: 'sse'});
    broadcastPushMessage(e.data);
  });

  es.addEventListener('layout_update', (e: MessageEvent) => {
    markStreamActive();
    notifyConnected({transport: 'sse'});
    broadcastPushMessage(e.data);
  });

  es.addEventListener('tree_patches', (e: MessageEvent) => {
    markStreamActive();
    notifyConnected({transport: 'sse'});
    broadcastPushMessage(e.data);
  });

  es.onmessage = (e: MessageEvent) => {
    markStreamActive();
    notifyConnected({transport: 'sse'});
    broadcastPushMessage(e.data);
  };

  es.onerror = (err) => {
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
  const sub = activeSubscriptions.get(subKey);
  if (sub) {
    console.debug(
      '📡 [Aether SSE]',
      `Closing SSE subscription for channels: ${subKey}`,
    );
    sub.cancelPendingOps?.();
    sub.stopFallback?.();
    sub.eventSource.close();
    activeSubscriptions.delete(subKey);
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
