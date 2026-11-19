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
 * Lazy push notifications plugin (`STATE_SEMANTICS.md` §25).
 *
 * Loaded when the page carries `#__AE_NOTIFICATIONS__` or executes a
 * `COMMAND_TYPE_NOTIFICATIONS` / `onNotification` action. Manages:
 * - `sys.notifications.permission` & `sys.notifications.registered` state keys;
 * - `Notification.requestPermission()` (trusted route + user activation);
 * - Service Worker registration (`/_aether/sw.js` via `trustedScriptURL`) and
 *   W3C Push API + VAPID subscription (`PushManager.subscribe`);
 * - Authenticated `POST <register_endpoint>` / `POST <unregister_endpoint>` via
 *   `Aether.fetch` (`kind: 'notifications'`);
 * - FIFO serialization across `REQUEST_PERMISSION`, `REGISTER`, `UNREGISTER`,
 *   `pushsubscriptionchange` token rotation, and `sys.auth` account switches;
 * - Warm tap routing (`aether:push_click` -> `Aether.navigate`) and foreground
 *   `"action"` delivery (`aether:push_foreground` -> `ae-on-notification`).
 */

import {appAssetUrl, serviceWorkerScope} from '../app_base';
import {AE} from '../constants';
import {
  DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
  DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
  NotificationPayload,
  NotificationTapDeduper,
  WebNotificationsPagePolicy,
  decodeVapidPublicKey,
  isAppRouteAllowed,
  parseNotificationPayload,
  parseNotificationsPagePolicy,
  resolveNotificationRoute,
  routeTrustKey,
} from '../notifications_routing';
import {serviceWorkerScriptUrl} from '../sw_url';
import {trustedScriptURL} from '../trusted_types';

export {
  DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
  DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
  NotificationPayload,
  NotificationTapDeduper,
  WebNotificationsPagePolicy,
  decodeVapidPublicKey,
  isAppRouteAllowed,
  parseNotificationPayload,
  parseNotificationsPagePolicy,
  resolveNotificationRoute,
  routeTrustKey,
};

/** Parameters accepted by `executeNotificationsCommand`. */
export interface NotificationsExecuteParams {
  op: 'request_permission' | 'register' | 'unregister';
  trusted?: boolean;
  userActivated?: boolean;
  onSuccess?: () => unknown;
  onError?: (errCode: string) => unknown;
}

interface ActiveWebRegistration {
  token: string;
  accountId: string | null;
  appVersion: string;
  locale: string;
  unregisterCredential: unknown;
  subscription: PushSubscriptionLike | null;
}

/** Minimal `PushSubscription` surface used by the notifications plugin. */
export interface PushSubscriptionLike {
  toJSON(): unknown;
  unsubscribe(): Promise<boolean>;
}

/** Minimal `ServiceWorkerRegistration` surface used by the notifications plugin. */
export interface ServiceWorkerRegistrationLike {
  readonly active?: {postMessage(msg: unknown): void} | null;
  readonly waiting?: {postMessage(msg: unknown): void} | null;
  readonly installing?: {postMessage(msg: unknown): void} | null;
  readonly pushManager?: {
    getSubscription(): Promise<PushSubscriptionLike | null>;
    subscribe(options: {
      userVisibleOnly: boolean;
      applicationServerKey?: BufferSource;
    }): Promise<PushSubscriptionLike>;
  };
}

interface AetherNotificationsWindow {
  Aether?: {
    appVersion?: string;
    _liveState?: Record<string, unknown> & {
      sys?: Record<string, unknown>;
    };
    state?: Record<string, unknown>;
    sys?: {
      locale?: string;
      auth?: {
        status?: string;
        account?: {id?: string} | null;
      };
      notifications?: {
        permission: string;
        registered: boolean;
      };
    };
    auth?: {
      currentAccountId?: () => string | null;
      hasProvider?: () => boolean;
      notificationEndpointAttachmentMode?: (url: string) => number;
      resolveCredentialForUrl?: (
        url: string,
        kind: string,
        trusted: boolean,
      ) => Promise<unknown>;
      onAccountChange?: (
        cb: (ev: {
          prevAccountId: string | null;
          nextAccountId: string | null;
          credentialForOutgoingOrigin?: (url: string, kind: string) => unknown;
        }) => void,
      ) => () => void;
    };
    notifications?: {
      _execute?: (p: NotificationsExecuteParams) => Promise<void>;
    };
    applyStateDelta?: (
      delta: Record<string, unknown>,
      opts?: {allowSysNotifications?: boolean},
    ) => void;
    isCurrentRouteTrusted?: () => boolean;
    fetch?: (
      input: RequestInfo | URL,
      init?: RequestInit & {aetherAuth?: Record<string, unknown>},
    ) => Promise<Response>;
    navigate?: (route: string) => void;
    router?: {push?: (route: string) => void};
    executeAction?: (
      hash: string,
      el: HTMLElement,
      eventPayload: unknown,
    ) => unknown;
    registerPlugin?: (name: string, plugin: unknown) => void;
  };
  AetherPlugins?: {
    state?: {
      applyStateDelta?: (
        delta: Record<string, unknown>,
        opts?: {allowSysNotifications?: boolean},
      ) => void;
    };
    notifications?: unknown;
  };
  [AE.ID_SYSTEM]?: {
    is_trusted?: boolean;
    app_version?: string;
  };
}

function getWin(): AetherNotificationsWindow | null {
  return typeof window !== 'undefined'
    ? (window as unknown as AetherNotificationsWindow)
    : null;
}

const AUTH_COOKIE = 1;

let policyOverride: WebNotificationsPagePolicy | null | undefined;
let cachedPagePolicy: WebNotificationsPagePolicy | null | undefined;
let activeRegistration: ActiveWebRegistration | null = null;
let registrationDesired = false;
let swRegistrationCache: ServiceWorkerRegistrationLike | null = null;
let swMessageListenerBound = false;
let accountListenerUnsubscribe: (() => void) | null = null;
let lifecycleQueue: Promise<void> = Promise.resolve();
const tapDeduper = new NotificationTapDeduper();

function currentPolicy(): WebNotificationsPagePolicy | null {
  if (policyOverride !== undefined) return policyOverride;
  if (cachedPagePolicy === undefined) {
    const el =
      typeof document !== 'undefined'
        ? document.getElementById(AE.ID_NOTIFICATIONS)
        : null;
    cachedPagePolicy = parseNotificationsPagePolicy(el?.textContent);
  }
  return cachedPagePolicy;
}

/** Test seam: overrides `#__AE_NOTIFICATIONS__` policy (`undefined` re-reads DOM). */
export function setNotificationsPolicyForTest(
  policy: WebNotificationsPagePolicy | null | undefined,
): void {
  policyOverride = policy;
  cachedPagePolicy = undefined;
}

/** Test seam: resets module state between unit specs. */
export async function resetNotificationsStateForTests(): Promise<void> {
  await lifecycleQueue.catch(() => {});
  policyOverride = undefined;
  cachedPagePolicy = undefined;
  activeRegistration = null;
  registrationDesired = false;
  swRegistrationCache = null;
  tapDeduper.clear();
  if (accountListenerUnsubscribe) {
    try {
      accountListenerUnsubscribe();
    } catch {}
    accountListenerUnsubscribe = null;
  }
  if (
    swMessageListenerBound &&
    typeof navigator !== 'undefined' &&
    navigator.serviceWorker &&
    typeof navigator.serviceWorker.removeEventListener === 'function'
  ) {
    try {
      navigator.serviceWorker.removeEventListener(
        'message',
        onServiceWorkerMessage as EventListener,
      );
    } catch {}
  }
  swMessageListenerBound = false;
}

/** Test seam: awaits all queued notification lifecycle operations. */
export function flushNotificationsLifecycleForTests(): Promise<void> {
  return lifecycleQueue.catch(() => {});
}

function enqueueLifecycle<T>(fn: () => Promise<T>): Promise<T> {
  const next = lifecycleQueue.then(fn, fn);
  lifecycleQueue = next.then(
    () => undefined,
    () => undefined,
  );
  return next;
}

function readBrowserPermission():
  | 'default'
  | 'granted'
  | 'denied'
  | 'provisional' {
  if (typeof Notification === 'undefined') {
    return 'default';
  }
  const raw = Notification.permission;
  if (raw === 'granted' || raw === 'denied' || raw === 'default') {
    return raw;
  }
  if ((raw as string) === 'provisional') {
    return 'provisional';
  }
  return 'default';
}

function publishSysNotifications(
  permission: 'default' | 'granted' | 'denied' | 'provisional',
  registered: boolean,
): void {
  const win = getWin();
  if (!win) return;
  win.Aether = win.Aether ?? {};
  win.Aether._liveState = win.Aether._liveState ?? {};
  win.Aether.sys = win.Aether.sys ?? {};
  win.Aether.sys.notifications = {permission, registered};
  win.Aether._liveState.sys = {
    ...(win.Aether._liveState.sys ?? {}),
    notifications: {permission, registered},
  };
  const delta: Record<string, unknown> = {
    [AE.KEY_SYS_NOTIFICATIONS_PERMISSION]: permission,
    [AE.KEY_SYS_NOTIFICATIONS_REGISTERED]: registered,
  };
  const statePlugin = win.AetherPlugins?.state;
  if (typeof statePlugin?.applyStateDelta === 'function') {
    statePlugin.applyStateDelta(delta, {allowSysNotifications: true});
    return;
  }
  if (typeof win.Aether?.applyStateDelta === 'function') {
    win.Aether.applyStateDelta(delta, {allowSysNotifications: true});
    return;
  }
  Object.assign(win.Aether._liveState, delta);
}

function isCurrentRouteTrusted(): boolean {
  const win = getWin();
  if (!win) return true;
  if (typeof win.Aether?.isCurrentRouteTrusted === 'function') {
    return Boolean(win.Aether.isCurrentRouteTrusted());
  }
  return win[AE.ID_SYSTEM]?.is_trusted === true;
}

function hasUserActivation(): boolean {
  if (typeof navigator !== 'undefined' && 'userActivation' in navigator) {
    const nav = navigator as unknown as {
      userActivation?: {isActive?: boolean};
    };
    return Boolean(nav.userActivation?.isActive);
  }
  return true;
}

function resolveAppVersion(): string {
  const win = getWin();
  if (!win) return '1.0.0';
  const fromAether = win.Aether?.appVersion;
  if (typeof fromAether === 'string' && fromAether.trim().length > 0) {
    return fromAether.trim();
  }
  const fromSys = win[AE.ID_SYSTEM]?.app_version;
  if (typeof fromSys === 'string' && fromSys.trim().length > 0) {
    return fromSys.trim();
  }
  return '1.0.0';
}

function resolveLocale(): string {
  const win = getWin();
  if (win) {
    const fromSys =
      win.Aether?.sys?.locale ??
      win.Aether?._liveState?.[AE.KEY_SYS_LOCALE] ??
      win.Aether?._liveState?.sys?.locale;
    if (typeof fromSys === 'string' && fromSys.trim().length > 0) {
      return fromSys.trim();
    }
  }
  if (
    typeof navigator !== 'undefined' &&
    typeof navigator.language === 'string'
  ) {
    return navigator.language.trim();
  }
  return '';
}

function readAuthStatus(): {
  status: string;
  accountId: string | null;
  hasProvider: boolean;
} {
  const win = getWin();
  if (!win) {
    return {status: 'unknown', accountId: null, hasProvider: false};
  }
  const live = win.Aether?._liveState ?? win.Aether?.state ?? {};
  const status = String(
    live[AE.KEY_SYS_AUTH_STATUS] ?? win.Aether?.sys?.auth?.status ?? 'unknown',
  );
  const acct =
    (live[AE.KEY_SYS_AUTH_ACCOUNT] as {id?: string} | null | undefined) ??
    win.Aether?.sys?.auth?.account ??
    null;
  const accountId =
    status === 'signed_in' &&
    acct &&
    typeof acct === 'object' &&
    typeof acct.id === 'string' &&
    acct.id.length > 0
      ? acct.id
      : (win.Aether?.auth?.currentAccountId?.() ?? null);
  const hasProvider = Boolean(win.Aether?.auth?.hasProvider?.());
  return {status, accountId, hasProvider};
}

function postConfigToServiceWorker(
  reg: ServiceWorkerRegistrationLike | null,
  policy: WebNotificationsPagePolicy,
  resetDeduper = false,
): void {
  const msg = {
    type: 'aether:push_config',
    foreground: policy.foreground,
    routes: policy.routes,
    vapidPublicKey: policy.vapidPublicKey,
    resetDeduper,
  };
  const targets = [reg?.active, reg?.waiting, reg?.installing];
  for (const worker of targets) {
    if (worker && typeof worker.postMessage === 'function') {
      try {
        worker.postMessage(msg);
      } catch {}
    }
  }
  if (
    typeof navigator !== 'undefined' &&
    navigator.serviceWorker?.controller &&
    typeof navigator.serviceWorker.controller.postMessage === 'function'
  ) {
    try {
      navigator.serviceWorker.controller.postMessage(msg);
    } catch {}
  }
}

async function ensureServiceWorkerRegistration(
  policy: WebNotificationsPagePolicy,
): Promise<ServiceWorkerRegistrationLike | null> {
  if (typeof navigator === 'undefined' || !navigator.serviceWorker) {
    return null;
  }
  bindServiceWorkerMessageListener();
  if (swRegistrationCache) {
    postConfigToServiceWorker(swRegistrationCache, policy);
    return swRegistrationCache;
  }
  // The same URL the offline plugin registers (sw_url.ts): one registration.
  const swUrl = serviceWorkerScriptUrl({
    foregroundAction: policy.foreground === 'action',
  });
  const reg = (await navigator.serviceWorker.register(
    trustedScriptURL(swUrl) as string,
    {scope: serviceWorkerScope()},
  )) as unknown as ServiceWorkerRegistrationLike;
  swRegistrationCache = reg;
  postConfigToServiceWorker(reg, policy);
  return reg;
}

function encodeRegistrationBody(
  token: string,
  appVersion: string,
  locale: string,
): string {
  return JSON.stringify({
    appVersion,
    locale,
    platform: 'web',
    token,
    transport: 'webpush',
  });
}

async function sendNotificationsPost(
  endpoint: string,
  body: string,
  explicitCredential?: unknown,
): Promise<Response> {
  const win = getWin();
  const fetchFn: (
    input: RequestInfo | URL,
    init?: RequestInit & {aetherAuth?: Record<string, unknown>},
  ) => Promise<Response> =
    typeof win?.Aether?.fetch === 'function'
      ? win.Aether.fetch.bind(win.Aether)
      : (input, init) => fetch(input, init);
  const aetherAuth: Record<string, unknown> = {
    kind: 'notifications',
    trusted: true,
  };
  if (explicitCredential !== undefined) {
    aetherAuth.explicitCredential = explicitCredential;
  }
  return fetchFn(endpoint, {
    method: 'POST',
    headers: {'Content-Type': 'application/json'},
    body,
    aetherAuth,
  });
}

async function performRegister(
  token: string,
  subscription: PushSubscriptionLike | null,
  policy: WebNotificationsPagePolicy,
): Promise<string | null> {
  const endpoint = appAssetUrl(
    policy.registerEndpoint || DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
  );
  const win = getWin();
  const attachMode = Number(
    win?.Aether?.auth?.notificationEndpointAttachmentMode?.(endpoint) ?? 0,
  );
  const authState = readAuthStatus();
  if (attachMode > 0) {
    if (
      authState.status !== 'signed_in' ||
      (attachMode !== AUTH_COOKIE && !authState.hasProvider)
    ) {
      return 'unauthenticated';
    }
  }

  const appVersion = resolveAppVersion();
  const locale = resolveLocale();
  if (
    activeRegistration &&
    activeRegistration.token === token &&
    activeRegistration.accountId === authState.accountId &&
    activeRegistration.appVersion === appVersion &&
    activeRegistration.locale === locale
  ) {
    return null;
  }

  const body = encodeRegistrationBody(token, appVersion, locale);
  let res: Response;
  try {
    res = await sendNotificationsPost(endpoint, body);
  } catch {
    return 'failed';
  }
  if (res.status === 401) {
    activeRegistration = null;
    publishSysNotifications(readBrowserPermission(), false);
    return 'unauthenticated';
  }
  if (!res.ok) {
    return 'failed';
  }

  const unregisterEndpoint = appAssetUrl(
    policy.unregisterEndpoint || DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
  );
  let unregisterCred: unknown = null;
  try {
    unregisterCred =
      (await win?.Aether?.auth?.resolveCredentialForUrl?.(
        unregisterEndpoint,
        'notifications',
        true,
      )) ?? null;
  } catch {
    unregisterCred = null;
  }

  activeRegistration = {
    token,
    accountId: authState.accountId,
    appVersion,
    locale,
    unregisterCredential: unregisterCred,
    subscription,
  };
  return null;
}

async function performUnregister(
  token: string,
  appVersion: string,
  locale: string,
  policy: WebNotificationsPagePolicy,
  explicitCredential?: unknown,
): Promise<string | null> {
  const endpoint = appAssetUrl(
    policy.unregisterEndpoint || DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
  );
  const body = encodeRegistrationBody(token, appVersion, locale);
  let res: Response;
  try {
    res = await sendNotificationsPost(endpoint, body, explicitCredential);
  } catch {
    return 'failed';
  }
  if (res.status === 401) {
    return 'unauthenticated';
  }
  if (!res.ok) {
    return 'failed';
  }
  return null;
}

async function obtainPushSubscription(
  policy: WebNotificationsPagePolicy,
): Promise<{token: string; subscription: PushSubscriptionLike} | null> {
  const reg = await ensureServiceWorkerRegistration(policy);
  if (!reg || !reg.pushManager) {
    return null;
  }
  let sub = await reg.pushManager.getSubscription();
  if (!sub) {
    if (!policy.vapidPublicKey) {
      return null;
    }
    let appServerKey: Uint8Array<ArrayBuffer>;
    try {
      appServerKey = decodeVapidPublicKey(policy.vapidPublicKey);
    } catch {
      return null;
    }
    sub = await reg.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: appServerKey,
    });
  }
  if (!sub) return null;
  const token = JSON.stringify(sub.toJSON());
  if (!token || token === 'null' || token === '{}') {
    return null;
  }
  return {token, subscription: sub};
}

/** Executes a single `COMMAND_TYPE_NOTIFICATIONS` operation (`STATE_SEMANTICS.md` §25). */
export async function executeNotificationsCommand(
  params: NotificationsExecuteParams,
): Promise<void> {
  const trusted = params.trusted ?? isCurrentRouteTrusted();
  if (!trusted) return;

  const op = params.op ?? 'request_permission';
  if (op === 'request_permission') {
    const activated = params.userActivated ?? hasUserActivation();
    if (!activated) {
      await params.onError?.('user_activation_required');
      return;
    }
  }

  const policy = currentPolicy();
  if (!policy) {
    await params.onError?.('unavailable');
    return;
  }

  const errorCode = await enqueueLifecycle(async () => {
    if (op === 'request_permission') {
      if (
        typeof Notification === 'undefined' ||
        typeof Notification.requestPermission !== 'function'
      ) {
        return 'unavailable';
      }
      let result: string;
      try {
        result = await Notification.requestPermission();
      } catch {
        publishSysNotifications(
          readBrowserPermission(),
          activeRegistration !== null,
        );
        return 'failed';
      }
      const normalized =
        result === 'granted' ||
        result === 'denied' ||
        result === 'default' ||
        result === 'provisional'
          ? result
          : readBrowserPermission();
      publishSysNotifications(normalized, activeRegistration !== null);
      return normalized === 'granted' || normalized === 'provisional'
        ? null
        : 'denied';
    }

    if (op === 'register') {
      const perm = readBrowserPermission();
      publishSysNotifications(perm, activeRegistration !== null);
      if (perm !== 'granted' && perm !== 'provisional') {
        return 'denied';
      }
      let subInfo: {token: string; subscription: PushSubscriptionLike} | null;
      try {
        subInfo = await obtainPushSubscription(policy);
      } catch {
        return 'failed';
      }
      if (!subInfo) {
        return 'unavailable';
      }
      const err = await performRegister(
        subInfo.token,
        subInfo.subscription,
        policy,
      );
      if (err === null) {
        registrationDesired = true;
        publishSysNotifications(perm, true);
      }
      return err;
    }

    if (op === 'unregister') {
      registrationDesired = false;
      const perm = readBrowserPermission();
      const existing = activeRegistration;
      let token = existing?.token ?? '';
      let sub: PushSubscriptionLike | null = existing?.subscription ?? null;
      if (!token) {
        try {
          const reg = await ensureServiceWorkerRegistration(policy);
          sub = (await reg?.pushManager?.getSubscription()) ?? null;
          if (sub) {
            token = JSON.stringify(sub.toJSON());
          }
        } catch {
          sub = null;
        }
      }
      if (!token || token === 'null') {
        activeRegistration = null;
        publishSysNotifications(perm, false);
        return null;
      }
      const err = await performUnregister(
        token,
        existing?.appVersion ?? resolveAppVersion(),
        existing?.locale ?? resolveLocale(),
        policy,
      );
      if (err === null) {
        if (sub && typeof sub.unsubscribe === 'function') {
          try {
            await sub.unsubscribe();
          } catch {}
        }
        activeRegistration = null;
        publishSysNotifications(perm, false);
      }
      return err;
    }

    return 'unavailable';
  });

  if (errorCode === null) {
    await params.onSuccess?.();
  } else {
    await params.onError?.(errorCode);
  }
}

function navigateToNotificationRoute(fullRoute: string): void {
  const win = getWin();
  if (!win) return;
  if (typeof win.Aether?.navigate === 'function') {
    win.Aether.navigate(fullRoute);
    return;
  }
  if (typeof win.Aether?.router?.push === 'function') {
    win.Aether.router.push(fullRoute);
    return;
  }
  window.location.assign(fullRoute);
}

function dispatchForegroundNotification(
  rawPayload: unknown,
  policy: WebNotificationsPagePolicy,
): boolean {
  if (policy.foreground !== 'action') return false;
  if (!isCurrentRouteTrusted()) return false;
  let parsed: NotificationPayload;
  try {
    parsed = parseNotificationPayload(rawPayload);
  } catch {
    return false;
  }
  const resolved = resolveNotificationRoute(parsed, policy.routes);
  const eventPayload = {
    id: parsed.id,
    route: resolved ? resolved.route : '',
    params: resolved ? resolved.params : {},
    title: parsed.title,
    body: parsed.body,
  };
  if (typeof document === 'undefined' || typeof window === 'undefined') {
    return false;
  }
  const rootContainer = document.getElementById(AE.ID_ROOT);
  const handlerEl = (
    rootContainer?.hasAttribute(AE.ATTR_ON_NOTIFICATION)
      ? rootContainer
      : (rootContainer?.querySelector(`[${AE.ATTR_ON_NOTIFICATION}]`) ??
        document.querySelector(`[${AE.ATTR_ON_NOTIFICATION}]`))
  ) as HTMLElement | null;
  if (!handlerEl) return false;
  const actionHash = handlerEl.getAttribute(AE.ATTR_ON_NOTIFICATION);
  if (!actionHash) return false;
  const win = getWin();
  if (typeof win?.Aether?.executeAction === 'function') {
    return Boolean(
      win.Aether.executeAction(actionHash, handlerEl, eventPayload),
    );
  }
  return false;
}

function handleWarmTapPayload(
  rawPayload: unknown,
  policy: WebNotificationsPagePolicy,
): boolean {
  let parsed: NotificationPayload;
  try {
    parsed = parseNotificationPayload(rawPayload);
  } catch {
    return false;
  }
  const decision = tapDeduper.evaluateTap(parsed, policy.routes, false);
  if (decision.decision === 'warm_navigate') {
    navigateToNotificationRoute(decision.target.fullRoute);
    return true;
  }
  return false;
}

function handleTokenRotation(
  newToken: string,
  policy: WebNotificationsPagePolicy,
): void {
  const trimmed = String(newToken ?? '').trim();
  if (!trimmed || trimmed === 'null') return;
  if (!activeRegistration && !registrationDesired) return;
  void enqueueLifecycle(async () => {
    const perm = readBrowserPermission();
    if (perm !== 'granted' && perm !== 'provisional') return;
    let sub: PushSubscriptionLike | null = null;
    try {
      const reg = await ensureServiceWorkerRegistration(policy);
      sub = (await reg?.pushManager?.getSubscription()) ?? null;
    } catch {
      sub = null;
    }
    const err = await performRegister(trimmed, sub, policy);
    if (err === null) {
      publishSysNotifications(perm, true);
    }
  });
}

function onServiceWorkerMessage(event: MessageEvent): void {
  const data = event?.data;
  if (!data || typeof data !== 'object' || Array.isArray(data)) return;
  const policy = currentPolicy();
  if (!policy) return;
  const msg = data as Record<string, unknown>;
  if (msg.type === 'aether:push_click') {
    handleWarmTapPayload(msg.payload, policy);
  } else if (msg.type === 'aether:push_foreground') {
    dispatchForegroundNotification(msg.payload, policy);
  } else if (
    msg.type === 'aether:push_token_rotated' &&
    typeof msg.token === 'string'
  ) {
    handleTokenRotation(msg.token, policy);
  }
}

function bindServiceWorkerMessageListener(): void {
  if (swMessageListenerBound) return;
  if (
    typeof navigator === 'undefined' ||
    !navigator.serviceWorker ||
    typeof navigator.serviceWorker.addEventListener !== 'function'
  ) {
    return;
  }
  navigator.serviceWorker.addEventListener(
    'message',
    onServiceWorkerMessage as EventListener,
  );
  swMessageListenerBound = true;
}

function handleAccountChange(event: {
  prevAccountId: string | null;
  nextAccountId: string | null;
  credentialForOutgoingOrigin?: (url: string, kind: string) => unknown;
}): void {
  tapDeduper.clear();
  const policy = currentPolicy();
  if (policy) {
    postConfigToServiceWorker(swRegistrationCache, policy, true);
  }

  const outgoing = activeRegistration;
  const wasRegisteredOrDesired = outgoing !== null || registrationDesired;

  if (outgoing && outgoing.accountId !== event.nextAccountId) {
    const unregisterEndpoint = appAssetUrl(
      policy?.unregisterEndpoint || DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
    );
    const explicitCred =
      outgoing.unregisterCredential ??
      event.credentialForOutgoingOrigin?.(
        unregisterEndpoint,
        'notifications',
      ) ??
      null;
    activeRegistration = null;
    publishSysNotifications(readBrowserPermission(), false);
    if (policy) {
      void enqueueLifecycle(async () => {
        await performUnregister(
          outgoing.token,
          outgoing.appVersion,
          outgoing.locale,
          policy,
          explicitCred,
        );
      });
    }
  }

  if (event.nextAccountId !== null && wasRegisteredOrDesired && policy) {
    void enqueueLifecycle(async () => {
      const perm = readBrowserPermission();
      if (perm !== 'granted' && perm !== 'provisional') return;
      let subInfo: {token: string; subscription: PushSubscriptionLike} | null =
        null;
      try {
        subInfo = await obtainPushSubscription(policy);
      } catch {
        subInfo = null;
      }
      if (!subInfo) return;
      const err = await performRegister(
        subInfo.token,
        subInfo.subscription,
        policy,
      );
      if (err === null) {
        registrationDesired = true;
        publishSysNotifications(perm, true);
      }
    });
  }
}

function bindAccountChangeListener(): void {
  const win = getWin();
  if (accountListenerUnsubscribe || !win) return;
  const subscribe = win.Aether?.auth?.onAccountChange;
  if (typeof subscribe === 'function') {
    accountListenerUnsubscribe = subscribe(handleAccountChange);
  }
}

/**
 * Kernel `seedState(root)` hook (`aether.ts`): returns the read-only
 * `sys.notifications.*` snapshot without mutating the DOM `root` argument.
 */
export function seedNotificationsState(
  _root?: unknown,
): Record<string, unknown> {
  const perm = readBrowserPermission();
  const registered = activeRegistration !== null;
  publishSysNotifications(perm, registered);
  return {
    [AE.KEY_SYS_NOTIFICATIONS_PERMISSION]: perm,
    [AE.KEY_SYS_NOTIFICATIONS_REGISTERED]: registered,
  };
}

/** Initializes the Web notifications plugin and attaches `Aether.notifications._execute`. */
export function initNotifications(): void {
  const win = getWin();
  if (!win) return;
  win.Aether = win.Aether ?? {};
  win.Aether.notifications = win.Aether.notifications ?? {};
  win.Aether.notifications._execute = executeNotificationsCommand;
  bindAccountChangeListener();
  bindServiceWorkerMessageListener();

  const policy = currentPolicy();
  publishSysNotifications(readBrowserPermission(), activeRegistration !== null);
  if (policy) {
    postConfigToServiceWorker(swRegistrationCache, policy);
    if (
      typeof navigator !== 'undefined' &&
      navigator.serviceWorker?.controller
    ) {
      void ensureServiceWorkerRegistration(policy).catch(() => {});
    }
  }
}

const notificationsPlugin = {
  name: 'notifications',
  seedState: seedNotificationsState,
  init: initNotifications,
  hydrate: () => {
    bindAccountChangeListener();
    bindServiceWorkerMessageListener();
    if (policyOverride === undefined) {
      cachedPagePolicy = undefined;
    }
    const policy = currentPolicy();
    if (policy) {
      postConfigToServiceWorker(swRegistrationCache, policy);
    }
  },
  executeNotificationsCommand,
};

const bootWin = getWin();
if (bootWin) {
  bootWin.AetherPlugins = bootWin.AetherPlugins ?? {};
  bootWin.AetherPlugins.notifications = notificationsPlugin;
  if (typeof bootWin.Aether?.registerPlugin === 'function') {
    bootWin.Aether.registerPlugin('notifications', notificationsPlugin);
  }
  initNotifications();
}
