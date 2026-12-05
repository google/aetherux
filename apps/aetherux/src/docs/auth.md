---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "Authentication"
sidebar_title: "Authentication"
description: "Configure client CredentialProvider adapters, server.auth verifiers, protected routes, and read-only sys.auth state without exposing raw credentials."
layout: "default"
---

Aether separates **credentials**—which stay inside the host app's platform
`CredentialProvider` and never enter state, CEL, scripts, logs, or `$event`—from
read-only **account display state** (`sys.auth.{status, account, accounts}`).
Using auth APIs without an `auth` or endpoint policy emits warning `AE2117`.

## Configure `auth` and endpoint policies

Declare the default credential mode (`"cookie"`, `"bearer"`, or `"session"`),
additional origins allowed to receive credentials, and per-endpoint overrides in
`aether_app_config.json` (`login_route` defaults to `/login`):

```json
{
  "auth": {
    "mode": "bearer",
    "origins": ["https://api.example.com"],
    "login_route": "/signin"
  },
  "endpoints": {
    "/api/profile": { "auth": "bearer" },
    "/api/public/*": { "auth": "none" }
  }
}
```

Credential attachment rules:

*   **Trusted routes and allowlisted origins only**: Credentials attach only on
    trusted routes (`sandbox.trusted_routes`) when the endpoint's `auth` isn't
    `"none"` and the URL matches the app origin or `auth.origins`. Untrusted
    routes, asset loads, and script `http.fetch` calls never receive
    credentials.
*   **Single-flight `401` refresh**: On HTTP `401` or gRPC `UNAUTHENTICATED`,
    clients coalesce a single `CredentialProvider.refresh` call and retry once;
    if refresh fails, `sys.auth.status` becomes `"signed_out"` and protected
    navigations render `errors.401` or `/login`.

## Read auth state and trigger actions

| Dialect | Read state (`status`, `account`, `accounts`) | Actions (`signIn`, `signOut`, `switchAccount`) |
| :--- | :--- | :--- |
| **Compose** | `val (status, account, accounts) = rememberAuth()` | `Aether.auth.signIn(...)`, `Aether.auth.signOut()` |
| **SwiftUI** | `@Environment(\.aetherAuth) private var auth` | `auth.signIn(...)`, `auth.signOut()` |
| **JSX** | `const { status, account, accounts, signIn, signOut, switchAccount } = useAuth()` | `signIn({ hint })`, `signOut()`, `switchAccount(id)` |
| **Flutter** | `final auth = useAuth()` | `auth.signIn(...)`, `auth.signOut()` |

*   **`sys.auth.status` values**: `"signed_in"`, `"signed_out"`, or `"unknown"`.
    Treat `"unknown"` as loading (show a skeleton rather than redirecting to
    sign-in; SSR web pages start signed in or signed out, never `"unknown"`).
    Closing an account chooser without signing in runs `on_error` with
    `$event.error = "cancelled"`.
*   **Atomic account-change reset**: Whenever `account.id` changes, Aether
    clears `session.*`, normalized entities, resource caches, and rollback
    stacks, re-keys `storage.*` to `account:<id>` (`"default"` when signed out),
    and reloads the active route while keeping compiled layouts and tokens.

## Register client `CredentialProvider` adapters

Register a custom SSO provider or a built-in provider (`OidcCredentialProvider`
with RFC 7636 `S256` PKCE, or `CookieCredentialProvider`) at startup:

=== "Android"

<!-- snippet: host
object tokenStore {
  fun currentBearerCredential(): Credential? = null
  fun refreshBearerCredential(rejected: Credential): Credential? = null
}
-->

```kotlin
import com.google.aetherux.render.Auth
import com.google.aetherux.render.Credential
import com.google.aetherux.render.OidcCredentialProvider

Auth.provider = OidcCredentialProvider(
  issuer = "https://accounts.example.com",
  clientId = "android-client-id",
  redirectUri = "com.example.app:/oauth2redirect",
  tokenSupplier = { tokenStore.currentBearerCredential() },
  refreshSupplier = { rejected -> tokenStore.refreshBearerCredential(rejected) },
)
```

=== "iOS"

<!-- snippet: host
import Foundation
enum keyChainStore {
  static func currentToken() -> (token: String, expiresAt: Date?)? { nil }
  static func refreshToken(rejected: Credential) async -> (token: String, expiresAt: Date?)? { nil }
}
-->

```swift
import AetherUXSdk

Auth.shared.provider = OidcCredentialProvider(
  issuer: "https://accounts.example.com",
  clientId: "ios-client-id",
  redirectUri: "com.example.app:/oauth2redirect",
  initialAccount: AuthAccountInfo(id: "u_1", displayName: "Ada Lovelace", email: "ada@example.com"),
  tokenSupplier: { keyChainStore.currentToken() },
  tokenRefresher: { rejected in await keyChainStore.refreshToken(rejected: rejected) }
)
```

=== "Web"

<!-- snippet: host
declare const sessionTokenStore: {
  getAccessToken(): Promise<{token: string; expiresAt?: number} | null>;
  refreshAccessToken(): Promise<{token: string; expiresAt?: number} | null>;
};
---
-->

```ts
const {OidcCredentialProvider, registerCredentialProvider} = window.Aether;

registerCredentialProvider(
  new OidcCredentialProvider({
    issuer: 'https://accounts.example.com',
    clientId: 'web-client-id',
    redirectUri: `${location.origin}/oauth/callback`,
    getAccessToken: () => sessionTokenStore.getAccessToken(),
    refreshAccessToken: () => sessionTokenStore.refreshAccessToken(),
  }),
);
```

## Verify sessions on the server (`server.auth`)

Configure request verification and route protection declaratively in
`aether_app_config.json` (reference secrets via `{"env": "NAME"}` or
`{"file": "path"}`, never literals):

```json
{
  "server": {
    "auth": {
      "verifier": {
        "type": "session_endpoint",
        "url": "https://api.example.com/aether/session"
      },
      "principal": { "id": "user.id", "display_name": "user.name", "email": "user.email" },
      "protected_routes": ["/account/**", "/library"],
      "public_routes": ["/", "/legal/**"],
      "require": "none",
      "cache": { "ttl_secs": 30 }
    }
  }
}
```

*   **Verifier types**: `session_endpoint` (forwards `Cookie` and
    `Authorization`, caching `200` replies for `cache.ttl_secs`),
    `trusted_header` (reads identity headers behind IAP, Cloudflare Access, or
    oauth2-proxy; requires `proxy_secret`), and `static` (`auth.dev.json` for
    local development only; refused in production).
*   **Route precedence and caching**: `errors.*` and `login_route` (which must
    appear in `sandbox.trusted_routes`) are always public, followed by
    `public_routes`, `protected_routes`, and `require` (`"none"` or `"all"`).
    Signed-in SSR responses stamp `Cache-Control: private`,
    `Vary: Authorization, Cookie`, and a per-user ETag, projecting only
    `{ id, displayName, email, avatarUrl }` into `sys.auth.account`.

## What's next

*   Rebind push tokens across account switches in
    [Push notifications](notifications).
*   Configure backend endpoints and TLS in [Configure the server](server).
