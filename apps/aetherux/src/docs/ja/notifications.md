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
title: "プッシュ通知"
layout: "default"
---

Aether は、Android（Firebase Cloud Messaging）、iOS（Apple Push Notification
service）、Web（VAPID とランタイム配信の Service Worker を用いた W3C Push API）、Windows（Windows
Push Notification Services / `AppNotificationManager`）、および Flutter
にわたる統一されたプッシュ通知コントラクトを提供します。レイアウトからは `useNotifications()` または
`rememberNotifications()` で権限・登録ステートを読み取り、`Aether.notifications.*` で権限リクエストやデバイス
トークン登録を行い、`onNotification` でフォアグラウンド受信を処理し、通知タップをアプリのナビゲーション スタックへ直接ルーティングできます。

## プッシュ通知の設定（`aether_app_config.json`）

規約により、`"notifications": true` を設定すると Aether 組み込みのバージョン付きエンドポイントでプッシュ通知が有効になります。

-   `register_endpoint`: `"/_aether/api/v1/push/register"`
-   `unregister_endpoint`: `"/_aether/api/v1/push/unregister"`

```json
{
  "notifications": true
}
```

Android の通知チャンネル、Web Push の VAPID 公開鍵、フォアグラウンド アクション
ルーティング、または外部のカスタム登録エンドポイントが必要な場合は、設定オブジェクトを指定します。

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

### 設定ルール（`STATE_SEMANTICS.md` §25）

1.  **設定より規約:** `register_endpoint` または `unregister_endpoint` を省略すると、デフォルトの
    `"/_aether/api/v1/push/register"` と `"/_aether/api/v1/push/unregister"`
    が使用されます。`/_aether/api/v1/` 以外のバージョンなし `/_aether/` プッシュ URL は拒否されます。
2.  **カスタム エンドポイントと認証情報の付与:** いずれのエンドポイントも `/` から始まるパスまたは `https://` オリジン
    URL（ローカル開発では `http://localhost[:port]`）で上書きできます。`auth.mode` が有効な場合、カスタム
    `https://` プッシュ エンドポイントのオリジンは自動的に `AuthPolicy.origins`
    へ追加され、登録・登録解除リクエストにユーザーの認証情報が付与されます。
3.  **診断 `AE2118`:** `aether_app_config.json` で `"notifications"` が有効になっていない状態で
    `useNotifications()`、`rememberNotifications()`、`Aether.notifications.*`、または
    `onNotification` を使用すると、コンパイラ警告 `AE2118` が出力されます。

## レイアウトでの通知ステートの読み取りと登録

レイアウトからは、Compose の `rememberNotifications()`、SwiftUI の
`@Environment(\.aetherNotifications)`、JSX の `useNotifications()`、または Flutter の
`useNotifications()` を使って `sys.notifications.*`
を読み取り、`COMMAND_TYPE_NOTIFICATIONS`
操作（`request_permission`、`register`、`unregister`）を発行します。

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

### 読み取り専用ステートキー

| キー                             | 型         | 値                        |
| :----------------------------- | :-------- | :----------------------- |
| `sys.notifications.permission` | `string`  | `"default"`、`"granted"`、 |
:                                :           : `"denied"`、または           :
:                                :           : `"provisional"`          :
| `sys.notifications.registered` | `boolean` | `2xx` の登録応答後は `true`、    |
:                                :           : それ以外は `false`            :

レイアウト コマンド、スクリプト、またはサーバーのステート デルタから `sys.notifications` や `sys.notifications.*`
へ直接書き込もうとすると、ステート ストアによって拒否されます。

### 登録とアカウント切り替えのライフサイクル

-   **権限の前提条件:** `register()` を実行するには `sys.notifications.permission` が
    `"granted"` または `"provisional"` である必要があります。`"default"` または `"denied"`
    の場合、ネットワーク リクエストを行わずに `$event.error = "permission_not_granted"` で失敗します。
-   **統一された登録ボディ:** すべてのプラットフォームが `<register_endpoint>` および
    `<unregister_endpoint>` に同じ形式の JSON を `POST` します。

    ```json
    {
      "appVersion": "1.2.0",
      "locale": "en-US",
      "platform": "android",
      "token": "<device_token_or_web_push_subscription_json>",
      "transport": "fcm"
    }
    ```

-   **トークン ローテーション:** `sys.notifications.registered` が `true` の間に OS のプッシュ
    トランスポートがデバイス トークンを更新すると、クライアントは更新後のトークンを自動的に `<register_endpoint>` へ再送信します。

-   **アカウント変更:** `sys.auth.account.id` が変化するたびに、クライアントは前のアカウントの紐付けを登録解除して
    `sys.notifications.registered` を `false`
    に戻し、通知権限が付与された状態で新しいアカウントへサインインした場合は新しいアカウントの認証情報でデバイス トークンを自動登録します。

## 通知ペイロードとタップ ルーティング

プッシュ通知にはプラットフォーム固有の表示フィールドとあわせて `aether` エンベロープを含めます。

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

### タップ ルーティングのルール（`STATE_SEMANTICS.md` §25 ルール 3）

1.  **コールド スタート:** アプリ未起動時に通知をタップすると、`default_route` ではなく解決された通知ルート（例:
    `/watch?v=abc123`）でアプリが直接起動します。
2.  **ウォーム タップ:** アプリ起動中に通知をタップすると、アクティブなルーター スタックが解決されたルートへ遷移します。
3.  **ルート許可リスト検証:** 遷移先の `route` は `/` で始まり、`//` で始まらず、`#` を含まず、かつアプリのルート
    テーブル内のルートと一致する必要があります。外部 URL や未知のルートは無視されます。
4.  **重複排除:** 空でない同じ `aether.id` を持つ重複タップは除外され、1 件の通知が二重にルーティングされることはありません。
5.  **フォアグラウンド モード:** `"foreground": "banner"`（デフォルト）の場合、アプリが開いていても OS のシステム
    バナーが表示されます。`"foreground": "action"` の場合、フォアグラウンド中はシステム バナーが抑止され、アクティブ画面の
    `onNotification` ハンドラが `$event = { id, route, params, title, body }`
    で実行されます。

## プラットフォーム別トランスポート

### Android（FCM）

`"android": { "transport": "fcm" }` が有効な場合（`"notifications"`
有効時のデフォルト）、`aether scaffold` と `build_platform` は次を生成します。

-   `AndroidManifest.xml` 内の `android.permission.POST_NOTIFICATIONS` とデフォルト
    チャンネルのメタデータ
-   `AetherFcmMessagingService` と、`AetherNotifications.configure` が自動インストールする
    `aether_push_fcm` アダプタ（`AetherPushFcm`）

ホスト側の `Activity` クラスでは、起動時および `onNewIntent` のインテントを
`AetherNotifications.handleLaunchIntent(intent)`（または
`AetherIntents.extractNotificationPayload(intent)`）へ渡します。別の Android プッシュ
プロバイダを使うアプリでは、`AetherNotifications.transport` にカスタム `PushTransport` を設定できます。

### iOS（APNs）

iOS SDK には `UNUserNotificationCenter` と
`UIApplication.registerForRemoteNotifications()` に基づく外部依存ゼロの `ApnsPushTransport`
が含まれており、`aether scaffold` が `aps-environment` を含む `AetherApp.entitlements`
を生成します。`UIApplicationDelegate` で APNs コールバックを転送してください（SwiftUI の `App` では
`@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` を直接付与することもできます）。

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

### Web（W3C Push API と Service Worker）

ウェブでは、Aether サーバーおよび静的ビルドが `Service-Worker-Allowed: /` ヘッダー付きで `/_aether/sw.js`
を配信します。`web.vapid_public_key` が設定されている場合、遅延読み込みされる `notifications` プラグインが
`/_aether/sw.js`
を登録し、`PushManager.subscribe({ userVisibleOnly: true, applicationServerKey })`
で購読して、シリアライズされた `PushSubscription` JSON を
`token`（`transport: "web_push"`）として送信します。

## サーバー エンドポイントとプッシュ送信

Aether サーバーは標準で
`POST /_aether/api/v1/push/register`、`POST /_aether/api/v1/push/unregister`、`GET /_aether/sw.js`
をマウントし、プラットフォーム横断でトークン登録を管理します。

購読済みクライアントへ通知を送信するには、プッシュ API へ HTTP リクエストを送るか CLI を使用します。

```bash
bin/aether push \
  --principal="user_123" \
  --title="New upload" \
  --body="Ada posted a new video" \
  --route="/watch" \
  --param="v=abc123"
```

または HTTP エンドポイントを直接呼び出します。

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
