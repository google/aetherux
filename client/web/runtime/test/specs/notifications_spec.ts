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

// Web push notifications (STATE_SEMANTICS.md §24):
// 1. Conformance replay of conformance/testdata/notifications_tap_routing_corpus.json
// 2. Service Worker push, notificationclick (warm + cold), and pushsubscriptionchange
// 3. Runtime plugin permission, VAPID subscription, authenticated register/unregister,
//    account-switch outgoing-Bearer unregister -> incoming-Bearer register FIFO,
//    token rotation, read-only sys.notifications.*, useNotifications(), and
//    foreground 'action' $event dispatch with foreign-route stripping.

import {
  AUTH_BEARER,
  CredentialProvider,
  bearerCredential,
  dispatchAuthCommand,
  installAetherAuth,
  publishAuthState,
  registerCredentialProvider,
  resetAuthStateForTests,
  setAuthPolicyForTest,
} from '../../src/auth';
import {AE} from '../../src/constants';
import {installAetherFetch} from '../../src/fetch';
import {
  DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
  DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
  NotificationTapDeduper,
  decodeVapidPublicKey,
  parseNotificationPayload,
  parseNotificationsPagePolicy,
} from '../../src/notifications_routing';
import {initActions} from '../../src/plugins/actions';
import {initHooks} from '../../src/plugins/hooks';
import {
  flushNotificationsLifecycleForTests,
  initNotifications,
  resetNotificationsStateForTests,
  seedNotificationsState,
  setNotificationsPolicyForTest,
} from '../../src/plugins/notifications';
import {
  applyStateDelta,
  initStatePlugin,
  isReadOnlyNotificationsStateKey,
} from '../../src/plugins/state';
import {
  SwCacheStorage,
  SwExtendableEvent,
  SwMessageEvent,
  SwNotificationClickEvent,
  SwPushEvent,
  SwPushSubscription,
  SwPushSubscriptionChangeEvent,
  SwScope,
  SwWindowClient,
  installServiceWorker,
} from '../../src/sw';
import {readConformanceJson} from '../harness';

interface TapRoutingCorpusCase {
  id: string;
  cold_start: boolean;
  reset_deduper?: boolean;
  payload: unknown;
  expect: {
    decision: string;
    route: string;
    full_route: string;
    params?: Record<string, string>;
    title?: string;
    body?: string;
    channel?: string;
  };
}

interface TapRoutingCorpus {
  allowed_routes: string[];
  cases: TapRoutingCorpusCase[];
}

describe('notifications tap-routing conformance (notifications_tap_routing_corpus.json)', () => {
  const corpus = readConformanceJson<TapRoutingCorpus>(
    'notifications_tap_routing_corpus.json',
  );

  it('replays every corpus vector in sequence with 100% parity', () => {
    expect(corpus.cases.length).toBeGreaterThanOrEqual(10);
    const deduper = new NotificationTapDeduper();

    for (const c of corpus.cases) {
      if (c.reset_deduper) {
        deduper.clear();
      }
      const rawJson =
        typeof c.payload === 'string' ? c.payload : JSON.stringify(c.payload);
      let parsed;
      try {
        parsed = parseNotificationPayload(rawJson);
      } catch {
        expect(c.expect.decision).withContext(c.id).toBe('invalid_payload');
        continue;
      }

      if (c.expect.title !== undefined) {
        expect(parsed.title).withContext(`${c.id} title`).toBe(c.expect.title);
      }
      if (c.expect.body !== undefined) {
        expect(parsed.body).withContext(`${c.id} body`).toBe(c.expect.body);
      }
      if (c.expect.channel !== undefined) {
        expect(parsed.channel)
          .withContext(`${c.id} channel`)
          .toBe(c.expect.channel);
      }

      const outcome = deduper.evaluateTap(
        parsed,
        corpus.allowed_routes,
        c.cold_start,
      );
      expect(outcome.decision)
        .withContext(`${c.id} decision`)
        .toBe(c.expect.decision);
      if (
        outcome.decision === 'cold_start' ||
        outcome.decision === 'warm_navigate'
      ) {
        expect(outcome.target.route)
          .withContext(`${c.id} route`)
          .toBe(c.expect.route);
        expect(outcome.target.fullRoute)
          .withContext(`${c.id} full_route`)
          .toBe(c.expect.full_route);
        if (c.expect.params !== undefined) {
          expect(outcome.target.params)
            .withContext(`${c.id} params`)
            .toEqual(c.expect.params);
        }
      }
    }
  });

  it('decodes base64url VAPID public keys and parses page policies', () => {
    // 65-byte uncompressed P-256 test public key encoded as base64url without padding.
    const raw = new Uint8Array(65);
    raw[0] = 0x04;
    for (let i = 1; i < 65; i++) raw[i] = (i * 7) & 0xff;
    const b64url = Buffer.from(raw)
      .toString('base64')
      .replace(/\+/g, '-')
      .replace(/\//g, '_')
      .replace(/=+$/, '');

    const decoded = decodeVapidPublicKey(b64url);
    expect(Array.from(decoded)).toEqual(Array.from(raw));
    expect(() => decodeVapidPublicKey('')).toThrow();
    expect(() => decodeVapidPublicKey('not valid key!')).toThrow();

    const policy = parseNotificationsPagePolicy(
      JSON.stringify({
        foreground: 'action',
        vapid_public_key: b64url,
        routes: ['/', '/watch'],
      }),
    )!;
    expect(policy.registerEndpoint).toBe(
      DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
    );
    expect(policy.unregisterEndpoint).toBe(
      DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
    );
    expect(policy.foreground).toBe('action');
    expect(policy.vapidPublicKey).toBe(b64url);
    expect(policy.routes).toEqual(['/', '/watch']);
  });
});

describe('service worker runtime (/_aether/sw.js)', () => {
  function createMockCacheStorage(): SwCacheStorage {
    const store = new Map<string, Map<string, string>>();
    return {
      open: async (cacheName: string) => {
        let bucket = store.get(cacheName);
        if (!bucket) {
          bucket = new Map();
          store.set(cacheName, bucket);
        }
        return {
          match: async (req: string) => {
            const val = bucket!.get(req);
            if (val === undefined) return undefined;
            return {text: async () => val};
          },
          put: async (req: string, res: Response) => {
            bucket!.set(req, await res.text());
          },
        };
      },
    };
  }

  function createMockSw(
    href = 'https://app.example/_aether/sw.js',
    caches?: SwCacheStorage,
  ) {
    const listeners = new Map<string, Array<(ev: unknown) => void>>();
    const shownNotifications: Array<{
      title: string;
      options: {body?: string; tag?: string; data?: unknown} | undefined;
    }> = [];
    const openedUrls: string[] = [];
    let clientsList: SwWindowClient[] = [];
    let subscribedOptions: {
      userVisibleOnly: boolean;
      applicationServerKey?: BufferSource | null;
    } | null = null;
    const nextSubJson: unknown = {
      endpoint: 'https://push.example/sub_rotated',
      keys: {p256dh: 'k1', auth: 'a1'},
    };

    const sw: SwScope = {
      location: {href, origin: new URL(href).origin},
      caches,
      skipWaiting: async () => {},
      clients: {
        claim: async () => {},
        matchAll: async () => clientsList,
        openWindow: async (url: string) => {
          openedUrls.push(url);
          return null;
        },
      },
      registration: {
        pushManager: {
          subscribe: async (opts) => {
            subscribedOptions = opts;
            return {
              toJSON: () => nextSubJson,
            } as SwPushSubscription;
          },
        },
        showNotification: async (title, options) => {
          shownNotifications.push({title, options});
        },
      },
      addEventListener: (type: string, cb: (ev: never) => void) => {
        const arr = listeners.get(type) ?? [];
        arr.push(cb as (ev: unknown) => void);
        listeners.set(type, arr);
      },
    };

    const ctrl = installServiceWorker(sw);

    async function dispatchExtendable<T extends SwExtendableEvent>(
      type: string,
      event: Omit<T, 'waitUntil'>,
    ): Promise<void> {
      const pending: Array<Promise<unknown>> = [];
      const fullEvent = {
        ...event,
        waitUntil(p: Promise<unknown>) {
          pending.push(p);
        },
      };
      for (const cb of listeners.get(type) ?? []) {
        cb(fullEvent);
      }
      await Promise.all(pending);
    }

    return {
      ctrl,
      shownNotifications,
      openedUrls,
      getSubscribedOptions: () => subscribedOptions,
      setClients: (c: SwWindowClient[]) => {
        clientsList = c;
      },
      dispatchExtendable,
    };
  }

  it('shows OS notification in banner mode and routes cold/warm clicks safely', async () => {
    const h = createMockSw();
    await h.dispatchExtendable<SwMessageEvent>('message', {
      data: {
        type: 'aether:push_config',
        foreground: 'banner',
        routes: ['/', '/watch'],
        vapidPublicKey: 'BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFg',
      },
    });

    await h.dispatchExtendable<SwPushEvent>('push', {
      data: {
        text: () =>
          JSON.stringify({
            title: 'New video',
            body: 'Tap to watch',
            aether: {
              id: 'n_sw_1',
              route: '/watch',
              params: {v: 'abc123'},
              channel: 'uploads',
            },
          }),
        json: () => ({}),
      },
    });

    expect(h.shownNotifications.length).toBe(1);
    expect(h.shownNotifications[0].title).toBe('New video');
    expect(h.shownNotifications[0].options?.tag).toBe('n_sw_1');

    // Cold click (no open window client) -> opens `/watch?v=abc123`.
    let closed = false;
    await h.dispatchExtendable<SwNotificationClickEvent>('notificationclick', {
      notification: {
        title: 'New video',
        body: 'Tap to watch',
        data: h.shownNotifications[0].options?.data,
        close: () => {
          closed = true;
        },
      },
    });
    expect(closed).toBeTrue();
    expect(h.openedUrls).toEqual(['/watch?v=abc123']);

    // Duplicate cold click on same `n_sw_1` id is ignored.
    await h.dispatchExtendable<SwNotificationClickEvent>('notificationclick', {
      notification: {
        data: h.shownNotifications[0].options?.data,
        close: () => {},
      },
    });
    expect(h.openedUrls).toEqual(['/watch?v=abc123']);

    // Foreign / unlisted route is ignored on cold click.
    await h.dispatchExtendable<SwNotificationClickEvent>('notificationclick', {
      notification: {
        data: {
          aether: {id: 'n_foreign', route: '/admin/secret'},
        },
        close: () => {},
      },
    });
    expect(h.openedUrls).toEqual(['/watch?v=abc123']);

    // Warm click (same-origin window client open) -> focuses client and posts `aether:push_click`.
    const posted: Array<Record<string, unknown>> = [];
    let focusedCount = 0;
    const warmClient: SwWindowClient = {
      url: 'https://app.example/',
      visibilityState: 'visible',
      focused: true,
      async focus() {
        focusedCount++;
        return warmClient;
      },
      postMessage: (msg: unknown) => {
        posted.push(msg as Record<string, unknown>);
      },
    };
    h.setClients([warmClient]);

    await h.dispatchExtendable<SwNotificationClickEvent>('notificationclick', {
      notification: {
        data: {
          title: 'Warm tap',
          body: 'Open watch',
          aether: {id: 'n_warm_1', route: '/watch', params: {v: 'warm99'}},
        },
        close: () => {},
      },
    });
    expect(focusedCount).toBe(1);
    expect(h.openedUrls.length).toBe(1);
    expect(posted.length).toBe(1);
    expect(posted[0].type).toBe('aether:push_click');
    expect((posted[0].payload as Record<string, unknown>).id).toBe('n_warm_1');
  });

  it('delivers foreground action without banner when a visible client is open, and falls back to banner when hidden', async () => {
    const h = createMockSw('https://app.example/_aether/sw.js?fg=action');
    const posted: Array<Record<string, unknown>> = [];
    h.setClients([
      {
        url: 'https://app.example/feed',
        visibilityState: 'visible',
        focused: false,
        postMessage: (msg: unknown) => {
          posted.push(msg as Record<string, unknown>);
        },
      },
    ]);

    await h.dispatchExtendable<SwPushEvent>('push', {
      data: {
        text: () =>
          JSON.stringify({
            title: 'Live now',
            body: 'Stream started',
            aether: {id: 'n_fg_1', route: '/watch', params: {v: 'live1'}},
          }),
        json: () => ({}),
      },
    });
    expect(h.shownNotifications.length).toBe(0);
    expect(posted.length).toBe(1);
    expect(posted[0].type).toBe('aether:push_foreground');

    // Hidden client only -> displays OS notification banner instead.
    h.setClients([
      {
        url: 'https://app.example/feed',
        visibilityState: 'hidden',
        focused: false,
        postMessage: (msg: unknown) => {
          posted.push(msg as Record<string, unknown>);
        },
      },
    ]);
    await h.dispatchExtendable<SwPushEvent>('push', {
      data: {
        text: () =>
          JSON.stringify({
            title: 'Background alert',
            body: 'Tab hidden',
            aether: {id: 'n_bg_1', route: '/watch'},
          }),
        json: () => ({}),
      },
    });
    expect(h.shownNotifications.length).toBe(1);
    expect(h.shownNotifications[0].title).toBe('Background alert');
  });

  it('re-subscribes on pushsubscriptionchange and posts aether:push_token_rotated', async () => {
    const h = createMockSw();
    const rawKey = new Uint8Array(65);
    rawKey[0] = 0x04;
    const vapid = Buffer.from(rawKey)
      .toString('base64')
      .replace(/\+/g, '-')
      .replace(/\//g, '_')
      .replace(/=+$/, '');
    await h.dispatchExtendable<SwMessageEvent>('message', {
      data: {
        type: 'aether:push_config',
        foreground: 'banner',
        routes: ['/'],
        vapidPublicKey: vapid,
      },
    });

    const posted: Array<Record<string, unknown>> = [];
    h.setClients([
      {
        url: 'https://app.example/',
        visibilityState: 'visible',
        postMessage: (msg: unknown) => {
          posted.push(msg as Record<string, unknown>);
        },
      },
    ]);

    await h.dispatchExtendable<SwPushSubscriptionChangeEvent>(
      'pushsubscriptionchange',
      {
        oldSubscription: null,
        newSubscription: null,
      },
    );
    expect(h.getSubscribedOptions()?.userVisibleOnly).toBeTrue();
    expect(posted.length).toBe(1);
    expect(posted[0].type).toBe('aether:push_token_rotated');
    expect(String(posted[0].token)).toContain('sub_rotated');
  });

  it('persists route table across cold Service Worker restarts and fails closed without config', async () => {
    // 1. Brand-new cold SW with no stored config fails closed on cold click.
    const unconfiguredSw = createMockSw();
    await unconfiguredSw.dispatchExtendable<SwNotificationClickEvent>(
      'notificationclick',
      {
        notification: {
          data: {aether: {id: 'n_unconf', route: '/watch', params: {v: 'x'}}},
          close: () => {},
        },
      },
    );
    expect(unconfiguredSw.openedUrls).toEqual([]);

    // 2. First SW lifetime receives `aether:push_config` and persists it to Cache Storage.
    const sharedCaches = createMockCacheStorage();
    const firstWorker = createMockSw(
      'https://app.example/_aether/sw.js',
      sharedCaches,
    );
    await firstWorker.dispatchExtendable<SwMessageEvent>('message', {
      data: {
        type: 'aether:push_config',
        foreground: 'banner',
        routes: ['/', '/watch'],
        vapidPublicKey: '',
      },
    });

    // 3. Browser terminates SW and wakes a fresh SW instance cold on `notificationclick`.
    const coldRestartedWorker = createMockSw(
      'https://app.example/_aether/sw.js',
      sharedCaches,
    );
    await coldRestartedWorker.dispatchExtendable<SwNotificationClickEvent>(
      'notificationclick',
      {
        notification: {
          data: {
            aether: {id: 'n_cold_bad', route: '/admin/secret'},
          },
          close: () => {},
        },
      },
    );
    expect(coldRestartedWorker.openedUrls).toEqual([]);

    await coldRestartedWorker.dispatchExtendable<SwNotificationClickEvent>(
      'notificationclick',
      {
        notification: {
          data: {
            aether: {id: 'n_cold_ok', route: '/watch', params: {v: 'restored'}},
          },
          close: () => {},
        },
      },
    );
    expect(coldRestartedWorker.openedUrls).toEqual(['/watch?v=restored']);
  });
});

interface TestGlobal {
  window: {
    Aether: {
      _liveState: Record<string, unknown>;
      notifications: {
        _dispatch: (p: Record<string, unknown>) => Promise<void>;
        requestPermission: (opts?: Record<string, unknown>) => Promise<void>;
        register: (opts?: Record<string, unknown>) => Promise<void>;
        unregister: (opts?: Record<string, unknown>) => Promise<void>;
      };
    };
    AetherPlugins: Record<string, unknown>;
    __ae_expr_manifest: Record<
      string,
      (
        state: unknown,
        scope: unknown,
        aether: unknown,
        event: unknown,
      ) => unknown
    >;
    useNotifications: () => {
      permission: string;
      registered: boolean;
      requestPermission: () => Promise<void>;
      register: () => Promise<void>;
      unregister: () => Promise<void>;
    };
  };
  fetch: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
  __testMocks?: {
    setPermission: (p: string) => void;
    setNextPermissionResult: (p: string) => void;
    setUserActivated: (v: boolean) => void;
    setRouteTrusted: (v: boolean) => void;
    setRootActionHash: (h: string | null) => void;
    getUnsubscribedCount: () => number;
    getRegisteredSwUrls: () => string[];
    getNavigatedRoutes: () => string[];
    emitSwMessage: (data: unknown) => void;
    rootChildren: unknown[];
  };
  [key: string]: unknown;
}

describe('notifications web runtime plugin', () => {
  const g = globalThis as unknown as TestGlobal;
  let savedDescriptors: Record<string, PropertyDescriptor | undefined> = {};

  function setGlobal(key: string, value: unknown): void {
    Object.defineProperty(g, key, {
      value,
      configurable: true,
      writable: true,
    });
  }

  const rawVapidBytes = new Uint8Array(65);
  rawVapidBytes[0] = 0x04;
  for (let i = 1; i < 65; i++) rawVapidBytes[i] = i;
  const TEST_VAPID_KEY = Buffer.from(rawVapidBytes)
    .toString('base64')
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');

  beforeEach(async () => {
    savedDescriptors = {
      window: Object.getOwnPropertyDescriptor(g, 'window'),
      document: Object.getOwnPropertyDescriptor(g, 'document'),
      location: Object.getOwnPropertyDescriptor(g, 'location'),
      navigator: Object.getOwnPropertyDescriptor(g, 'navigator'),
      Notification: Object.getOwnPropertyDescriptor(g, 'Notification'),
      fetch: Object.getOwnPropertyDescriptor(g, 'fetch'),
    };

    const swListeners = new Map<string, Array<(ev: unknown) => void>>();
    let currentSubscription: {
      toJSON: () => unknown;
      unsubscribe: () => Promise<boolean>;
    } | null = null;
    let unsubscribedCount = 0;
    const registeredSwUrls: string[] = [];

    const mockSwRegistration = {
      active: {postMessage: () => {}},
      pushManager: {
        getSubscription: async () => currentSubscription,
        subscribe: async (_opts: unknown) => {
          currentSubscription = {
            toJSON: () => ({
              endpoint: 'https://push.example/sub_1',
              keys: {p256dh: 'p256_1', auth: 'auth_1'},
            }),
            unsubscribe: async () => {
              unsubscribedCount++;
              currentSubscription = null;
              return true;
            },
          };
          return currentSubscription;
        },
      },
    };

    let mockPermission = 'default';
    let nextRequestPermissionResult = 'granted';
    let userActivated = true;
    let routeTrusted = true;
    const navigatedRoutes: string[] = [];
    const rootChildren: unknown[] = [];
    let rootActionHash: string | null = null;

    const mockRootEl = {
      hasAttribute: (attr: string) =>
        attr === AE.ATTR_ON_NOTIFICATION && rootActionHash !== null,
      getAttribute: (attr: string) =>
        attr === AE.ATTR_ON_NOTIFICATION ? rootActionHash : null,
      querySelector: () => null,
    };

    const mockLocation = {
      href: 'https://app.example/',
      origin: 'https://app.example',
      assign: (u: string) => navigatedRoutes.push(u),
    };
    const mockDocument = {
      baseURI: 'https://app.example/',
      getElementById: (id: string) => (id === AE.ID_ROOT ? mockRootEl : null),
      querySelector: () => (rootActionHash ? mockRootEl : null),
    };
    const mockNavigator = {
      language: 'en-US',
      get userActivation() {
        return {isActive: userActivated};
      },
      serviceWorker: {
        controller: null,
        register: async (url: string) => {
          registeredSwUrls.push(String(url));
          return mockSwRegistration;
        },
        addEventListener: (type: string, cb: (ev: unknown) => void) => {
          const arr = swListeners.get(type) ?? [];
          arr.push(cb);
          swListeners.set(type, arr);
        },
        removeEventListener: (type: string, cb: (ev: unknown) => void) => {
          const arr = swListeners.get(type) ?? [];
          const idx = arr.indexOf(cb);
          if (idx >= 0) arr.splice(idx, 1);
        },
      },
    };
    const mockNotification = {
      get permission() {
        return mockPermission;
      },
      requestPermission: async () => {
        mockPermission = nextRequestPermissionResult;
        return mockPermission;
      },
    };

    setGlobal('location', mockLocation);
    setGlobal('document', mockDocument);
    setGlobal('navigator', mockNavigator);
    setGlobal('Notification', mockNotification);

    setGlobal('window', {
      location: mockLocation,
      navigator: mockNavigator,
      document: mockDocument,
      Aether: {
        appVersion: '2.4.0',
        isCurrentRouteTrusted: () => routeTrusted,
        navigate: (r: string) => {
          navigatedRoutes.push(r);
        },
        sys: {locale: 'en-US'},
        _liveState: {},
        state: {},
      },
      AetherPlugins: {},
      __ae_expr_manifest: {},
      [AE.ID_SYSTEM]: {is_trusted: true, app_version: '2.4.0'},
    });

    g.__testMocks = {
      setPermission: (p: string) => {
        mockPermission = p;
      },
      setNextPermissionResult: (p: string) => {
        nextRequestPermissionResult = p;
      },
      setUserActivated: (v: boolean) => {
        userActivated = v;
      },
      setRouteTrusted: (v: boolean) => {
        routeTrusted = v;
      },
      setRootActionHash: (h: string | null) => {
        rootActionHash = h;
      },
      getUnsubscribedCount: () => unsubscribedCount,
      getRegisteredSwUrls: () => registeredSwUrls,
      getNavigatedRoutes: () => navigatedRoutes,
      emitSwMessage: (data: unknown) => {
        for (const cb of swListeners.get('message') ?? []) {
          cb({data});
        }
      },
      rootChildren,
    };

    resetAuthStateForTests();
    await resetNotificationsStateForTests();
    initStatePlugin();
    g.window.AetherPlugins.state = {applyStateDelta};
    installAetherAuth();
    installAetherFetch();
    initActions();
    initNotifications();
    const domRootSentinel: Record<string, unknown> = {nodeType: 1};
    const seededDelta = seedNotificationsState(domRootSentinel);
    expect(seededDelta).toEqual({
      [AE.KEY_SYS_NOTIFICATIONS_PERMISSION]: 'default',
      [AE.KEY_SYS_NOTIFICATIONS_REGISTERED]: false,
    });
    expect(
      Object.prototype.hasOwnProperty.call(
        domRootSentinel,
        AE.KEY_SYS_NOTIFICATIONS_PERMISSION,
      ),
    ).toBeFalse();
    initHooks();

    setNotificationsPolicyForTest({
      registerEndpoint: DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
      unregisterEndpoint: DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
      foreground: 'banner',
      vapidPublicKey: TEST_VAPID_KEY,
      routes: ['/', '/watch', '/channel/:handle'],
    });
  });

  afterEach(async () => {
    await resetNotificationsStateForTests();
    setNotificationsPolicyForTest(undefined);
    setAuthPolicyForTest(undefined);
    registerCredentialProvider(null);
    resetAuthStateForTests();
    delete g.__testMocks;
    for (const [k, desc] of Object.entries(savedDescriptors)) {
      if (desc === undefined) delete g[k];
      else Object.defineProperty(g, k, desc);
    }
  });

  it('protects sys.notifications.* as read-only from app state writes and exposes useNotifications()', () => {
    expect(
      isReadOnlyNotificationsStateKey(AE.KEY_SYS_NOTIFICATIONS_PERMISSION),
    ).toBeTrue();
    expect(
      isReadOnlyNotificationsStateKey(AE.KEY_SYS_NOTIFICATIONS_REGISTERED),
    ).toBeTrue();

    applyStateDelta({
      [AE.KEY_SYS_NOTIFICATIONS_PERMISSION]: 'granted',
      [AE.KEY_SYS_NOTIFICATIONS_REGISTERED]: true,
    });
    expect(
      g.window.Aether._liveState[AE.KEY_SYS_NOTIFICATIONS_PERMISSION],
    ).toBe('default');
    expect(
      g.window.Aether._liveState[AE.KEY_SYS_NOTIFICATIONS_REGISTERED],
    ).toBeFalse();

    const hookSnap = g.window.useNotifications();
    expect(hookSnap.permission).toBe('default');
    expect(hookSnap.registered).toBeFalse();
    expect(typeof hookSnap.requestPermission).toBe('function');
    expect(typeof hookSnap.register).toBe('function');
    expect(typeof hookSnap.unregister).toBe('function');
  });

  it('enforces trusted route and user activation on requestPermission, then registers and unregisters', async () => {
    const requests: Array<{
      url: string;
      headers: Record<string, string>;
      body: Record<string, unknown> | null;
    }> = [];
    g.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
      const hdrs: Record<string, string> = {};
      new Headers(init?.headers).forEach((v, k) => {
        hdrs[k.toLowerCase()] = v;
      });
      requests.push({
        url: String(input),
        headers: hdrs,
        body: init?.body
          ? (JSON.parse(String(init.body)) as Record<string, unknown>)
          : null,
      });
      return new Response('{}', {status: 200});
    };

    // 1. Untrusted route silently drops notifications commands.
    g.__testMocks!.setRouteTrusted(false);
    let untrustedCalled = false;
    await g.window.Aether.notifications._dispatch({
      op: 'request_permission',
      onSuccess: () => {
        untrustedCalled = true;
      },
      onError: () => {
        untrustedCalled = true;
      },
    });
    expect(untrustedCalled).toBeFalse();
    g.__testMocks!.setRouteTrusted(true);

    // 2. Missing transient user activation fails with `user_activation_required`.
    g.__testMocks!.setUserActivated(false);
    let errCode = '';
    await g.window.Aether.notifications.requestPermission({
      onError: (e: {error: string}) => {
        errCode = e.error;
      },
    });
    expect(errCode).toBe('user_activation_required');
    g.__testMocks!.setUserActivated(true);

    // 3. Grant permission -> updates `sys.notifications.permission`.
    g.__testMocks!.setNextPermissionResult('granted');
    await g.window.Aether.notifications.requestPermission();
    expect(g.window.useNotifications().permission).toBe('granted');

    // 3b. Missing `vapidPublicKey` fails `register()` with `'unavailable'`.
    setNotificationsPolicyForTest({
      registerEndpoint: DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
      unregisterEndpoint: DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
      foreground: 'banner',
      vapidPublicKey: '',
      routes: ['/', '/watch'],
    });
    errCode = '';
    await g.window.Aether.notifications.register({
      onError: (e: {error: string}) => {
        errCode = e.error;
      },
    });
    expect(errCode).toBe('unavailable');
    setNotificationsPolicyForTest({
      registerEndpoint: DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
      unregisterEndpoint: DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
      foreground: 'banner',
      vapidPublicKey: TEST_VAPID_KEY,
      routes: ['/', '/watch', '/channel/:handle'],
    });

    // 4. Register -> registers `/_aether/sw.js`, subscribes PushManager, POSTs to v1 endpoint.
    await g.window.Aether.notifications.register();
    expect(g.window.useNotifications().registered).toBeTrue();
    expect(g.__testMocks!.getRegisteredSwUrls()).toEqual(['/_aether/sw.js']);
    expect(requests.length).toBe(1);
    expect(requests[0].url).toBe('/_aether/api/v1/push/register');
    expect(requests[0].body).toEqual({
      appVersion: '2.4.0',
      locale: 'en-US',
      platform: 'web',
      token: JSON.stringify({
        endpoint: 'https://push.example/sub_1',
        keys: {p256dh: 'p256_1', auth: 'auth_1'},
      }),
      transport: 'webpush',
    });

    // 5. Unregister -> POSTs to v1 unregister endpoint and unsubscribes PushSubscription.
    await g.window.Aether.notifications.unregister();
    expect(g.window.useNotifications().registered).toBeFalse();
    expect(g.__testMocks!.getUnsubscribedCount()).toBe(1);
    expect(requests.length).toBe(2);
    expect(requests[1].url).toBe('/_aether/api/v1/push/unregister');
  });

  it('unregisters outgoing account with outgoing Bearer token then registers incoming account in FIFO order', async () => {
    setAuthPolicyForTest({mode: AUTH_BEARER, origins: []});
    let currentAccount = {
      id: 'acct_a',
      displayName: 'Alice',
      email: 'alice@example.com',
      avatarUrl: null,
    };
    const tokensByAccount: Record<string, string> = {
      acct_a: 'tok_alice_secret',
      acct_b: 'tok_bob_secret',
    };
    const provider: CredentialProvider = {
      credentialFor: () => bearerCredential(tokensByAccount[currentAccount.id]),
      currentAccount: () => currentAccount,
      accounts: () => [currentAccount],
      switchAccount: async (accountId: string) => {
        currentAccount = {
          id: accountId,
          displayName: 'Bob',
          email: 'bob@example.com',
          avatarUrl: null,
        };
        return currentAccount;
      },
    };
    registerCredentialProvider(provider);
    publishAuthState({
      status: 'signed_in',
      account: currentAccount,
      accounts: [currentAccount],
    });

    const calls: Array<{
      url: string;
      auth: string | undefined;
      body: Record<string, unknown> | null;
    }> = [];
    g.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
      const hdrs = new Headers(init?.headers);
      calls.push({
        url: String(input),
        auth: hdrs.get('authorization') ?? undefined,
        body: init?.body
          ? (JSON.parse(String(init.body)) as Record<string, unknown>)
          : null,
      });
      return new Response('{}', {status: 200});
    };

    g.__testMocks!.setPermission('granted');
    await g.window.Aether.notifications.register();
    expect(calls.length).toBe(1);
    expect(calls[0].url).toBe('/_aether/api/v1/push/register');
    expect(calls[0].auth).toBe('Bearer tok_alice_secret');
    expect(g.window.useNotifications().registered).toBeTrue();

    // Tap notification `n_dup` before switching accounts; account switch must clear deduper!
    g.__testMocks!.emitSwMessage({
      type: 'aether:push_click',
      payload: {aether: {id: 'n_dup', route: '/watch', params: {v: 'first'}}},
    });
    expect(g.__testMocks!.getNavigatedRoutes()).toEqual(['/watch?v=first']);

    // Switch from Alice -> Bob via `dispatchAuthCommand` (which clears cached credentials first).
    await dispatchAuthCommand({
      op: 'switch_account',
      accountId: 'acct_b',
      trusted: true,
      userActivated: true,
    });
    await flushNotificationsLifecycleForTests();

    expect(calls.length).toBe(3);
    expect(calls[1].url).toBe('/_aether/api/v1/push/unregister');
    expect(calls[1].auth).toBe('Bearer tok_alice_secret');
    expect(calls[2].url).toBe('/_aether/api/v1/push/register');
    expect(calls[2].auth).toBe('Bearer tok_bob_secret');
    expect(g.window.useNotifications().registered).toBeTrue();

    // Re-tapping `n_dup` under Bob succeeds because the deduper was reset on account switch.
    g.__testMocks!.emitSwMessage({
      type: 'aether:push_click',
      payload: {aether: {id: 'n_dup', route: '/watch', params: {v: 'second'}}},
    });
    expect(g.__testMocks!.getNavigatedRoutes()).toEqual([
      '/watch?v=first',
      '/watch?v=second',
    ]);

    // Token rotation from SW (`aether:push_token_rotated`) re-POSTs registration with Bob's token.
    g.__testMocks!.emitSwMessage({
      type: 'aether:push_token_rotated',
      token: JSON.stringify({endpoint: 'https://push.example/sub_new_2'}),
    });
    await flushNotificationsLifecycleForTests();
    expect(calls.length).toBe(4);
    expect(calls[3].url).toBe('/_aether/api/v1/push/register');
    expect(calls[3].auth).toBe('Bearer tok_bob_secret');
    expect(String(calls[3].body?.token)).toContain('sub_new_2');
  });

  it('dispatches foreground action $event on #ae-root and strips foreign routes', () => {
    setNotificationsPolicyForTest({
      registerEndpoint: DEFAULT_NOTIFICATIONS_REGISTER_ENDPOINT,
      unregisterEndpoint: DEFAULT_NOTIFICATIONS_UNREGISTER_ENDPOINT,
      foreground: 'action',
      vapidPublicKey: TEST_VAPID_KEY,
      routes: ['/', '/watch'],
    });
    g.__testMocks!.setRootActionHash('notif_hash_1');
    const receivedEvents: unknown[] = [];
    g.window.__ae_expr_manifest['notif_hash_1'] = (
      _state: unknown,
      _scope: unknown,
      _aether: unknown,
      event: unknown,
    ) => {
      receivedEvents.push(event);
    };

    // Valid app route -> preserved in `$event`.
    g.__testMocks!.emitSwMessage({
      type: 'aether:push_foreground',
      payload: {
        title: 'New comment',
        body: 'Nice video!',
        aether: {id: 'n_fg_ok', route: '/watch', params: {v: 'vid42'}},
      },
    });
    expect(receivedEvents.length).toBe(1);
    expect(receivedEvents[0]).toEqual({
      id: 'n_fg_ok',
      route: '/watch',
      params: {v: 'vid42'},
      title: 'New comment',
      body: 'Nice video!',
    });

    // Foreign unlisted route -> stripped to `{ route: '', params: {} }` before reaching handler.
    g.__testMocks!.emitSwMessage({
      type: 'aether:push_foreground',
      payload: {
        title: 'System notice',
        body: 'Maintenance tonight',
        aether: {
          id: 'n_fg_foreign',
          route: '/internal/secret',
          params: {leak: '1'},
        },
      },
    });
    expect(receivedEvents.length).toBe(2);
    expect(receivedEvents[1]).toEqual({
      id: 'n_fg_foreign',
      route: '',
      params: {},
      title: 'System notice',
      body: 'Maintenance tonight',
    });
  });
});
