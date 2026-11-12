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

// The web credential provider (STATE_SEMANTICS.md §22): the attachment rule
// against conformance/testdata/auth_attachment_corpus.json (the corpus
// `aether_common::auth` runs for Android and iOS), and one refresh and retry
// on a 401.

import {
  AuthPolicy,
  AuthRequestKind,
  AuthSnapshot,
  CookieCredentialProvider,
  Credential,
  OidcCredentialProvider,
  attachment,
  bearerCredential,
  dispatchAuthCommand,
  getActiveStorageNamespace,
  installAetherAuth,
  markAuthSignedOut,
  parsePolicy,
  pkceCodeChallengeS256,
  publishAuthState,
  registerCredentialProvider,
  resetAuthStateForTests,
  sendWithCredentials,
  setAuthPolicyForTest,
} from '../../src/auth';
import {initEntities, normalizedEntityStore} from '../../src/plugins/entities';
import {initHooks} from '../../src/plugins/hooks';
import {
  applyStateDelta,
  createStateProxy,
  initStatePlugin,
  isReadOnlyAuthStateKey,
} from '../../src/plugins/state';
import {readConformanceJson} from '../harness';

interface CorpusCheck {
  kind: AuthRequestKind;
  url: string;
  endpoint_auth?: string;
  trusted?: boolean;
  expect: string;
}

interface CorpusCase {
  name: string;
  app_origin?: string;
  expect_policy?: {mode: string; origins: string[]};
  checks?: CorpusCheck[];
  expect_error?: string;
}

const KINDS = ['none', 'cookie', 'bearer', 'session'];

describe('auth attachment corpus (conformance/testdata/auth_attachment_corpus.json)', () => {
  const corpus = readConformanceJson<{cases: CorpusCase[]}>(
    'auth_attachment_corpus.json',
  );

  it('has cases', () => {
    expect(corpus.cases.length).toBeGreaterThanOrEqual(6);
  });

  for (const c of corpus.cases) {
    if (c.expect_error) continue;
    it(c.name, () => {
      const policy = parsePolicy(JSON.stringify(c.expect_policy))!;
      for (const check of c.checks ?? []) {
        const got = attachment(
          policy,
          check.kind,
          check.url,
          c.app_origin ?? '',
          KINDS.indexOf(check.endpoint_auth ?? 'none'),
          check.trusted ?? true,
        );
        expect(KINDS[got])
          .withContext(`${c.name}: ${JSON.stringify(check)}`)
          .toBe(check.expect);
      }
    });
  }
});

describe('sendWithCredentials', () => {
  const policy: AuthPolicy = {mode: 2, origins: ['https://api.example.com']};
  let asked: number;
  let refreshes: number;

  beforeEach(() => {
    asked = 0;
    refreshes = 0;
    setAuthPolicyForTest(policy);
    registerCredentialProvider({
      credentialFor: () => {
        asked++;
        return {headers: {Authorization: 'Bearer old'}};
      },
      refresh: (_req, _rejected: Credential) => {
        refreshes++;
        return {headers: {Authorization: 'Bearer new'}};
      },
    });
  });

  afterEach(() => {
    registerCredentialProvider(null);
    setAuthPolicyForTest(undefined);
  });

  /** Sends `url`, answering with `codes` in turn; the `Authorization` sent each time. */
  async function send(
    url: string,
    codes: number[],
    kind: AuthRequestKind = 'route',
    trusted = true,
    endpointAuth = 0,
  ): Promise<Array<string | null>> {
    const sent: Array<string | null> = [];
    await sendWithCredentials(
      async (_input, init) => {
        sent.push(new Headers(init.headers ?? undefined).get('Authorization'));
        return new Response('', {status: codes[sent.length - 1]});
      },
      url,
      {},
      {kind, trusted, endpointAuth},
    );
    return sent;
  }

  it('attaches the bearer token and retries once on a 401', async () => {
    expect(await send('https://api.example.com/feed', [401, 200])).toEqual([
      'Bearer old',
      'Bearer new',
    ]);
    expect(refreshes).toBe(1);
    // The refreshed credential is cached.
    expect(await send('https://api.example.com/home', [200])).toEqual([
      'Bearer new',
    ]);
    expect(asked).toBe(1);
  });

  it('takes a second 401 as the answer', async () => {
    expect((await send('https://api.example.com/x', [401, 401])).length).toBe(
      2,
    );
    expect(refreshes).toBe(1);
  });

  it('never sends credentials to foreign origins or for untrusted actions', async () => {
    expect(await send('https://evil.example/x', [401])).toEqual([null]);
    expect(
      await send(
        'https://api.example.com/pay',
        [200],
        'server_action',
        false,
        2,
      ),
    ).toEqual([null]);
    expect(
      await send('https://api.example.com/img.png', [200], 'media'),
    ).toEqual([null]);
    expect(refreshes).toBe(0);
  });

  it('sends nothing without a policy or a provider', async () => {
    setAuthPolicyForTest(null);
    expect(await send('https://api.example.com/x', [200])).toEqual([null]);
    setAuthPolicyForTest(policy);
    registerCredentialProvider(null);
    expect(await send('https://api.example.com/x', [200])).toEqual([null]);
  });
});

describe('sys.auth.* state keys and COMMAND_TYPE_AUTH dispatch', () => {
  const win = globalThis as any;
  let installedWindow = false;

  beforeEach(() => {
    if (typeof (globalThis as any).window === 'undefined') {
      (globalThis as any).window = globalThis;
      installedWindow = true;
    }
    resetAuthStateForTests();
    if (typeof localStorage !== 'undefined') localStorage.clear();
    if (typeof sessionStorage !== 'undefined') sessionStorage.clear();
    win.Aether = {
      _liveState: {},
      sys: {},
    };
    initStatePlugin();
    initEntities();
    normalizedEntityStore.clear();
    win.Aether.state = createStateProxy(win.Aether._liveState);
  });

  afterEach(() => {
    registerCredentialProvider(null);
    resetAuthStateForTests();
    normalizedEntityStore.clear();
    if (typeof localStorage !== 'undefined') localStorage.clear();
    if (typeof sessionStorage !== 'undefined') sessionStorage.clear();
    if (installedWindow) {
      delete (globalThis as any).window;
      installedWindow = false;
    }
  });

  it('publishes sys.auth.* and rejects external writes', () => {
    expect(isReadOnlyAuthStateKey('sys.auth')).toBeTrue();
    expect(isReadOnlyAuthStateKey('sys.auth.status')).toBeTrue();
    expect(isReadOnlyAuthStateKey('state.sys.auth.account')).toBeTrue();
    expect(isReadOnlyAuthStateKey('sys.theme')).toBeFalse();

    publishAuthState({
      status: 'signed_in',
      account: {
        id: 'acct-1',
        displayName: 'Ada Lovelace',
        email: 'ada@example.com',
        avatarUrl: 'https://example.com/ada.png',
      },
      accounts: [
        {
          id: 'acct-1',
          displayName: 'Ada Lovelace',
          email: 'ada@example.com',
          avatarUrl: 'https://example.com/ada.png',
        },
      ],
    });

    expect(win.Aether._liveState['sys.auth.status']).toBe('signed_in');
    expect(win.Aether.sys.auth.status).toBe('signed_in');
    expect(win.Aether.sys.auth.account.displayName).toBe('Ada Lovelace');

    // Script proxy writes and unprivileged deltas are ignored.
    win.Aether.state['sys.auth.status'] = 'signed_out';
    win.Aether.state.sys.auth.status = 'signed_out';
    applyStateDelta({'sys.auth.status': 'signed_out'});
    applyStateDelta({
      operations: [
        {op: 'replace', state_path: '/sys.auth.status', value: 'signed_out'},
      ],
    });
    expect(win.Aether._liveState['sys.auth.status']).toBe('signed_in');
    expect(win.Aether.sys.auth.status).toBe('signed_in');
  });

  it('enforces route trust, user activation, and provider presence in dispatchAuthCommand', async () => {
    const errors: string[] = [];
    let succeeded = 0;

    // Untrusted route: silent no-op (neither onSuccess nor onError runs).
    await dispatchAuthCommand({
      op: 'sign_in',
      trusted: false,
      userActivated: true,
      onSuccess: () => {
        succeeded++;
      },
      onError: (code) => {
        errors.push(code);
      },
    });
    expect(succeeded).toBe(0);
    expect(errors).toEqual([]);

    // Sign-in without user activation: user_activation_required.
    await dispatchAuthCommand({
      op: 'sign_in',
      trusted: true,
      userActivated: false,
      onError: (code) => {
        errors.push(code);
      },
    });
    expect(errors).toEqual(['user_activation_required']);

    // No provider registered: unavailable.
    errors.length = 0;
    await dispatchAuthCommand({
      op: 'sign_out',
      trusted: true,
      onError: (code) => {
        errors.push(code);
      },
    });
    expect(errors).toEqual(['unavailable']);

    // With provider registered: sign_in runs and calls onSuccess.
    let hintSeen: string | undefined;
    registerCredentialProvider({
      credentialFor: () => null,
      signIn: (opts) => {
        hintSeen = opts?.loginHint;
        return {
          id: 'acct-1',
          displayName: 'Ada',
          email: null,
          avatarUrl: null,
        };
      },
    });
    await dispatchAuthCommand({
      op: 'sign_in',
      loginHint: 'ada@example.com',
      trusted: true,
      userActivated: true,
      onSuccess: () => {
        succeeded++;
      },
    });
    expect(succeeded).toBe(1);
    expect(hintSeen).toBe('ada@example.com');
  });
});

interface AccountResetStep {
  id: string;
  seed_state?: Record<string, string>;
  seed_entities?: Array<{
    type: string;
    id: string;
    fields: Record<string, unknown>;
  }>;
  seed_rollback_id?: string;
  mark_signed_out?: boolean;
  snapshot?: AuthSnapshot;
  expect: {
    account_changed?: boolean;
    status?: string;
    account_id?: string | null;
    display_name?: string;
    storage_namespace?: string;
    entity_count?: number;
    rollback_count?: number;
    state?: Record<string, string | null>;
  };
}

describe('auth account reset corpus (conformance/testdata/auth_account_reset_corpus.json)', () => {
  const corpus = readConformanceJson<{steps: AccountResetStep[]}>(
    'auth_account_reset_corpus.json',
  );
  const win = globalThis as any;
  let installedWindow = false;

  beforeEach(() => {
    if (typeof (globalThis as any).window === 'undefined') {
      (globalThis as any).window = globalThis;
      installedWindow = true;
    }
    resetAuthStateForTests();
    if (typeof localStorage !== 'undefined') localStorage.clear();
    if (typeof sessionStorage !== 'undefined') sessionStorage.clear();
    win.Aether = {
      _liveState: {},
      sys: {},
    };
    initStatePlugin();
    initEntities();
    normalizedEntityStore.clear();
    win.Aether.state = createStateProxy(win.Aether._liveState);
  });

  afterEach(() => {
    resetAuthStateForTests();
    normalizedEntityStore.clear();
    if (typeof localStorage !== 'undefined') localStorage.clear();
    if (typeof sessionStorage !== 'undefined') sessionStorage.clear();
    if (installedWindow) {
      delete (globalThis as any).window;
      installedWindow = false;
    }
  });

  it('executes all multi-step account reset transitions in parity with Rust core', () => {
    expect(corpus.steps.length).toBeGreaterThanOrEqual(7);

    for (const step of corpus.steps) {
      const ctx = `step ${step.id}`;

      if (step.seed_state) {
        for (const [k, v] of Object.entries(step.seed_state)) {
          win.Aether._liveState[k] = v;
        }
      }

      if (step.seed_entities) {
        for (const ent of step.seed_entities) {
          normalizedEntityStore.setEntity(ent.type, ent.id, ent.fields);
        }
      }

      if (step.seed_rollback_id) {
        normalizedEntityStore.applyOptimisticMutation(step.seed_rollback_id, {
          operations: [],
        });
      }

      let accountChanged = false;
      if (step.mark_signed_out) {
        markAuthSignedOut();
      } else if (step.snapshot) {
        accountChanged = publishAuthState(step.snapshot);
      }

      const exp = step.expect;
      if (exp.account_changed !== undefined) {
        expect(accountChanged)
          .withContext(`${ctx}: account_changed`)
          .toBe(exp.account_changed);
      }
      if (exp.status !== undefined) {
        expect(win.Aether._liveState['sys.auth.status'])
          .withContext(`${ctx}: sys.auth.status`)
          .toBe(exp.status);
      }
      if (exp.account_id !== undefined) {
        const actualAcc = win.Aether._liveState['sys.auth.account'];
        if (exp.account_id === null) {
          expect(actualAcc).withContext(`${ctx}: sys.auth.account`).toBeNull();
        } else {
          expect(actualAcc?.id)
            .withContext(`${ctx}: sys.auth.account.id`)
            .toBe(exp.account_id);
        }
      }
      if (exp.display_name !== undefined) {
        expect(win.Aether._liveState['sys.auth.account']?.displayName)
          .withContext(`${ctx}: sys.auth.account.displayName`)
          .toBe(exp.display_name);
      }
      if (exp.storage_namespace !== undefined) {
        expect(getActiveStorageNamespace())
          .withContext(`${ctx}: storage_namespace`)
          .toBe(exp.storage_namespace);
      }
      if (exp.entity_count !== undefined) {
        expect(normalizedEntityStore.entityCount())
          .withContext(`${ctx}: entity_count`)
          .toBe(exp.entity_count);
      }
      if (exp.rollback_count !== undefined) {
        expect(normalizedEntityStore.rollbackStackSize())
          .withContext(`${ctx}: rollback_count`)
          .toBe(exp.rollback_count);
      }
      if (exp.state) {
        for (const [k, expectedVal] of Object.entries(exp.state)) {
          const actualVal = win.Aether._liveState[k] ?? null;
          expect(actualVal)
            .withContext(`${ctx}: state[${k}]`)
            .toBe(expectedVal);
        }
      }
    }
  });
});

describe('CookieCredentialProvider, OidcCredentialProvider, and token-leak guards', () => {
  const win = globalThis as any;
  let installedWindow = false;

  beforeEach(() => {
    if (typeof (globalThis as any).window === 'undefined') {
      (globalThis as any).window = globalThis;
      installedWindow = true;
    }
    resetAuthStateForTests();
    win.Aether = {
      _liveState: {},
      sys: {},
    };
    initStatePlugin();
    initEntities();
    normalizedEntityStore.clear();
    win.Aether.state = createStateProxy(win.Aether._liveState);
  });

  afterEach(() => {
    registerCredentialProvider(null);
    setAuthPolicyForTest(undefined);
    resetAuthStateForTests();
    if (installedWindow) {
      delete (globalThis as any).window;
      installedWindow = false;
    }
  });

  it('computes RFC 7636 S256 PKCE code challenge and builds OIDC authorization URL', () => {
    const verifier = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk';
    expect(pkceCodeChallengeS256(verifier)).toBe(
      'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
    );
    expect(OidcCredentialProvider.pkceCodeChallengeS256(verifier)).toBe(
      'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
    );

    const oidc = new OidcCredentialProvider({
      issuer: 'https://accounts.example.com/',
      clientId: 'web_client_1',
      redirectUri: 'https://app.example.com/oauth/callback',
      scopes: ['openid', 'profile', 'email'],
    });
    const url = oidc.buildAuthorizationUrl(
      verifier,
      'state_123',
      'ada@example.com',
    );
    expect(url).toBe(
      'https://accounts.example.com/authorize?response_type=code' +
        '&client_id=web_client_1' +
        '&redirect_uri=https%3A%2F%2Fapp.example.com%2Foauth%2Fcallback' +
        '&scope=openid%20profile%20email' +
        '&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM' +
        '&code_challenge_method=S256' +
        '&state=state_123' +
        '&login_hint=ada%40example.com',
    );
  });

  it('redacts bearerCredential and never leaks tokens into state, sys, or $event', async () => {
    const secretAccess = 'test_oauth_WEB_SECRET_ACCESS_TOKEN_DO_NOT_LEAK';
    const secretRefresh = '1//0gWEB_SECRET_REFRESH_TOKEN_DO_NOT_LEAK';

    const cred = bearerCredential(secretAccess, 1700000000000);
    expect(String(cred)).not.toContain(secretAccess);
    expect(JSON.stringify(cred)).not.toContain(secretAccess);

    const cookieProvider = new CookieCredentialProvider({
      id: 'u_cookie',
      displayName: 'Cookie User',
      email: 'cookie@example.com',
    });
    expect(
      cookieProvider.credentialFor({
        origin: 'https://api.example.com',
        kind: 'cookie',
      }),
    ).toEqual({headers: {}});
    expect(
      cookieProvider.credentialFor({
        origin: 'https://api.example.com',
        kind: 'bearer',
      }),
    ).toBeNull();

    const oidc = new OidcCredentialProvider({
      issuer: 'https://accounts.example.com',
      clientId: 'web_client_1',
      initialAccount: {
        id: 'u_ada',
        displayName: 'Ada Lovelace',
        email: 'ada@example.com',
        avatarUrl: 'https://example.com/ada.png',
        // Extra fields that a buggy caller might pass:
        ...({
          access_token: secretAccess,
          refresh_token: secretRefresh,
        } as Record<string, unknown>),
      },
      getAccessToken: () => ({token: secretAccess}),
      refreshAccessToken: () => null,
    });

    setAuthPolicyForTest({mode: 2, origins: ['https://api.example.com']});
    registerCredentialProvider(oidc);

    expect(win.Aether._liveState['sys.auth.status']).toBe('signed_in');
    expect(win.Aether._liveState['sys.auth.account']?.id).toBe('u_ada');

    // Trigger a 401 where refresh returns null -> marks sys.auth.status = 'signed_out'.
    const resp = await sendWithCredentials(
      async () => new Response('', {status: 401}),
      'https://api.example.com/protected',
      {},
      {kind: 'route', trusted: true},
    );
    expect(resp.status).toBe(401);
    expect(win.Aether._liveState['sys.auth.status']).toBe('signed_out');
    expect(win.Aether._liveState['sys.auth.account']).toBeNull();
    expect(win.Aether._liveState['sys.auth.accounts']?.length).toBe(1);

    // Dump state and sys to verify no token ever entered state or sys.
    const stateDump =
      JSON.stringify(win.Aether._liveState) + JSON.stringify(win.Aether.sys);
    expect(stateDump).not.toContain(secretAccess);
    expect(stateDump).not.toContain(secretRefresh);
    expect(stateDump).not.toContain('access_token');
    expect(stateDump).not.toContain('refresh_token');
  });

  it('keeps each account storage across a reload and does not reset on a same-account load', () => {
    // A Map-backed `localStorage` when the tier has none (DOM-free node).
    const g = globalThis as any;
    const installedStorage = typeof g.localStorage === 'undefined';
    if (installedStorage) {
      const m = new Map<string, string>();
      g.localStorage = {
        get length() {
          return m.size;
        },
        key: (i: number) => Array.from(m.keys())[i] ?? null,
        getItem: (k: string) => (m.has(k) ? m.get(k)! : null),
        setItem: (k: string, v: string) => void m.set(k, String(v)),
        removeItem: (k: string) => void m.delete(k),
        clear: () => m.clear(),
      };
    }
    localStorage.clear();
    const ada = {id: 'u_ada', displayName: 'Ada', email: null, avatarUrl: null};
    const bob = {id: 'u_bob', displayName: 'Bob', email: null, avatarUrl: null};
    const live = win.Aether._liveState;

    expect(
      publishAuthState({status: 'signed_in', account: ada, accounts: []}),
    ).toBe(true);
    live['storage.theme'] = 'dark';
    localStorage.setItem('storage.theme', JSON.stringify('dark'));
    expect(
      publishAuthState({status: 'signed_in', account: bob, accounts: []}),
    ).toBe(true);
    expect(live['storage.theme']).toBeUndefined();

    // Reload as Bob: same account, so no reset.
    resetAuthStateForTests(true);
    live['session.tab'] = 'home';
    expect(
      publishAuthState({status: 'signed_in', account: bob, accounts: []}),
    ).toBe(false);
    expect(getActiveStorageNamespace()).toBe('account:u_bob');
    expect(live['session.tab']).toBe('home');

    // Switching back to Ada after the reload restores Ada's persisted storage.
    expect(
      publishAuthState({status: 'signed_in', account: ada, accounts: []}),
    ).toBe(true);
    expect(live['storage.theme']).toBe('dark');
    expect(live['session.tab']).toBeUndefined();
    localStorage.clear();
    if (installedStorage) delete g.localStorage;
  });

  it('reports cancelled when sign-in or switch ends with no account', async () => {
    const errors: string[] = [];
    let succeeded = 0;
    registerCredentialProvider({
      credentialFor: () => null,
      signIn: () => null,
      switchAccount: () => undefined,
    });
    for (const op of ['sign_in', 'switch_account'] as const) {
      await dispatchAuthCommand({
        op,
        accountId: 'u_missing',
        trusted: true,
        userActivated: true,
        onSuccess: () => {
          succeeded++;
        },
        onError: (code) => {
          errors.push(code);
        },
      });
    }
    expect(succeeded).toBe(0);
    expect(errors).toEqual(['cancelled', 'cancelled']);
    expect(getActiveStorageNamespace()).toBe('default');
  });

  it('keeps sys.auth.status unknown on a runtime 401 without a provider (rule 6)', () => {
    installAetherAuth();
    registerCredentialProvider(null);
    win.Aether._liveState['sys.auth.status'] = 'unknown';
    win.Aether.auth.markSignedOut();
    expect(win.Aether._liveState['sys.auth.status']).toBe('unknown');

    registerCredentialProvider({credentialFor: () => null});
    win.Aether.auth.markSignedOut();
    expect(win.Aether._liveState['sys.auth.status']).toBe('signed_out');
  });

  it('useAuth reads the published sys.auth snapshot', () => {
    installAetherAuth();
    delete win.__ae_hooks_initialized;
    initHooks();
    expect(win.useAuth().status).toBe('unknown');
    publishAuthState({
      status: 'signed_in',
      account: {id: 'u_ada', displayName: 'Ada', email: null, avatarUrl: null},
      accounts: [],
    });
    const auth = win.useAuth();
    expect(auth.status).toBe('signed_in');
    expect(auth.account.id).toBe('u_ada');
    expect(auth.accounts).toEqual([]);
    expect(typeof auth.signIn).toBe('function');
  });
});
