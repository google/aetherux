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
title: "Notificaciones push"
layout: "default"
---

Aether proporciona un contrato unificado de notificaciones push en Android
(Firebase Cloud Messaging), iOS (Apple Push Notification service), Web (API W3C
Push con VAPID y un Service Worker servido por el entorno de ejecución), Windows
(Windows Push Notification Services / `AppNotificationManager`) y Flutter. Los
diseños leen el estado de permisos y registro mediante `useNotifications()` o
`rememberNotifications()`, solicitan permisos o registran tokens de dispositivo
con `Aether.notifications.*`, gestionan las notificaciones recibidas en primer
plano mediante `onNotification` y enrutan los toques en notificaciones
directamente hacia la pila de navegación de la aplicación.

## Configuración de notificaciones push (`aether_app_config.json`)

Por convención, establecer `"notifications": true` habilita las notificaciones
push mediante los puntos de enlace versionados integrados de Aether:

-   `register_endpoint`: `"/_aether/api/v1/push/register"`
-   `unregister_endpoint`: `"/_aether/api/v1/push/unregister"`

```json
{
  "notifications": true
}
```

Cuando necesites canales de notificación de Android, una clave pública VAPID de
Web Push, enrutamiento de acciones en primer plano o puntos de enlace de
registro externos personalizados, pasa un objeto de configuración:

```json
{
  "auth": {
    "mode": "bearer"
  },
  "notifications": {
    "enabled": true,
    "register_endpoint": "/_aether/api/v1/push/register",
    "unregister_endpoint": "/_aether/api/v1/push/unregister",
    "foreground": "banner",
    "android": {
      "transport": "fcm",
      "channels": [
        {
          "id": "uploads",
          "name": "New uploads",
          "importance": "high",
          "description": "Notifications when a followed creator posts new media"
        }
      ]
    },
    "web": {
      "vapid_public_key": "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U"
    }
  }
}
```

### Reglas de configuración (`STATE_SEMANTICS.md` §25)

1.  **Convención sobre configuración:** Si se omiten `register_endpoint` o
    `unregister_endpoint`, toman de forma predeterminada
    `"/_aether/api/v1/push/register"` y `"/_aether/api/v1/push/unregister"`. Las
    URLs push bajo `/_aether/` sin versión fuera de `/_aether/api/v1/` son
    rechazadas.
2.  **Puntos de enlace personalizados y credenciales:** Cualquiera de los dos
    puntos de enlace puede sobrescribirse con una ruta `/` o una URL de origen
    `https://` (`http://localhost[:port]` en desarrollo local). Cuando
    `auth.mode` está habilitado, los orígenes `https://` personalizados de push
    se agregan automáticamente a `AuthPolicy.origins` para que las solicitudes
    de registro y baja incluyan las credenciales del usuario.
3.  **Diagnóstico `AE2118`:** Usar `useNotifications()`,
    `rememberNotifications()`, `Aether.notifications.*` u `onNotification`
    cuando `"notifications"` no está habilitado en `aether_app_config.json`
    emite la advertencia de compilación `AE2118`.

## Lectura del estado y registro desde diseños

Los diseños leen `sys.notifications.*` y despachan operaciones
`COMMAND_TYPE_NOTIFICATIONS` (`request_permission`, `register`, `unregister`)
mediante `rememberNotifications()` en Compose,
`@Environment(\.aetherNotifications)` en SwiftUI, `useNotifications()` en JSX o
`useNotifications()` en Flutter:

\=== "Compose"

```kotlin
package app.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun NotificationSettingsScreen() {
  var statusMessage by remember { mutableStateOf("") }
  val (permission, registered) = rememberNotifications()

  Column(
    modifier =
      Modifier.padding(16.dp).onNotification { event ->
        statusMessage = "New alert: ${event.title} (${event.route})"
      },
    verticalArrangement = Arrangement.spacedBy(12.dp),
  ) {
    Text(text = "Permission: $permission")
    if (permission == "default") {
      Button(
        onClick = {
          Aether.notifications.requestPermission(
            onSuccess = { Aether.notifications.register() },
            onError = { err -> statusMessage = err.message },
          )
        }
      ) {
        Text("Enable notifications")
      }
    }
    if (registered) {
      Button(onClick = { Aether.notifications.unregister() }) {
        Text("Mute this device")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Notification Settings")
struct NotificationSettingsScreen: View {
  @State private var statusMessage = ""
  @Environment(\.aetherNotifications) private var notifications

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Permission: \(notifications.permission)")
      if notifications.permission == "default" {
        Button("Enable notifications") {
          notifications.requestPermission()
        }
      }
      if notifications.registered {
        Button("Mute this device") {
          notifications.unregister()
        }
      }
      if !statusMessage.isEmpty {
        Text(statusMessage)
      }
    }
    .padding(16)
    .onNotification { event in
      statusMessage = "New alert: \(event.title) (\(event.route))"
    }
  }
}
```

\=== "JSX"

```tsx
export default function NotificationSettingsScreen() {
  const { permission, registered, requestPermission, register, unregister } = useNotifications();
  const [statusMessage, setStatusMessage] = useState("");

  return (
    <div
      style={{ display: "flex", flexDirection: "column", gap: 12, padding: 16 }}
      onNotification={(e) => {
        setStatusMessage(`New alert: ${e.title} (${e.route})`);
      }}
    >
      <p>Permission: {permission}</p>
      <p>Registered: {registered ? "yes" : "no"}</p>
      <div style={{ display: "flex", gap: 8 }}>
        {permission === "default" && (
          <button
            onClick={() =>
              requestPermission()
                .then(() => register())
                .catch((err) => setStatusMessage(err.error))
            }
          >
            Enable notifications
          </button>
        )}
        {permission === "granted" && !registered && (
          <button onClick={() => register().catch((err) => setStatusMessage(err.error))}>
            Register device
          </button>
        )}
        {registered && (
          <button onClick={() => unregister()}>
            Mute this device
          </button>
        )}
      </div>
      {statusMessage !== "" && <p>{statusMessage}</p>}
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class NotificationSettingsScreen extends StatefulWidget {
  const NotificationSettingsScreen({super.key});

  @override
  State<NotificationSettingsScreen> createState() =>
      _NotificationSettingsScreenState();
}

class _NotificationSettingsScreenState
    extends State<NotificationSettingsScreen> {
  String statusMessage = '';

  @override
  Widget build(BuildContext context) {
    final notifications = useNotifications();
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        spacing: 12,
        children: [
          Text('Permission: ${notifications.permission}'),
          if (notifications.permission == 'default')
            ElevatedButton(
              onPressed: () => notifications.requestPermission(),
              child: const Text('Enable notifications'),
            ),
          if (notifications.registered)
            ElevatedButton(
              onPressed: () => notifications.unregister(),
              child: const Text('Mute this device'),
            ),
          if (statusMessage.isNotEmpty) Text(statusMessage),
        ],
      ),
    );
  }
}
```

### Claves de estado de solo lectura

| Clave                          | Tipo      | Valor                           |
| :----------------------------- | :-------- | :------------------------------ |
| `sys.notifications.permission` | `string`  | `"default"`, `"granted"`,       |
:                                :           : `"denied"` o `"provisional"`    :
| `sys.notifications.registered` | `boolean` | `true` tras una respuesta `2xx` |
:                                :           : de registro; en caso contrario, :
:                                :           : `false`                         :

Las escrituras directas en `sys.notifications` o `sys.notifications.*` desde
comandos de diseño, scripts o deltas de estado del servidor son rechazadas por
el almacén de estado.

### Ciclo de vida de registro y cambio de cuenta

-   **Requisito previo de permiso:** `register()` exige que
    `sys.notifications.permission` sea `"granted"` o `"provisional"`. Si el
    permiso es `"default"` o `"denied"`, `register()` falla con
    `$event.error = "permission_not_granted"` sin realizar ninguna solicitud de
    red.
-   **Cuerpo de registro unificado:** Todas las plataformas envían el mismo JSON
    mediante `POST` a `<register_endpoint>` y `<unregister_endpoint>`:

    ```json
    {
      "appVersion": "1.2.0",
      "locale": "en-US",
      "platform": "android",
      "token": "<device_token_or_web_push_subscription_json>",
      "transport": "fcm"
    }
    ```

-   **Rotación de tokens:** Cuando el transporte push del sistema operativo rota
    el token del dispositivo mientras `sys.notifications.registered` es `true`,
    el cliente envía automáticamente el token actualizado a
    `<register_endpoint>`.

-   **Cambio de cuenta:** Cada vez que cambia `sys.auth.account.id`, el cliente
    anula el registro de la cuenta anterior, restablece
    `sys.notifications.registered` a `false` y, al pasar a una nueva cuenta con
    sesión iniciada y permiso concedido, registra automáticamente el token del
    dispositivo bajo las credenciales de la nueva cuenta.

## Carga útil y enrutamiento al tocar notificaciones

Las notificaciones push incluyen un sobre `aether` junto con los campos de
visualización propios de cada plataforma:

```json
{
  "aether": {
    "id": "notif_42",
    "route": "/watch",
    "params": {
      "v": "abc123"
    },
    "channel": "uploads"
  }
}
```

### Reglas de enrutamiento al tocar (`STATE_SEMANTICS.md` §25 regla 3)

1.  **Arranque en frío:** Tocar una notificación cuando la aplicación no está en
    ejecución inicia la aplicación directamente en la ruta resuelta de la
    notificación (por ejemplo, `/watch?v=abc123`) en lugar de `default_route`.
2.  **Toque en caliente:** Tocar una notificación con la aplicación abierta
    navega la pila activa del enrutador hacia la ruta resuelta.
3.  **Validación de lista permitida de rutas:** La propiedad `route` debe
    comenzar por `/`, no comenzar por `//` ni contener `#`, y coincidir con una
    ruta de la tabla de rutas de la aplicación. Las URLs externas o rutas
    desconocidas se ignoran.
4.  **Deduplicación:** Los toques repetidos con el mismo `aether.id` no vacío se
    deduplican para que una misma notificación nunca se enrute dos veces.
5.  **Modo en primer plano:** Con `"foreground": "banner"` (predeterminado), el
    sistema operativo muestra el banner del sistema aunque la aplicación esté
    abierta. Con `"foreground": "action"`, el banner del sistema se suprime
    mientras la aplicación está en primer plano y se ejecuta el manejador
    `onNotification` de la pantalla activa con
    `$event = { id, route, params, title, body }`.

## Transportes por plataforma

### Android (FCM)

Cuando `"android": { "transport": "fcm" }` está habilitado (el valor
predeterminado al activar `"notifications"`), `aether scaffold` y
`build_platform` generan:

-   `android.permission.POST_NOTIFICATIONS` y los metadatos de canales
    predeterminados en `AndroidManifest.xml`;
-   `AetherFcmMessagingService` y el adaptador `aether_push_fcm`
    (`AetherPushFcm`), que `AetherNotifications.configure` instala
    automáticamente.

Las clases `Activity` del host reenvían los intents de arranque y `onNewIntent`
mediante `AetherNotifications.handleLaunchIntent(intent)` (o
`AetherIntents.extractNotificationPayload(intent)`). Las aplicaciones que usen
un proveedor push alternativo en Android pueden asignar un `PushTransport`
personalizado a `AetherNotifications.transport`.

### iOS (APNs)

El SDK de iOS incluye un `ApnsPushTransport` sin dependencias externas basado en
`UNUserNotificationCenter` y `UIApplication.registerForRemoteNotifications()`, y
`aether scaffold` prepara `AetherApp.entitlements` con `aps-environment`.
Reenvía las devoluciones de llamada de APNs en tu `UIApplicationDelegate` (o
asocia `@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` directamente en
un `App` de SwiftUI):

<!-- snippet: host -->

```swift
import AetherUXSdk
import UIKit
import UserNotifications

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
  func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
  ) -> Bool {
    UNUserNotificationCenter.current().delegate = self
    AetherAppDelegate.recordLaunchOptions(launchOptions)
    return true
  }

  func application(
    _ application: UIApplication,
    didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    AetherAppDelegate.didRegister(deviceToken: deviceToken)
  }

  func application(
    _ application: UIApplication,
    didFailToRegisterForRemoteNotificationsWithError error: any Error
  ) {
    AetherAppDelegate.didFailToRegister(error: error)
  }
}
```

### Web (API W3C Push y Service Worker)

En la web, el servidor de Aether y las compilaciones estáticas sirven
`/_aether/sw.js` con la cabecera `Service-Worker-Allowed: /`. Cuando
`web.vapid_public_key` está configurado, el complemento diferido `notifications`
registra `/_aether/sw.js`, se suscribe mediante
`PushManager.subscribe({ userVisibleOnly: true, applicationServerKey })` y envía
el JSON serializado de `PushSubscription` como `token` con
`transport: "web_push"`.

## Puntos de enlace del servidor y envío push

El servidor de Aether expone de serie `POST /_aether/api/v1/push/register`,
`POST /_aether/api/v1/push/unregister` y `GET /_aether/sw.js` para gestionar el
registro de tokens entre plataformas.

Para enviar notificaciones a los clientes suscritos, realiza una solicitud HTTP
a la API de push o utiliza la CLI:

```bash
bin/aether push \
  --principal="user_123" \
  --title="New upload" \
  --body="Ada posted a new video" \
  --route="/watch" \
  --param="v=abc123"
```

O bien invoca el punto de enlace HTTP directamente:

```http
POST /_aether/api/v1/push/send HTTP/1.1
Host: app.example.com
Authorization: Bearer <push_server_secret>
Content-Type: application/json

{
  "principal": "user_123",
  "title": "New upload",
  "body": "Ada posted a new video",
  "route": "/watch",
  "params": {
    "v": "abc123"
  },
  "channel": "uploads"
}
```
