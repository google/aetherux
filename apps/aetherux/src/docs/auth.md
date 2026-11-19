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
layout: "default"
---

Aether separates **credentials** (which stay in the host app's platform
credential provider and never enter state, CEL, scripts, logs, or `$event`) from
**account display state** (`sys.auth.{status, account, accounts}`), which
layouts read through `useAuth()` or `rememberAuth()`.

## Configuring authentication (`aether_app_config.json`)

Configure the app-level default credential mode (`"cookie"`, `"bearer"`, or
`"session"`), additional origins allowed to receive credentials, and
per-endpoint overrides in `aether_app_config.json`:

```json
{
  "auth": {
    "mode": "bearer",
    "origins": [
      "https://api.example.com"
    ],
    "login_route": "/signin"
  },
  "endpoints": {
    "/api/profile": {
      "auth": "bearer"
    },
    "/api/public/*": {
      "auth": "none"
    }
  },
  "errors": {
    "default": "/error"
  }
}
```

`login_route` is optional: by convention the sign-in screen is `/login`
(`src/login.kt`, `src/login.swift`, `src/login.tsx`, or `src/login.dart`).

### Attachment rules (`STATE_SEMANTICS.md` §22)

1.  **Trusted routes and allowed origins only:** Aether attaches credentials
    only when the active route is trusted, the request's effective
    `EndpointAuth` is not `"none"`, and the target URL's origin matches the app
    origin or an entry in `auth.origins`.
2.  **Untrusted and third-party isolation:** Foreign origins, untrusted routes,
    image/video asset fetches, and script `http.fetch` calls never receive
    credentials.
3.  **Single-flight 401 refresh:** When an authenticated request receives HTTP
    `401` (or gRPC `UNAUTHENTICATED`), the client calls
    `CredentialProvider.refresh` once (coalesced across concurrent 401s) and
    retries the request once. If the refresh or retry fails, the client sets
    `sys.auth.status = "signed_out"`, runs the action's `on_error` with
    `$event.error = "unauthenticated"`, and for route navigations renders
    `errors.401`, else the login route (`/login` by convention), else
    `errors.default`.

## Reading auth state and triggering auth actions in layouts

Layouts read `sys.auth.*` and dispatch `COMMAND_TYPE_AUTH` operations
(`sign_in`, `sign_out`, `switch_account`, `refresh`) through `rememberAuth()` in
Compose, `@Environment(\.aetherAuth)` in SwiftUI, `useAuth()` in JSX, or
`useAuth()` in Flutter:

\=== "Compose"

```kotlin
package app.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun AccountBanner() {
  var authError by remember { mutableStateOf("") }
  val (status, account, accounts) = rememberAuth()

  Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
    if (status == "signed_in") {
      Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(text = account.displayName)
        Text(text = account.email)
        Button(onClick = { Aether.auth.signOut() }) { Text("Sign out") }
      }
    } else {
      Button(
        onClick = {
          Aether.auth.signIn(
            loginHint = "user@example.com",
            onSuccess = { authError = "" },
            onError = { err -> authError = err.error }
          )
        }
      ) {
        Text("Sign in")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Account")
struct AccountBanner: View {
  @State private var authError = ""
  @Environment(\.aetherAuth) private var auth

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      if auth.status == "signed_in" {
        HStack(spacing: 12) {
          AsyncImage(url: URL(string: auth.account.avatarUrl))
            .accessibilityLabel(auth.account.displayName)
            .frame(width: 40, height: 40)
            .cornerRadius(20)
          VStack(alignment: .leading, spacing: 2) {
            Text(auth.account.displayName)
              .fontWeight(.semibold)
            Text(auth.account.email)
          }
          Button("Sign out") {
            auth.signOut()
          }
        }
      } else {
        Button("Sign in") {
          auth.signIn(["hint": "user@example.com"])
        }
      }
      if !authError.isEmpty {
        Text(authError)
          .foregroundStyle(Color(red: 217 / 255, green: 48 / 255, blue: 37 / 255))
      }
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function AccountBanner() {
  const { status, account, accounts, signIn, signOut, switchAccount } = useAuth();
  const [authError, setAuthError] = useState("");

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 16 }}>
      {status === "signed_in" ? (
        <div style={{ display: "flex", gap: 12, alignItems: "center" }}>
          <img src={account.avatarUrl} alt={account.displayName} style={{ width: 40, height: 40, borderRadius: 20 }} />
          <div>
            <p style={{ fontWeight: 600, margin: 0 }}>{account.displayName}</p>
            <p style={{ margin: 0 }}>{account.email}</p>
          </div>
          <button onClick={() => switchAccount(accounts[0].id)}>Switch</button>
          <button onClick={() => signOut()}>Sign out</button>
        </div>
      ) : (
        <button
          onClick={() =>
            signIn({ hint: "user@example.com" })
              .then(() => setAuthError(""))
              .catch((err) => setAuthError(err.error))
          }
        >
          Sign in
        </button>
      )}
      {authError !== "" && <p style={{ color: "#d93025" }}>{authError}</p>}
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class AccountBanner extends StatefulWidget {
  const AccountBanner({super.key});

  @override
  State<AccountBanner> createState() => _AccountBannerState();
}

class _AccountBannerState extends State<AccountBanner> {
  String authError = '';

  @override
  Widget build(BuildContext context) {
    final auth = useAuth();
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        spacing: 12,
        children: [
          if (auth.status == 'signed_in')
            Row(
              spacing: 12,
              children: [
                Text(auth.account.displayName),
                Text(auth.account.email),
                ElevatedButton(
                  onPressed: () => auth.signOut(),
                  child: const Text('Sign out'),
                ),
              ],
            )
          else
            ElevatedButton(
              onPressed: () => auth.signIn({'hint': 'user@example.com'}),
              child: const Text('Sign in'),
            ),
          if (authError.isNotEmpty)
            Text(authError, style: const TextStyle(color: Color(0xFFD93025))),
        ],
      ),
    );
  }
}
```

### Read-only state keys

Key                 | Type     | Value
:------------------ | :------- | :---------------------------------------------
`sys.auth.status`   | `string` | `"signed_in"`, `"signed_out"`, or `"unknown"`
`sys.auth.account`  | `object` | Active `{ id, displayName, email, avatarUrl }`
`sys.auth.accounts` | `array`  | Known accounts from `CredentialProvider`

Direct writes to `sys.auth` or `sys.auth.*` from layout commands, scripts, or
server state deltas are rejected by the state store.

### Account-change reset (`STATE_SEMANTICS.md` §22 rule 4)

Whenever the signed-in `account.id` changes (sign-in, sign-out, or account
switch), Aether atomically:

-   Clears `session.*`, the normalized entity store, `resource.*` and declared
    resource data keys, optimistic rollback stacks, and the route data cache;
-   Keeps compiled layouts, styles, and design tokens (which are
    user-independent);
-   Re-keys `storage.*` to the `account:<id>` namespace (or `"default"` when
    signed out) so each account's persistent preferences remain isolated;
-   Re-requests the active route and fires a `sys.auth` state change
    notification.

### `"unknown"` means loading

`sys.auth.status` is `"unknown"` until the provider reports (and stays so when
no provider is registered). It is not signed out: it never clears the session or
switches `storage.*`, and when the provider reports the same account as before,
nothing resets. Treat it as loading: show a placeholder, and don't redirect to
sign-in or show "Sign in" until the status is `"signed_out"`. Web pages rendered
by the server start signed in or signed out, never unknown.

## Client `CredentialProvider` adapters

Apps register a `CredentialProvider` at startup—either a custom provider (such
as Google Accounts or an enterprise SSO SDK) or one of the built-in providers
(`OidcCredentialProvider` with RFC 7636 `S256` PKCE, or
`CookieCredentialProvider`).

### Android

<!-- snippet: host
object tokenStore {
  fun currentBearerCredential(): Credential? = null
  fun refreshBearerCredential(rejected: Credential): Credential? = null
}
-->

```kotlin
import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthAccountInfo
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

### iOS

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

### Web

The web runtime installs the provider API on `window.Aether`. Token callbacks
return `{token, expiresAt?}` (or `null` when there is none):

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

A `signIn` or `switchAccount` that ends without a signed-in account (for
example, the user closes the account chooser) changes nothing and runs
`on_error` with `$event.error = "cancelled"` on every platform.

## Signing in on the server (`server.auth`)

The server checks each request's credentials and decides which routes need a
signed-in user. You configure both in `aether_app_config.json`; there is no
server code to write. Secrets are references (`{"env": "NAME"}` or
`{"file": "path"}`), never literals in the file.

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
      "cache": { "ttl_secs": 30 },
      "on_verifier_error": "unavailable"
    }
  }
}
```

### Verifiers

-   **`session_endpoint`** (recommended): the server forwards the request's
    `Cookie` and `Authorization` headers (`forward_headers`) to your backend.
    Answer `200` with JSON for a signed-in user (fields mapped through
    `principal`), `200` with `{"signed_in": false}` or `204` for an anonymous
    one, `401` for an invalid or expired session, or `403` for a barred account.
    Any custom logic (an SSO SDK, a session store) lives behind this endpoint,
    in any language. Answers are cached for `cache.ttl_secs`, keyed by a hash of
    the credentials; errors are never cached.
-   **`trusted_header`**: behind a proxy that signs users in (IAP, Cloudflare
    Access, oauth2-proxy). Name its identity headers (`id_header`,
    `email_header`, `name_header`, `avatar_header`, optional `strip_prefix`) and
    a shared secret the proxy adds to every request (`"proxy_secret": {"header":
    "X-Aether-Proxy-Secret", "value": {"env": "PROXY_SECRET"}}`). Without the
    secret the server refuses to start, since any client could send the identity
    headers.
-   **`static`** (development only): principals listed in `auth.dev.json` next
    to the config, each with a `bearer` token or a `cookie`. The production
    server refuses it.

### Routes

The first rule that matches decides:

1.  Error screens (`errors.*`), the login route and built-in routes are always
    public.
2.  `public_routes` (`*` matches one path segment, `**` any number).
3.  `protected_routes`.
4.  `require`: `"none"` (default) or `"all"`.

A signed-out request to a protected route renders the sign-in screen with status
`401`, at the URL it asked for: `errors.401` if set, else the login route, else
`errors.default`. After signing in, the route reloads signed in. On a public
route, a stale cookie or an unavailable verifier renders the page signed out
instead of failing it.

If the verifier is down, protected routes answer `503`
(`"on_verifier_error": "unauthenticated"` sends them to the sign-in screen
instead). An invalid `server.auth` stops the server at startup.

### The login route

Every app has a sign-in screen by convention: **`/login`**, from `src/login.kt`
(or `src/login.swift`, `src/login.tsx`, or `src/login.dart`). New apps from the
blank template include one. To use another route, set
`"auth": {"login_route": "/signin"}`. The login route is always public, and it
must be listed in `sandbox.trusted_routes`, because sign-in commands run only on
trusted routes.

### What the server sends

Pages rendered for a signed-in user carry their `sys.auth.*` state for first
paint and are sent with `Cache-Control: private` and
`Vary: Authorization, Cookie`, with an ETag salted per user, so shared caches
never store them. Only `Principal` display fields (`id`, `displayName`, `email`,
`avatarUrl`) are projected into `sys.auth.*`; other fields of the verifier's
reply and raw credentials are never serialized into HTML, `__AE_STATE__`, or
protobuf responses.
