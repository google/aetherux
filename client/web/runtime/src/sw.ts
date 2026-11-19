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
 * Minimal, Workbox-free Service Worker served at `/_aether/sw.js` with
 * `Service-Worker-Allowed: /` (`STATE_SEMANTICS.md` §25).
 *
 * Responsibilities:
 * - `install` / `activate`: immediate activation and client claiming.
 * - `message` (`aether:push_config`): syncs and persists `foreground`
 *   (`'banner' | 'action'`), `routes`, and `vapidPublicKey` from open Aether
 *   pages so cold-restarted SW workers enforce the app's route table too.
 * - `push`: delivers `{type: 'aether:push_foreground', payload}` to visible
 *   window clients when `foreground === 'action'`; otherwise displays the OS
 *   notification via `registration.showNotification(...)`.
 * - `notificationclick`: closes the notification; focuses an existing same-origin
 *   window client and posts `{type: 'aether:push_click', payload}`, or opens
 *   the validated internal route on cold start via `clients.openWindow(route)`.
 * - `pushsubscriptionchange`: re-subscribes with the VAPID public key and
 *   notifies open clients via `{type: 'aether:push_token_rotated', token}`.
 * - Offline cold start (`sw_offline.ts`), only when registered as
 *   `/_aether/sw.js?offline=1`; registered without it, the worker drops any
 *   offline caches an earlier registration kept.
 */

import {
  NotificationPayload,
  NotificationTapDeduper,
  decodeVapidPublicKey,
  parseNotificationPayload,
} from './notifications_routing';
import {
  OfflineSwScope,
  installOfflineCaching,
  offlineCachingRequested,
  purgeOfflineCaches,
  workerBasePath,
} from './sw_offline';

/** Window client controlled by or visible to the Service Worker. */
export interface SwWindowClient {
  readonly url: string;
  readonly visibilityState?: string;
  readonly focused?: boolean;
  focus?(): Promise<SwWindowClient>;
  postMessage(message: unknown): void;
}

/** Minimal `Clients` interface on `ServiceWorkerGlobalScope`. */
export interface SwClients {
  claim(): Promise<void>;
  matchAll(options?: {
    type?: 'window' | 'worker' | 'sharedworker' | 'all';
    includeUncontrolled?: boolean;
  }): Promise<readonly SwWindowClient[]>;
  openWindow(url: string): Promise<SwWindowClient | null>;
}

/** Minimal `PushSubscription` representation exposed in Service Worker scope. */
export interface SwPushSubscription {
  readonly options?: {
    readonly applicationServerKey?: ArrayBuffer | null;
  };
  toJSON(): unknown;
}

/** Minimal `PushManager` interface on `ServiceWorkerRegistration`. */
export interface SwPushManager {
  subscribe(options: {
    userVisibleOnly: boolean;
    applicationServerKey?: BufferSource | null;
  }): Promise<SwPushSubscription>;
}

/** Minimal `ServiceWorkerRegistration` interface on `ServiceWorkerGlobalScope`. */
export interface SwRegistration {
  readonly pushManager?: SwPushManager;
  showNotification(
    title: string,
    options?: {
      body?: string;
      tag?: string;
      data?: unknown;
    },
  ): Promise<void>;
}

/** Minimal `ExtendableEvent` interface on `ServiceWorkerGlobalScope`. */
export interface SwExtendableEvent {
  waitUntil(promise: Promise<unknown>): void;
}

/** Minimal `ExtendableMessageEvent` interface on `ServiceWorkerGlobalScope`. */
export interface SwMessageEvent extends SwExtendableEvent {
  readonly data: unknown;
}

/** Minimal `PushMessageData` interface on `PushEvent`. */
export interface SwPushMessageData {
  text(): string;
  json(): unknown;
}

/** Minimal `PushEvent` interface on `ServiceWorkerGlobalScope`. */
export interface SwPushEvent extends SwExtendableEvent {
  readonly data?: SwPushMessageData | null;
}

/** Minimal `Notification` object attached to `NotificationEvent`. */
export interface SwNotificationObject {
  readonly title?: string;
  readonly body?: string;
  readonly data?: unknown;
  close(): void;
}

/** Minimal `NotificationEvent` interface on `ServiceWorkerGlobalScope`. */
export interface SwNotificationClickEvent extends SwExtendableEvent {
  readonly notification: SwNotificationObject;
}

/** Minimal `PushSubscriptionChangeEvent` interface on `ServiceWorkerGlobalScope`. */
export interface SwPushSubscriptionChangeEvent extends SwExtendableEvent {
  readonly oldSubscription?: SwPushSubscription | null;
  readonly newSubscription?: SwPushSubscription | null;
}

/** Minimal `Cache` entry interface for persisting Service Worker push config. */
export interface SwCache {
  match(request: string): Promise<{text(): Promise<string>} | undefined>;
  put(request: string, response: Response): Promise<void>;
}

/** Minimal `CacheStorage` interface on `ServiceWorkerGlobalScope`. */
export interface SwCacheStorage {
  open(cacheName: string): Promise<SwCache>;
}

/** Minimal `ServiceWorkerGlobalScope` subset used by `installServiceWorker`. */
export interface SwScope {
  readonly location: {readonly href: string; readonly origin?: string};
  readonly clients: SwClients;
  readonly registration: SwRegistration;
  readonly caches?: SwCacheStorage;
  skipWaiting(): Promise<void>;
  addEventListener(
    type: 'install' | 'activate',
    listener: (event: SwExtendableEvent) => void,
  ): void;
  addEventListener(
    type: 'message',
    listener: (event: SwMessageEvent) => void,
  ): void;
  addEventListener(type: 'push', listener: (event: SwPushEvent) => void): void;
  addEventListener(
    type: 'notificationclick',
    listener: (event: SwNotificationClickEvent) => void,
  ): void;
  addEventListener(
    type: 'pushsubscriptionchange',
    listener: (event: SwPushSubscriptionChangeEvent) => void,
  ): void;
  addEventListener(type: string, listener: (event: unknown) => void): void;
}

/** Handle returned by `installServiceWorker` for inspecting active SW config in tests. */
export interface InstalledSwController {
  getForegroundMode(): 'banner' | 'action';
  getAllowedRoutes(): readonly string[] | null;
}

function swOrigin(sw: SwScope): string {
  if (sw.location.origin) return sw.location.origin;
  try {
    return new URL(sw.location.href).origin;
  } catch {
    return '';
  }
}

function isSameOriginClient(client: SwWindowClient, origin: string): boolean {
  if (!origin || !client.url) return true;
  try {
    return new URL(client.url).origin === origin;
  } catch {
    return false;
  }
}

function isVisibleClient(client: SwWindowClient): boolean {
  return client.focused === true || client.visibilityState === 'visible';
}

function parsePushEventPayload(event: SwPushEvent): NotificationPayload | null {
  if (!event.data) return null;
  try {
    const rawText = event.data.text();
    if (!rawText || !rawText.trim()) return null;
    return parseNotificationPayload(rawText);
  } catch {
    try {
      return parseNotificationPayload(event.data.json());
    } catch {
      return null;
    }
  }
}

function extractClickPayload(
  notification: SwNotificationObject,
): NotificationPayload | null {
  const data = notification.data;
  if (data && typeof data === 'object' && !Array.isArray(data)) {
    const obj = data as Record<string, unknown>;
    if (obj.aetherPayload && typeof obj.aetherPayload === 'object') {
      try {
        return parseNotificationPayload({
          title: notification.title ?? '',
          body: notification.body ?? '',
          aether: obj.aetherPayload,
        });
      } catch {
        // Fall through to direct parse.
      }
    }
    try {
      return parseNotificationPayload(obj);
    } catch {
      return null;
    }
  }
  if (typeof data === 'string') {
    try {
      return parseNotificationPayload(data);
    } catch {
      return null;
    }
  }
  return null;
}

const PUSH_CONFIG_CACHE_NAME = 'aether-push-config-v1';
const PUSH_CONFIG_CACHE_PATH = '/_aether/__push_config__';

function pushConfigCacheUrl(sw: SwScope): string {
  const origin = swOrigin(sw) || 'https://aether.local';
  return `${origin}${workerBasePath(sw.location.href)}${PUSH_CONFIG_CACHE_PATH}`;
}

/** Installs all push notification listeners onto Service Worker `sw`. */
export function installServiceWorker(sw: SwScope): InstalledSwController {
  let foregroundMode: 'banner' | 'action' = 'banner';
  let allowedRoutes: string[] | null = null;
  let vapidPublicKey = '';
  let configLoadAttempted = false;
  const coldTapDeduper = new NotificationTapDeduper();

  try {
    const u = new URL(sw.location.href);
    if (u.searchParams.get('fg') === 'action') {
      foregroundMode = 'action';
    }
  } catch {
    // Ignore malformed location in synthetic test scopes.
  }

  async function persistPushConfig(): Promise<void> {
    if (!sw.caches || typeof Response === 'undefined') return;
    try {
      const cache = await sw.caches.open(PUSH_CONFIG_CACHE_NAME);
      const body = JSON.stringify({
        foreground: foregroundMode,
        routes: allowedRoutes ?? [],
        vapidPublicKey,
      });
      await cache.put(
        pushConfigCacheUrl(sw),
        new Response(body, {headers: {'Content-Type': 'application/json'}}),
      );
    } catch {
      // Cache Storage may be unavailable in restricted contexts; in-memory state remains active.
    }
  }

  async function ensureConfigLoaded(): Promise<void> {
    if (allowedRoutes !== null || configLoadAttempted) return;
    configLoadAttempted = true;
    if (!sw.caches) return;
    try {
      const cache = await sw.caches.open(PUSH_CONFIG_CACHE_NAME);
      const res = await cache.match(pushConfigCacheUrl(sw));
      if (!res) return;
      const raw = JSON.parse(await res.text());
      if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return;
      const obj = raw as Record<string, unknown>;
      if (allowedRoutes === null && Array.isArray(obj.routes)) {
        allowedRoutes = obj.routes.filter(
          (r): r is string => typeof r === 'string',
        );
      }
      if (obj.foreground === 'action' || obj.foreground === 'banner') {
        foregroundMode = obj.foreground;
      }
      if (!vapidPublicKey && typeof obj.vapidPublicKey === 'string') {
        vapidPublicKey = obj.vapidPublicKey.trim();
      }
    } catch {
      // Ignore corrupt or inaccessible cache entries and fail closed (`allowedRoutes ?? []`).
    }
  }

  sw.addEventListener('install', (event: SwExtendableEvent) => {
    event.waitUntil(sw.skipWaiting());
  });

  sw.addEventListener('activate', (event: SwExtendableEvent) => {
    event.waitUntil(sw.clients.claim());
  });

  sw.addEventListener('message', (event: SwMessageEvent) => {
    const msg = event.data;
    if (!msg || typeof msg !== 'object' || Array.isArray(msg)) return;
    const data = msg as Record<string, unknown>;
    if (data.type !== 'aether:push_config') return;
    if (data.foreground === 'action' || data.foreground === 'banner') {
      foregroundMode = data.foreground;
    }
    if (Array.isArray(data.routes)) {
      allowedRoutes = data.routes.filter(
        (r): r is string => typeof r === 'string',
      );
    }
    if (typeof data.vapidPublicKey === 'string') {
      vapidPublicKey = data.vapidPublicKey.trim();
    }
    if (data.resetDeduper === true) {
      coldTapDeduper.clear();
    }
    if (typeof event.waitUntil === 'function') {
      event.waitUntil(persistPushConfig());
    } else {
      void persistPushConfig();
    }
  });

  sw.addEventListener('push', (event: SwPushEvent) => {
    const payload = parsePushEventPayload(event);
    if (!payload) return;

    event.waitUntil(
      (async () => {
        await ensureConfigLoaded();
        const origin = swOrigin(sw);
        const allClients = await sw.clients.matchAll({
          type: 'window',
          includeUncontrolled: true,
        });
        const visibleClients = allClients.filter(
          (c) => isSameOriginClient(c, origin) && isVisibleClient(c),
        );

        if (foregroundMode === 'action' && visibleClients.length > 0) {
          for (const client of visibleClients) {
            client.postMessage({
              type: 'aether:push_foreground',
              payload,
            });
          }
          return;
        }

        const options: {body?: string; tag?: string; data: unknown} = {
          body: payload.body,
          data: {
            title: payload.title,
            body: payload.body,
            aether: {
              id: payload.id,
              route: payload.route,
              params: payload.params,
              channel: payload.channel,
            },
          },
        };
        if (payload.id) {
          options.tag = payload.id;
        }
        await sw.registration.showNotification(payload.title, options);
      })(),
    );
  });

  sw.addEventListener(
    'notificationclick',
    (event: SwNotificationClickEvent) => {
      event.notification.close();
      const payload = extractClickPayload(event.notification);
      if (!payload) return;

      event.waitUntil(
        (async () => {
          const origin = swOrigin(sw);
          const allClients = await sw.clients.matchAll({
            type: 'window',
            includeUncontrolled: true,
          });
          const sameOrigin = allClients.filter((c) =>
            isSameOriginClient(c, origin),
          );

          if (sameOrigin.length > 0) {
            const targetClient =
              sameOrigin.find((c) => c.focused === true) ??
              sameOrigin.find((c) => c.visibilityState === 'visible') ??
              sameOrigin[0];
            if (typeof targetClient.focus === 'function') {
              try {
                await targetClient.focus();
              } catch {
                // Browser may reject focus() depending on platform window state;
                // still deliver the click message to the active client.
              }
            }
            targetClient.postMessage({
              type: 'aether:push_click',
              payload,
            });
            return;
          }

          await ensureConfigLoaded();
          const decision = coldTapDeduper.evaluateTap(
            payload,
            allowedRoutes ?? [],
            true,
          );
          if (decision.decision === 'cold_start') {
            // The route under the app's base path (the worker's own).
            await sw.clients.openWindow(
              `${workerBasePath(sw.location.href)}${decision.target.fullRoute}`,
            );
          }
        })(),
      );
    },
  );

  sw.addEventListener(
    'pushsubscriptionchange',
    (event: SwPushSubscriptionChangeEvent) => {
      event.waitUntil(
        (async () => {
          await ensureConfigLoaded();
          let subscription = event.newSubscription ?? null;
          if (!subscription && sw.registration.pushManager) {
            const oldKey =
              event.oldSubscription?.options?.applicationServerKey ?? null;
            let appServerKey: BufferSource | null = oldKey;
            if (!appServerKey && vapidPublicKey) {
              try {
                appServerKey = decodeVapidPublicKey(vapidPublicKey);
              } catch {
                appServerKey = null;
              }
            }
            try {
              subscription = await sw.registration.pushManager.subscribe(
                appServerKey
                  ? {userVisibleOnly: true, applicationServerKey: appServerKey}
                  : {userVisibleOnly: true},
              );
            } catch {
              subscription = null;
            }
          }
          if (!subscription) return;
          const token = JSON.stringify(subscription.toJSON());
          const origin = swOrigin(sw);
          const allClients = await sw.clients.matchAll({
            type: 'window',
            includeUncontrolled: true,
          });
          for (const client of allClients) {
            if (isSameOriginClient(client, origin)) {
              client.postMessage({
                type: 'aether:push_token_rotated',
                token,
              });
            }
          }
        })(),
      );
    },
  );

  return {
    getForegroundMode: () => foregroundMode,
    getAllowedRoutes: () => allowedRoutes,
  };
}

const maybeGlobal = globalThis as unknown as Partial<SwScope> & {
  window?: unknown;
};
if (
  maybeGlobal.window === undefined &&
  maybeGlobal.registration !== undefined &&
  maybeGlobal.clients !== undefined &&
  typeof maybeGlobal.skipWaiting === 'function' &&
  typeof maybeGlobal.addEventListener === 'function'
) {
  installServiceWorker(maybeGlobal as SwScope);
  // The fetch handler is added only for an offline registration: a worker with
  // one is started for every navigation, which push-only apps should not pay.
  const offlineScope = maybeGlobal as unknown as OfflineSwScope;
  if (offlineCachingRequested(offlineScope.location.href)) {
    installOfflineCaching(offlineScope);
  } else {
    offlineScope.addEventListener('activate', (event) => {
      event.waitUntil(purgeOfflineCaches(offlineScope.caches));
    });
  }
}
