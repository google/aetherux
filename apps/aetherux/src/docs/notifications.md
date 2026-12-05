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
title: "Push notifications"
sidebar_title: "Push notifications"
description: "Configure FCM, APNs, and Web Push registration, read sys.notifications state, handle foreground alerts, and route notification taps."
layout: "default"
---

Aether unifies push notification permission, token registration, foreground
handling, and tap deep-linking across Android (Firebase Cloud Messaging), iOS
(APNs), Web (W3C Push API with VAPID and `/_aether/sw.js`), and Flutter. Using
notification APIs without enabling `"notifications"` in `aether_app_config.json`
emits warning `AE2118`.

## Configure `notifications`

Set `"notifications": true` in `aether_app_config.json` to use the built-in
`/_aether/api/v1/push/{register,unregister}` endpoints, or pass an object to
configure Android channels, Web Push VAPID keys, and foreground behavior:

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

Custom `https://` `register_endpoint` and `unregister_endpoint` origins are
automatically added to `auth.origins` when `auth.mode` is set so registration
requests include user credentials.

## Read permission state and register in layouts

| Dialect | State (`permission`, `registered`) | Actions and foreground handler |
| :--- | :--- | :--- |
| **Compose** | `val (permission, registered) = rememberNotifications()` | `Aether.notifications.requestPermission(...)`, `register()`, `unregister()`, `Modifier.onNotification { ... }` |
| **SwiftUI** | `@Environment(\.aetherNotifications) private var n` | `n.requestPermission()`, `n.unregister()`, `.onNotification { ... }` |
| **JSX** | `const { permission, registered, requestPermission, register, unregister } = useNotifications()` | `requestPermission().then(() => register())`, `onNotification={(e) => ...}` |
| **Flutter** | `final n = useNotifications()` | `n.requestPermission()`, `n.register()`, `n.unregister()` |

*   **Read-only keys**: `sys.notifications.permission` (`"default"`,
    `"granted"`, `"denied"`, or `"provisional"`) and
    `sys.notifications.registered` (`boolean`). Calling `register()` before
    permission is `"granted"` or `"provisional"` rejects locally with
    `"permission_not_granted"`.
*   **Token rotation and account switches**: Clients post
    `{ appVersion, locale, platform, token, transport }` to `register_endpoint`,
    re-post automatically on OS token rotation, and unregister + re-register
    automatically whenever `sys.auth.account.id` changes.

## Payload format and tap routing

Include an `aether` envelope alongside platform display fields:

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

*   **Cold and warm taps**: Cold-start taps boot directly onto the target route
    (`/watch?v=abc123`) instead of `default_route`; warm taps push onto the
    active router stack. Targets must start with `/`, omit `//` and `#`, and
    match a known app route; duplicate `aether.id` taps are ignored.
*   **Foreground mode**: `"banner"` (default) shows the OS banner while open;
    `"action"` suppresses the banner and dispatches `onNotification` on the
    active screen with `$event = { id, route, params, title, body }`.

## Platform transports and dispatch

*   **Android (FCM)**: Scaffolding generates `POST_NOTIFICATIONS`, channel
    metadata, and `AetherFcmMessagingService`. Custom host `Activity` classes
    forward intents to `AetherNotifications.handleLaunchIntent(intent)` (or set
    a custom `AetherNotifications.transport`).
*   **iOS (APNs)**: Attach
    `@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` or forward callbacks
    in your `UIApplicationDelegate`:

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

*   **Web Push**: The server serves `/_aether/sw.js` with
    `Service-Worker-Allowed: /` and subscribes via `PushManager.subscribe` using
    `web.vapid_public_key`.
*   **Send a push notification**: Call `POST /_aether/api/v1/push/send` with
    `Authorization: Bearer <secret>` or run:

```bash
aether push --principal="user_123" --title="New upload" \
  --body="Ada posted a video" --route="/watch" --param="v=abc123"
```

## What's next

*   Bind user accounts in [Authentication](auth).
*   Configure server endpoints in [Configure the server](server).
