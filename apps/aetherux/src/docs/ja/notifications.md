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
sidebar_title: "プッシュ通知"
description: "FCM、APNs、Web Push の登録を設定し、sys.notifications の状態を読み取り、フォアグラウンド通知の処理と通知タップ時のルーティングを行います。"
layout: "default"
---

Aether は、Android（Firebase Cloud Messaging）、
iOS（APNs）、Web（VAPID と `/_aether/sw.js` を
用いた W3C Push API）、および Flutter にわたって、
プッシュ通知の権限取得、トークン登録、
フォアグラウンド処理、タップ時のディープリンクを
統一します。`aether_app_config.json` で
`"notifications"` を有効にせずに通知 API を使用
すると、警告 `AE2118` が出力されます。

## `notifications` を設定する

組み込みの
`/_aether/api/v1/push/{register,unregister}`
エンドポイントを使用するには、
`aether_app_config.json` で
`"notifications": true` を設定します。Android の
通知チャネル、Web Push の VAPID キー、
フォアグラウンド動作を設定する場合はオブジェクトを
指定します。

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

`auth.mode` が設定されている場合、カスタムの
`https://` の `register_endpoint` と
`unregister_endpoint` のオリジンは `auth.origins`
に自動的に追加され、登録リクエストにユーザーの認証
情報が含められます。

## レイアウトで権限の状態を読み取り登録する

| ダイアレクト | 状態（`permission`、`registered`） | アクションとフォアグラウンドハンドラ |
| :--- | :--- | :--- |
| **Compose** | `val (permission, registered) = rememberNotifications()` | `Aether.notifications.requestPermission(...)`、`register()`、`unregister()`、`Modifier.onNotification { ... }` |
| **SwiftUI** | `@Environment(\.aetherNotifications) private var n` | `n.requestPermission()`、`n.unregister()`、`.onNotification { ... }` |
| **JSX** | `const { permission, registered, requestPermission, register, unregister } = useNotifications()` | `requestPermission().then(() => register())`、`onNotification={(e) => ...}` |
| **Flutter** | `final n = useNotifications()` | `n.requestPermission()`、`n.register()`、`n.unregister()` |

*   **読み取り専用キー**:
    `sys.notifications.permission`（`"default"`、
    `"granted"`、`"denied"`、または
    `"provisional"`）と
    `sys.notifications.registered`（`boolean`）を
    使用できます。権限が `"granted"` または
    `"provisional"` になる前に `register()` を
    呼び出すと、ローカルで
    `"permission_not_granted"` として拒否されます。
*   **トークンのローテーションとアカウントの
    切り替え**: クライアントは
    `{ appVersion, locale, platform, token, transport }`
    を `register_endpoint` に POST し、OS による
    トークンローテーション時に自動的に再送信
    します。また、`sys.auth.account.id` が変更
    されるたびに、登録解除と再登録を自動的に
    行います。

## ペイロード形式とタップ時のルーティング

プラットフォーム固有の表示フィールドとあわせて
`aether` エンベロープを含めます。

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

*   **コールドスタート時とウォーム時のタップ**:
    コールドスタート時のタップでは、`default_route`
    ではなく対象ルート（`/watch?v=abc123`）で直接
    起動します。ウォーム時のタップでは、
    アクティブなルータースタックに対象ルートを
    プッシュします。対象ルートは `/` で始まり、
    `//` や `#` を含まず、既知のアプリルートに一致
    する必要があります。重複する `aether.id` の
    タップは無視されます。
*   **フォアグラウンドモード**: `"banner"`
    （デフォルト）はアプリ起動中に OS のバナーを
    表示します。`"action"` はバナーを抑制し、
    アクティブな画面で
    `$event = { id, route, params, title, body }`
    を伴う `onNotification` をディスパッチします。

## プラットフォーム別のトランスポートと配信

*   **Android（FCM）**: プロジェクトの雛形作成時に
    `POST_NOTIFICATIONS`、チャネルメタデータ、
    および `AetherFcmMessagingService` が生成
    されます。カスタムのホスト `Activity` クラスを
    使用する場合は、インテントを
    `AetherNotifications.handleLaunchIntent(intent)`
    に転送します（またはカスタムの
    `AetherNotifications.transport` を設定
    します）。
*   **iOS（APNs）**:
    `@UIApplicationDelegateAdaptor(AetherAppDelegate.self)`
    をアタッチするか、`UIApplicationDelegate` 内で
    コールバックを転送します。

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

*   **Web Push**: サーバーは
    `Service-Worker-Allowed: /` ヘッダー付きで
    `/_aether/sw.js` を配信し、
    `web.vapid_public_key` を使用して
    `PushManager.subscribe` 経由で購読します。
*   **プッシュ通知を送信する**:
    `Authorization: Bearer <secret>` を付与して
    `POST /_aether/api/v1/push/send` を呼び出すか、
    次のコマンドを実行します。

```bash
aether push --principal="user_123" --title="New upload" \
  --body="Ada posted a video" --route="/watch" --param="v=abc123"
```

## 次のステップ

*   [認証](auth)でユーザーアカウントを紐づけます。
*   [サーバーを設定する](server)でサーバー
    エンドポイントを設定します。
