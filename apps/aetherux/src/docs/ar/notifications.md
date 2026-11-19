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
title: "الإشعارات الفورية"
layout: "default"
---

يوفّر Aether عقدًا موحّدًا للإشعارات الفورية عبر Android (Firebase Cloud
Messaging)، وiOS (خدمة إشعارات Apple الفورية APNs)، والويب (واجهة W3C Push API
مع VAPID وService Worker يقدّمه وقت التشغيل)، وWindows (خدمات إشعارات Windows
الفورية / `AppNotificationManager`)، وFlutter. تقرأ التخطيطات حالة الإذن
والتسجيل عبر `useNotifications()` أو `rememberNotifications()`، وتطلب الإذن أو
تسجّل رموز الأجهزة عبر `Aether.notifications.*`، وتعالج الإشعارات الواردة في
الواجهة الأمامية بواسطة `onNotification`، وتوجّه النقر على الإشعارات مباشرةً إلى
مكدس التنقّل في التطبيق.

## إعداد الإشعارات الفورية (`aether_app_config.json`)

بموجب العرف، يفعّل ضبط `"notifications": true` الإشعارات الفورية باستخدام نقطتَي
النهاية المدمجتين المزوّدتين بإصدار في Aether:

-   `register_endpoint`: `"/_aether/api/v1/push/register"`
-   `unregister_endpoint`: `"/_aether/api/v1/push/unregister"`

```json
{
  "notifications": true
}
```

وعندما تحتاج إلى قنوات إشعارات Android، أو مفتاح VAPID عام لإشعارات الويب، أو
توجيه إجراءات الواجهة الأمامية، أو نقاط نهاية تسجيل خارجية مخصّصة، مرّر كائن
إعداد كاملًا:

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

### قواعد الإعداد (`STATE_SEMANTICS.md` §25)

1.  **العرف قبل الإعداد:** يؤدي إغفال `register_endpoint` أو
    `unregister_endpoint` إلى اعتماد القيمتين الافتراضيتين
    `"/_aether/api/v1/push/register"` و`"/_aether/api/v1/push/unregister"`،
    بينما تُرفض عناوين `/_aether/` غير المزوّدة بإصدار خارج `/_aether/api/v1/`.
2.  **نقاط النهاية المخصّصة وإرفاق بيانات الاعتماد:** يمكن استبدال أيٍّ من
    نقطتَي النهاية بمسار يبدأ بـ `/` أو بعنوان مصدر `https://`
    (`http://localhost[:port]` أثناء التطوير المحلي). وعند تفعيل `auth.mode`،
    تُضاف مصادر `https://` المخصّصة للإشعارات تلقائيًا إلى `AuthPolicy.origins`
    كي تحمل طلبات التسجيل وإلغاء التسجيل بيانات اعتماد المستخدم.
3.  **التشخيص `AE2118`:** يؤدي استخدام `useNotifications()` أو
    `rememberNotifications()` أو `Aether.notifications.*` أو `onNotification`
    دون تفعيل `"notifications"` في `aether_app_config.json` إلى إصدار تحذير
    المترجم `AE2118`.

## قراءة حالة الإشعارات والتسجيل داخل التخطيطات

تقرأ التخطيطات `sys.notifications.*` وترسل أوامر `COMMAND_TYPE_NOTIFICATIONS`
(`request_permission` و`register` و`unregister`) عبر `rememberNotifications()`
في Compose، أو `@Environment(\.aetherNotifications)` في SwiftUI، أو
`useNotifications()` في JSX، أو `useNotifications()` في Flutter:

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

### مفاتيح الحالة للقراءة فقط

| المفتاح                        | النوع     | القيمة                         |
| :----------------------------- | :-------- | :----------------------------- |
| `sys.notifications.permission` | `string`  | `"default"` أو `"granted"` أو  |
:                                :           : `"denied"` أو `"provisional"`  :
| `sys.notifications.registered` | `boolean` | `true` بعد استجابة تسجيل ناجحة |
:                                :           : برمز `2xx`، وإلا `false`       :

يرفض مخزن الحالة أي كتابة مباشرة إلى `sys.notifications` أو
`sys.notifications.*` من أوامر التخطيط أو السكربتات أو تعديلات حالة الخادم.

### دورة حياة التسجيل وتبديل الحساب

-   **شرط الإذن المسبق:** يتطلّب `register()` أن تكون قيمة
    `sys.notifications.permission` هي `"granted"` أو `"provisional"`. وإذا كان
    الإذن `"default"` أو `"denied"`، يرفض `register()` العملية مع
    `$event.error = "permission_not_granted"` دون إجراء أي طلب شبكي.
-   **صيغة طلب التسجيل الموحّدة:** ترسل جميع المنصات كائن JSON نفسه إلى
    `<register_endpoint>` و`<unregister_endpoint>`:

    ```json
    {
      "appVersion": "1.2.0",
      "locale": "en-US",
      "platform": "android",
      "token": "<device_token_or_web_push_subscription_json>",
      "transport": "fcm"
    }
    ```

-   **تدوير الرمز (Token rotation):** عندما يجدّد ناقل الإشعارات في نظام التشغيل
    رمز الجهاز بينما تكون `sys.notifications.registered` مساوية لـ `true`، يرسل
    العميل الرمز المحدّث تلقائيًا إلى `<register_endpoint>`.

-   **تغيّر الحساب:** كلما تغيّر `sys.auth.account.id`، يلغي العميل تسجيل ربط
    الحساب السابق، ويعيد ضبط `sys.notifications.registered` إلى `false`، وعند
    الانتقال إلى حساب جديد مسجّل الدخول مع إذن ممنوح يسجّل رمز الجهاز تلقائيًا
    تحت بيانات اعتماد الحساب الجديد.

## حمولة الإشعار وتوجيه النقر

تحمل الإشعارات الفورية غلاف `aether` إلى جانب حقول العرض الخاصة بكل منصة:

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

### قواعد توجيه النقر (`STATE_SEMANTICS.md` §25 القاعدة 3)

1.  **التشغيل البارد:** يؤدي النقر على إشعار عندما لا يكون التطبيق قيد التشغيل
    إلى إقلاع التطبيق مباشرةً على مسار الإشعار المحلول (مثل `/watch?v=abc123`)
    بدلًا من `default_route`.
2.  **النقر الدافئ:** يؤدي النقر على إشعار أثناء عمل التطبيق إلى توجيه مكدس
    الموجّه النشط نحو المسار المحلول.
3.  **التحقّق من قائمة المسارات المسموحة:** يجب أن يبدأ `route` المستهدف بـ `/`،
    وألا يبدأ بـ `//` أو يحتوي على `#`، وأن يطابق مسارًا في جدول مسارات التطبيق؛
    وتُتجاهل عناوين URL الخارجية والمسارات غير المعروفة.
4.  **منع التكرار:** تُزال النقرات المتكررة التي تحمل المعرّف `aether.id` غير
    الفارغ نفسه بحيث لا يُوجَّه الإشعار الواحد مرتين أبدًا.
5.  **وضع الواجهة الأمامية:** عند ضبط `"foreground": "banner"` (الافتراضي)، يعرض
    نظام التشغيل شريط التنبيه حتى أثناء فتح التطبيق. أمّا عند ضبط
    `"foreground": "action"` فيُحجب شريط النظام طالما كان التطبيق في الواجهة
    الأمامية ويعمل معالج `onNotification` للشاشة النشطة مع
    `$event = { id, route, params, title, body }`.

## نواقل المنصات

### Android (FCM)

عند تفعيل `"android": { "transport": "fcm" }` (وهو السلوك الافتراضي عند تفعيل
`"notifications"`)، يولّد كلٌّ من `aether scaffold` و`build_platform` ما يلي:

-   إذن `android.permission.POST_NOTIFICATIONS` وبيانات القنوات الافتراضية في
    `AndroidManifest.xml`؛
-   الخدمة `AetherFcmMessagingService` ومحوّل `aether_push_fcm`
    (`AetherPushFcm`) الذي يثبّته `AetherNotifications.configure` تلقائيًا.

تمرّر فئات `Activity` في التطبيق المضيف نوايا الإقلاع و`onNewIntent` عبر
`AetherNotifications.handleLaunchIntent(intent)` (أو
`AetherIntents.extractNotificationPayload(intent)`). ويمكن للتطبيقات التي تستخدم
موفّر إشعارات بديلًا على Android إسناد `PushTransport` مخصّص إلى
`AetherNotifications.transport`.

### iOS (APNs)

تتضمّن حزمة iOS SDK ناقل `ApnsPushTransport` خاليًا من الاعتماديات الخارجية
ومبنيًا على `UNUserNotificationCenter`
و`UIApplication.registerForRemoteNotifications()`، كما يجهّز `aether scaffold`
ملف `AetherApp.entitlements` بصلاحية `aps-environment`. مرّر استدعاءات APNs في
`UIApplicationDelegate` (أو اربط
`@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` مباشرةً داخل هيكل `App`
في SwiftUI):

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

### الويب (W3C Push API وService Worker)

على الويب، يقدّم خادم Aether والبناءات الثابتة المسار `/_aether/sw.js` مع
الترويسة `Service-Worker-Allowed: /`. وعند ضبط `web.vapid_public_key`، تسجّل
إضافة `notifications` المحمّلة عند الطلب العامل `/_aether/sw.js`، وتشترك عبر
`PushManager.subscribe({ userVisibleOnly: true, applicationServerKey })`، وترسل
تمثيل JSON المتسلسل لكائن `PushSubscription` في الحقل `token` مع
`transport: "web_push"`.

## نقاط نهاية الخادم وإرسال الإشعارات

يركّب خادم Aether المسارات `POST /_aether/api/v1/push/register`
و`POST /_aether/api/v1/push/unregister` و`GET /_aether/sw.js` جاهزةً للاستخدام
لإدارة تسجيل الرموز عبر جميع المنصات.

لإرسال إشعارات إلى العملاء المشتركين، أرسل طلب HTTP إلى واجهة الإشعارات أو
استخدم أداة سطر الأوامر:

```bash
bin/aether push \
  --principal="user_123" \
  --title="New upload" \
  --body="Ada posted a new video" \
  --route="/watch" \
  --param="v=abc123"
```

أو استدعِ نقطة نهاية HTTP مباشرةً:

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
