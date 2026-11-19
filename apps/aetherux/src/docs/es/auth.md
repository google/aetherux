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
layout: "default"
---

Aether separa las **credenciales** (que permanecen en el proveedor de
credenciales nativo de la aplicación host y nunca entran en el estado, CEL,
scripts, registros ni `$event`) del **estado visible de la cuenta**
(`sys.auth.{status, account, accounts}`), que los diseños leen mediante
`useAuth()` o `rememberAuth()`.

## Configuración de la autenticación (`aether_app_config.json`)

Configura el modo de credenciales predeterminado de la aplicación (`"cookie"`,
`"bearer"` o `"session"`), los orígenes adicionales autorizados para recibir
credenciales y las anulaciones por punto de enlace en `aether_app_config.json`:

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

`login_route` es opcional: por convención, la pantalla de inicio de sesión es
`/login` (`src/login.kt`, `src/login.swift`, `src/login.tsx` o
`src/login.dart`).

### Reglas de adjunción (`STATE_SEMANTICS.md` §22)

1.  **Solo rutas confiables y orígenes permitidos:** Aether adjunta credenciales
    únicamente cuando la ruta activa es confiable, el `EndpointAuth` efectivo de
    la solicitud no es `"none"` y el origen de la URL de destino coincide con el
    origen de la aplicación o con una entrada de `auth.origins`.
2.  **Aislamiento frente a terceros y rutas no confiables:** Los orígenes
    externos, las rutas no confiables, las descargas de recursos de imagen o
    video y las llamadas `http.fetch` desde scripts nunca reciben credenciales.
3.  **Renovación única ante respuestas 401:** Cuando una solicitud autenticada
    recibe HTTP `401` (o gRPC `UNAUTHENTICATED`), el cliente llama una sola vez
    a `CredentialProvider.refresh` (unificada entre respuestas 401 concurrentes)
    y reintenta la solicitud una vez. Si la renovación o el reintento falla, el
    cliente establece `sys.auth.status = "signed_out"`, ejecuta `on_error` de la
    acción con `$event.error = "unauthenticated"` y, en navegaciones de ruta,
    renderiza `errors.401`, o en su defecto la ruta de inicio de sesión
    (`/login` por convención), o `errors.default`.

## Lectura del estado y acciones de autenticación en diseños

Los diseños leen `sys.auth.*` y despachan operaciones `COMMAND_TYPE_AUTH`
(`sign_in`, `sign_out`, `switch_account`, `refresh`) mediante `rememberAuth()`
en Compose, `@Environment(\.aetherAuth)` en SwiftUI, `useAuth()` en JSX o
`useAuth()` en Flutter:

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

### Claves de estado de solo lectura

| Clave               | Tipo     | Valor                                       |
| :------------------ | :------- | :------------------------------------------ |
| `sys.auth.status`   | `string` | `"signed_in"`, `"signed_out"` o `"unknown"` |
| `sys.auth.account`  | `object` | Cuenta activa `{ id, displayName, email,    |
:                     :          : avatarUrl }`                                :
| `sys.auth.accounts` | `array`  | Cuentas conocidas del `CredentialProvider`  |

Las escrituras directas en `sys.auth` o `sys.auth.*` desde comandos de diseño,
scripts o deltas de estado del servidor son rechazadas por el almacén de estado.

### Restablecimiento al cambiar de cuenta (`STATE_SEMANTICS.md` §22 regla 4)

Siempre que cambia el `account.id` con sesión iniciada (inicio de sesión, cierre
de sesión o cambio de cuenta), Aether realiza de forma atómica lo siguiente:

-   Limpia `session.*`, el almacén de entidades normalizadas, `resource.*` y las
    claves de datos de recursos declaradas, las pilas de reversión optimista y
    la caché de datos de rutas;
-   Conserva los diseños compilados, estilos y tokens de diseño (que no dependen
    del usuario);
-   reasigna `storage.*` al espacio de nombres `account:<id>` (o `"default"` al
    cerrar sesión) para mantener aisladas las preferencias persistentes de cada
    cuenta;
-   Vuelve a solicitar la ruta activa y emite una notificación de cambio de
    estado para `sys.auth`.

### `"unknown"` significa cargando

`sys.auth.status` vale `"unknown"` hasta que el proveedor informa su estado (y
permanece así cuando no hay ningún proveedor registrado). No equivale a haber
cerrado sesión: nunca borra la sesión ni cambia el espacio de `storage.*`, y si
el proveedor informa la misma cuenta que antes, nada se restablece. Trátalo como
estado de carga: muestra un marcador de posición y no redirijas al inicio de
sesión ni muestres «Iniciar sesión» hasta que el estado sea `"signed_out"`. Las
páginas web renderizadas en el servidor comienzan siempre con sesión iniciada o
cerrada, nunca en `"unknown"`.

## Adaptadores `CredentialProvider` en el cliente

Las aplicaciones registran un `CredentialProvider` al arrancar, ya sea un
proveedor personalizado (como Google Accounts o un SDK de SSO empresarial) o uno
de los proveedores integrados (`OidcCredentialProvider` con PKCE `S256` según
RFC 7636, o `CookieCredentialProvider`).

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

El entorno de ejecución web instala la API del proveedor en `window.Aether`. Las
devoluciones de llamada de tokens devuelven `{token, expiresAt?}` (o `null`
cuando no hay ninguno):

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

Un `signIn` o `switchAccount` que termina sin una cuenta autenticada (por
ejemplo, si el usuario cierra el selector de cuentas) no modifica el estado y
ejecuta `on_error` con `$event.error = "cancelled"` en todas las plataformas.

## Inicio de sesión en el servidor (`server.auth`)

El servidor verifica las credenciales de cada solicitud y decide qué rutas
requieren un usuario autenticado. Ambos aspectos se configuran en
`aether_app_config.json` sin escribir código de servidor. Los secretos se
indican por referencia (`{"env": "NAME"}` o `{"file": "path"}`), nunca como
literales en el archivo.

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

### Verificadores

-   **`session_endpoint`** (recomendado): el servidor reenvía las cabeceras
    `Cookie` y `Authorization` (`forward_headers`) de la solicitud a tu backend.
    Responde `200` con JSON para un usuario autenticado (con los campos mapeados
    mediante `principal`), `200` con `{"signed_in": false}` o `204` para un
    usuario anónimo, `401` para una sesión inválida o vencida, o `403` para una
    cuenta bloqueada. Cualquier lógica personalizada (un SDK de SSO o un almacén
    de sesiones) reside detrás de este punto de enlace, en cualquier lenguaje.
    Las respuestas se almacenan en caché durante `cache.ttl_secs`, indexadas por
    un hash de las credenciales; los errores nunca se almacenan en caché.
-   **`trusted_header`**: para despliegues detrás de un proxy que autentica a
    los usuarios (IAP, Cloudflare Access, oauth2-proxy). Declara sus cabeceras
    de identidad (`id_header`, `email_header`, `name_header`, `avatar_header` y
    opcionalmente `strip_prefix`) junto con un secreto compartido que el proxy
    añade a cada solicitud (`"proxy_secret": {"header": "X-Aether-Proxy-Secret",
    "value": {"env": "PROXY_SECRET"}}`). Sin ese secreto el servidor se niega a
    arrancar, ya que cualquier cliente podría falsificar las cabeceras de
    identidad.
-   **`static`** (solo desarrollo): identidades listadas en `auth.dev.json`
    junto al archivo de configuración, cada una con un token `bearer` o una
    `cookie`. El servidor de producción lo rechaza.

### Rutas

La primera regla que coincide decide:

1.  Las pantallas de error (`errors.*`), la ruta de inicio de sesión y las rutas
    integradas son siempre públicas.
2.  `public_routes` (`*` coincide con un segmento de ruta, `**` con cualquier
    cantidad).
3.  `protected_routes`.
4.  `require`: `"none"` (predeterminado) o `"all"`.

Una solicitud sin sesión a una ruta protegida renderiza la pantalla de inicio de
sesión con estado `401` en la misma URL solicitada: `errors.401` si está
definida, o la ruta de inicio de sesión, o `errors.default`. Tras iniciar
sesión, la ruta se recarga autenticada. En una ruta pública, una cookie vencida
o un verificador no disponible renderiza la página sin sesión en lugar de
fallar.

Si el verificador no está disponible, las rutas protegidas responden `503`
(`"on_verifier_error": "unauthenticated"` las envía en cambio a la pantalla de
inicio de sesión). Una configuración `server.auth` inválida detiene el servidor
al iniciar.

### La ruta de inicio de sesión

Toda aplicación cuenta por convención con una pantalla de inicio de sesión en
**`/login`**, generada desde `src/login.kt` (o `src/login.swift`,
`src/login.tsx` o `src/login.dart`). Las aplicaciones nuevas creadas desde la
plantilla en blanco ya incluyen una. Para usar otra ruta, configura
`"auth": {"login_route": "/signin"}`. La ruta de inicio de sesión es siempre
pública y debe figurar en `sandbox.trusted_routes`, ya que los comandos de
inicio de sesión solo se ejecutan en rutas confiables.

### Qué envía el servidor

Las páginas renderizadas para un usuario autenticado incluyen su estado
`sys.auth.*` desde la primera pintura y se envían con `Cache-Control: private` y
`Vary: Authorization, Cookie`, además de un ETag con sal por usuario, de modo
que las cachés compartidas nunca las almacenen. Solo los campos visibles de
`Principal` (`id`, `displayName`, `email`, `avatarUrl`) se proyectan en
`sys.auth.*`; el resto de la respuesta del verificador y las credenciales sin
procesar nunca se serializan en HTML, `__AE_STATE__` ni respuestas protobuf.
