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
title: "Autenticación"
sidebar_title: "Autenticación"
description: "Configura adaptadores CredentialProvider en el cliente, verificadores server.auth, rutas protegidas y estado sys.auth de solo lectura sin exponer credenciales sin procesar."
layout: "default"
---

Aether separa las **credenciales** —que permanecen dentro del
`CredentialProvider` de la plataforma de la app host y nunca entran en el
estado, CEL, los scripts, los registros ni `$event`— del **estado de
visualización de la cuenta** de solo lectura
(`sys.auth.{status, account, accounts}`). Usar las APIs de autenticación
sin una política `auth` o de endpoint emite la advertencia `AE2117`.

## Configurar `auth` y las políticas de endpoints

Declara el modo de credenciales predeterminado (`"cookie"`, `"bearer"` o
`"session"`), los orígenes adicionales autorizados para recibir
credenciales y las anulaciones por endpoint en `aether_app_config.json`
(`login_route` toma `/login` de forma predeterminada):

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

Reglas de adjunción de credenciales:

*   **Solo rutas de confianza y orígenes permitidos**: Las credenciales se
    adjuntan únicamente en rutas de confianza (`sandbox.trusted_routes`)
    cuando el campo `auth` del endpoint no es `"none"` y la URL coincide
    con el origen de la app o con `auth.origins`. Las rutas que no son de
    confianza, las cargas de recursos y las llamadas `http.fetch` de
    scripts nunca reciben credenciales.
*   **Renovación única ante `401`**: Ante un error HTTP `401` o gRPC
    `UNAUTHENTICATED`, los clientes unifican una sola llamada a
    `CredentialProvider.refresh` y reintentan una vez; si la renovación
    falla, `sys.auth.status` pasa a `"signed_out"` y las navegaciones
    protegidas renderizan `errors.401` o `/login`.

## Leer el estado de autenticación y activar acciones

| Dialecto | Leer estado (`status`, `account`, `accounts`) | Acciones (`signIn`, `signOut`, `switchAccount`) |
| :--- | :--- | :--- |
| **Compose** | `val (status, account, accounts) = rememberAuth()` | `Aether.auth.signIn(...)`, `Aether.auth.signOut()` |
| **SwiftUI** | `@Environment(\.aetherAuth) private var auth` | `auth.signIn(...)`, `auth.signOut()` |
| **JSX** | `const { status, account, accounts, signIn, signOut, switchAccount } = useAuth()` | `signIn({ hint })`, `signOut()`, `switchAccount(id)` |
| **Flutter** | `final auth = useAuth()` | `auth.signIn(...)`, `auth.signOut()` |

*   **Valores de `sys.auth.status`**: `"signed_in"`, `"signed_out"` o
    `"unknown"`. Trata `"unknown"` como estado de carga (muestra un
    esqueleto en lugar de redirigir al inicio de sesión; las páginas web
    con SSR inician con sesión iniciada o cerrada, nunca en `"unknown"`).
    Cerrar un selector de cuentas sin iniciar sesión ejecuta `on_error` con
    `$event.error = "cancelled"`.
*   **Restablecimiento atómico al cambiar de cuenta**: Cada vez que cambia
    `account.id`, Aether borra `session.*`, las entidades normalizadas, las
    cachés de recursos y las pilas de reversión, reasigna las claves de
    `storage.*` a `account:<id>` (`"default"` cuando se cierra la sesión) y
    recarga la ruta activa conservando los diseños y tokens compilados.

## Registrar adaptadores `CredentialProvider` en el cliente

Registra un proveedor SSO personalizado o un proveedor integrado
(`OidcCredentialProvider` con PKCE `S256` según RFC 7636, o
`CookieCredentialProvider`) al iniciar:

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

## Verificar sesiones en el servidor (`server.auth`)

Configura la verificación de solicitudes y la protección de rutas de forma
declarativa en `aether_app_config.json` (haz referencia a los secretos
mediante `{"env": "NAME"}` o `{"file": "path"}`, nunca con valores
literales):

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

*   **Tipos de verificadores**: `session_endpoint` (reenvía `Cookie` y
    `Authorization`, almacenando en caché las respuestas `200` durante
    `cache.ttl_secs`), `trusted_header` (lee los encabezados de identidad
    detrás de IAP, Cloudflare Access u oauth2-proxy; requiere
    `proxy_secret`) y `static` (`auth.dev.json` solo para desarrollo local;
    rechazado en producción).
*   **Precedencia de rutas y almacenamiento en caché**: `errors.*` y
    `login_route` (que debe figurar en `sandbox.trusted_routes`) son
    siempre públicas, seguidas de `public_routes`, `protected_routes` y
    `require` (`"none"` o `"all"`). Las respuestas SSR con sesión iniciada
    estampan `Cache-Control: private`, `Vary: Authorization, Cookie` y un
    ETag por usuario, proyectando únicamente
    `{ id, displayName, email, avatarUrl }` en `sys.auth.account`.

## Siguientes pasos

*   Vuelve a vincular los tokens push al cambiar de cuenta en
    [Notificaciones push](notifications).
*   Configura los endpoints de backend y TLS en
    [Configurar el servidor](server).
