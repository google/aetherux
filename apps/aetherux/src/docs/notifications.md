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
layout: "default"
---

Aether provides a unified push notification contract across Android (Firebase
Cloud Messaging), iOS (Apple Push Notification service), Web (W3C Push API
with VAPID and a runtime-served Service Worker), Windows (Windows Push
Notification Services / `AppNotificationManager`), and Flutter. Layouts read
permission and registration state through `useNotifications()` or
`rememberNotifications()`, prompt for permission or register device tokens
through `Aether.notifications.*`, handle foreground arrivals with
`onNotification`, and route notification taps directly into the app's
navigation stack.

## Configuring push notifications (`aether_app_config.json`)

By convention, setting `"notifications": true` enables push notifications using
Aether's built-in versioned endpoints:

-   `register_endpoint`: `"/_aether/api/v1/push/register"`
-   `unregister_endpoint`: `"/_aether/api/v1/push/unregister"`

```json
{
  "notifications": true
}
```

When you need Android notification channels, a Web Push VAPID public key,
foreground action routing, or custom external registration endpoints, pass a
configuration object:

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

### Configuration rules (`STATE_SEMANTICS.md` §25)

1.  **Convention over configuration:** Omitting `register_endpoint` or
    `unregister_endpoint` defaults them to `"/_aether/api/v1/push/register"` and
    `"/_aether/api/v1/push/unregister"`. Unversioned `/_aether/` push URLs
    outside `/_aether/api/v1/` are rejected.
2.  **Custom endpoints and credential attachment:** Either endpoint may be
    overridden with a `/` path or an `https://` origin URL
    (`http://localhost[:port]` in local development). When `auth.mode` is
    enabled, custom `https://` push endpoint origins are automatically added to
    `AuthPolicy.origins` so registration and unregistration requests carry the
    user's credentials.
3.  **Diagnostic `AE2118`:** Using `useNotifications()`,
    `rememberNotifications()`, `Aether.notifications.*`, or `onNotification`
    when `"notifications"` is not enabled in `aether_app_config.json` emits
    compiler warning `AE2118`.

## Reading notification state and registering in layouts

Layouts read `sys.notifications.*` and dispatch `COMMAND_TYPE_NOTIFICATIONS`
operations (`request_permission`, `register`, `unregister`) through
`rememberNotifications()` in Compose, `@Environment(\.aetherNotifications)` in
SwiftUI, `useNotifications()` in JSX, or `useNotifications()` /
`Aether.notifications.*` in Flutter:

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

### Read-only state keys

| Key                            | Type      | Value                          |
| :----------------------------- | :-------- | :----------------------------- |
| `sys.notifications.permission` | `string`  | `"default"`, `"granted"`,      |
:                                :           : `"denied"`, or `"provisional"` :
| `sys.notifications.registered` | `boolean` | `true` after a `2xx`           |
:                                :           : registration response,         :
:                                :           : otherwise `false`              :

Direct writes to `sys.notifications` or `sys.notifications.*` from layout
commands, scripts, or server state deltas are rejected by the state store.

### Registration and account-switch lifecycle

-   **Permission prerequisite:** `register()` requires
    `sys.notifications.permission` to be `"granted"` or `"provisional"`. If
    permission is `"default"` or `"denied"`, `register()` rejects with
    `$event.error = "permission_not_granted"` without making a network request.
-   **Unified registration body:** Every platform posts JSON to
    `<register_endpoint>` and `<unregister_endpoint>`:

    ```json
    {
      "appVersion": "1.2.0",
      "locale": "en-US",
      "platform": "android",
      "token": "<device_token_or_web_push_subscription_json>",
      "transport": "fcm"
    }
    ```

-   **Token rotation:** When the OS push transport rotates its device token
    while `sys.notifications.registered` is `true`, the client automatically
    posts the updated token to `<register_endpoint>`.

-   **Account change:** Whenever `sys.auth.account.id` changes, the client
    unregisters the previous account's binding, resets
    `sys.notifications.registered` to `false`, and when transitioning to a new
    signed-in account with granted permission, automatically registers the
    device token under the new account's credentials.

## Notification payload and tap routing

Push notifications carry an `aether` envelope alongside platform display fields:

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

### Tap routing rules (`STATE_SEMANTICS.md` §25 rule 3)

1.  **Cold start:** Tapping a notification when the app is not running boots the
    app directly onto the resolved notification route (for example,
    `/watch?v=abc123`) instead of `default_route`.
2.  **Warm tap:** Tapping a notification while the app is running navigates the
    active router stack to the resolved route.
3.  **Route allowlist validation:** The target `route` must start with `/`, must
    not start with `//` or contain `#`, and must match a route in the app's
    route table. External URLs or unknown routes are ignored.
4.  **Deduplication:** Repeated taps carrying the same non-empty `aether.id` are
    deduplicated so a single notification is never routed twice.
5.  **Foreground mode:** When `"foreground": "banner"` (the default), the OS
    displays the system banner even while the app is open. When
    `"foreground": "action"`, the system banner is suppressed while the app is
    in the foreground and the active screen's `onNotification` handler runs with
    `$event = { id, route, params, title, body }`.

## Platform transports

### Android (FCM)

When `"android": { "transport": "fcm" }` is enabled (the default when
`"notifications"` is enabled), `aether scaffold` and `build_platform` generate:

-   `android.permission.POST_NOTIFICATIONS` and default channel metadata in
    `AndroidManifest.xml`;
-   `AetherFcmMessagingService` and the `aether_push_fcm` adapter
    (`AetherPushFcm`), which `AetherNotifications.configure` installs
    automatically.

Host `Activity` classes forward launch and `onNewIntent` intents through
`AetherNotifications.handleLaunchIntent(intent)` (or
`AetherIntents.extractNotificationPayload(intent)`). Apps using an alternative
Android push provider can assign a custom `PushTransport` to
`AetherNotifications.transport`.

### iOS (APNs)

The iOS SDK includes a zero-dependency `ApnsPushTransport` backed by
`UNUserNotificationCenter` and `UIApplication.registerForRemoteNotifications()`,
and `aether scaffold` stages `AetherApp.entitlements` with `aps-environment`.
Forward APNs callbacks in your `UIApplicationDelegate` (or attach
`@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` directly in a SwiftUI
`App`):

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

### Web (W3C Push API & Service Worker)

On the web, the Aether server and static builds serve `/_aether/sw.js` with the
`Service-Worker-Allowed: /` header. When `web.vapid_public_key` is configured,
the lazy `notifications` plugin registers `/_aether/sw.js`, subscribes via
`PushManager.subscribe({ userVisibleOnly: true, applicationServerKey })`, and
sends the serialized `PushSubscription` JSON as `token` with
`transport: "web_push"`.

## Server endpoints and push dispatch

The Aether server mounts `POST /_aether/api/v1/push/register`,
`POST /_aether/api/v1/push/unregister`, and `GET /_aether/sw.js` out of the box,
managing token registration across platforms.

To send notifications to subscribed clients, dispatch an HTTP request to the push API
or use the CLI:

```bash
bin/aether push \
  --principal="user_123" \
  --title="New upload" \
  --body="Ada posted a new video" \
  --route="/watch" \
  --param="v=abc123"
```

Or invoke the HTTP endpoint directly:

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
