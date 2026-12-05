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
sidebar_title: "Notificaciones push"
description: "Configura el registro de FCM, APNs y Web Push, lee el estado de sys.notifications, controla alertas en primer plano y enruta toques en notificaciones."
layout: "default"
---

Aether unifica los permisos de notificaciones push, el registro de
tokens, el manejo en primer plano y los enlaces profundos al tocar
notificaciones en Android (Firebase Cloud Messaging), iOS (APNs), la web
(W3C Push API con VAPID y `/_aether/sw.js`) y Flutter. Usar las API de
notificaciones sin habilitar `"notifications"` en
`aether_app_config.json` emite la advertencia `AE2118`.

## Configurar `notifications`

Establece `"notifications": true` en `aether_app_config.json` para usar
los endpoints integrados `/_aether/api/v1/push/{register,unregister}`, o
pasa un objeto para configurar canales de Android, claves VAPID de Web
Push y el comportamiento en primer plano:

```json
{
  "notifications": {
    "enabled": true,
    "foreground": "banner",
    "android": {
      "transport": "fcm",
      "channels": [
        { "id": "uploads", "name": "New uploads", "importance": "high" }
      ]
    },
    "web": {
      "vapid_public_key": "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U"
    }
  }
}
```

Los orígenes `https://` personalizados de `register_endpoint` y
`unregister_endpoint` se agregan automáticamente a `auth.origins` cuando
se define `auth.mode`, de modo que las solicitudes de registro incluyan
las credenciales del usuario.

## Leer el estado de permisos y registrarse en los diseños

| Dialecto | Estado (`permission`, `registered`) | Acciones y controlador en primer plano |
| :--- | :--- | :--- |
| **Compose** | `val (permission, registered) = rememberNotifications()` | `Aether.notifications.requestPermission(...)`, `register()`, `unregister()`, `Modifier.onNotification { ... }` |
| **SwiftUI** | `@Environment(\.aetherNotifications) private var n` | `n.requestPermission()`, `n.unregister()`, `.onNotification { ... }` |
| **JSX** | `const { permission, registered, requestPermission, register, unregister } = useNotifications()` | `requestPermission().then(() => register())`, `onNotification={(e) => ...}` |
| **Flutter** | `final n = useNotifications()` | `n.requestPermission()`, `n.register()`, `n.unregister()` |

*   **Claves de solo lectura**: `sys.notifications.permission`
    (`"default"`, `"granted"`, `"denied"` o `"provisional"`) y
    `sys.notifications.registered` (`boolean`). Llamar a `register()`
    antes de que el permiso sea `"granted"` o `"provisional"` falla
    localmente con `"permission_not_granted"`.
*   **Rotación de tokens y cambios de cuenta**: Los clientes envían
    `{ appVersion, locale, platform, token, transport }` a
    `register_endpoint`, vuelven a enviarlo automáticamente cuando el
    sistema operativo rota el token y anulan y repiten el registro
    automáticamente cada vez que cambia `sys.auth.account.id`.

## Formato de carga útil y enrutamiento de toques

Incluye un contenedor `aether` junto con los campos de visualización de
la plataforma:

```json
{
  "aether": {
    "id": "notif_42",
    "route": "/watch",
    "params": { "v": "abc123" },
    "channel": "uploads"
  }
}
```

*   **Toques en frío y en caliente**: Los toques con inicio en frío
    arrancan directamente en la ruta de destino (`/watch?v=abc123`) en
    lugar de `default_route`; los toques en caliente agregan la ruta a
    la pila activa del enrutador. Los destinos deben comenzar con `/`,
    omitir `//` y `#`, y coincidir con una ruta conocida de la app; los
    toques con un `aether.id` duplicado se ignoran.
*   **Modo en primer plano**: `"banner"` (predeterminado) muestra el
    banner del sistema operativo mientras la app está abierta;
    `"action"` suprime el banner y despacha `onNotification` en la
    pantalla activa con `$event = { id, route, params, title, body }`.

## Transportes de plataforma y envío

*   **Android (FCM)**: La generación de estructura crea
    `POST_NOTIFICATIONS`, metadatos de canales y
    `AetherFcmMessagingService`. Las clases `Activity` personalizadas
    del host reenvían intents a
    `AetherNotifications.handleLaunchIntent(intent)` (o configuran un
    `AetherNotifications.transport` personalizado).
*   **iOS (APNs)**: Adjunta
    `@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` o reenvía
    las devoluciones de llamada en tu `UIApplicationDelegate`:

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

*   **Web Push**: El servidor sirve `/_aether/sw.js` con
    `Service-Worker-Allowed: /` y realiza la suscripción mediante
    `PushManager.subscribe` usando `web.vapid_public_key`.
*   **Enviar una notificación push**: Llama a
    `POST /_aether/api/v1/push/send` con
    `Authorization: Bearer <secret>` o ejecuta:

```bash
aether push --principal="user_123" --title="New upload" \
  --body="Ada posted a video" --route="/watch" --param="v=abc123"
```

## Siguientes pasos

*   Vincula cuentas de usuario en [Autenticación](auth).
*   Configura endpoints del servidor en [Configurar el servidor](server).
