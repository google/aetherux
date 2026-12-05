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
sidebar_title: "الإشعارات الفورية"
description: "اضبط تسجيل FCM وAPNs وWeb Push، واقرأ حالة sys.notifications، وعالج تنبيهات المقدمة، ووجّه النقرات على الإشعارات."
layout: "default"
---

يوحّد Aether أذونات الإشعارات الفورية، وتسجيل الرموز المميزة (tokens)،
ومعالجة الإشعارات في المقدمة، والربط العميق عند النقر عبر Android
(خدمة Firebase Cloud Messaging)، وiOS (خدمة APNs)، والويب (واجهة W3C Push
API مع VAPID و`/_aether/sw.js`)، وFlutter. ويؤدي استخدام واجهات برمجة
تطبيقات الإشعارات دون تفعيل `"notifications"` في الملف
`aether_app_config.json` إلى إصدار التحذير `AE2118`.

## ضبط `notifications`

اضبط `"notifications": true` في الملف `aether_app_config.json` لاستخدام
نقطتي النهاية المدمجتين `/_aether/api/v1/push/{register,unregister}`، أو
مرّر كائناً لضبط قنوات Android ومفاتيح VAPID لـ Web Push وسلوك المقدمة:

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

تُضاف أصول `https://` المخصّصة لكل من `register_endpoint`
و`unregister_endpoint` تلقائياً إلى `auth.origins` عند ضبط `auth.mode`
حتى تتضمن طلبات التسجيل بيانات اعتماد المستخدم.

## قراءة حالة الإذن والتسجيل في التخطيطات

| الصيغة | الحالة (`permission`، `registered`) | الإجراءات ومعالج المقدمة |
| :--- | :--- | :--- |
| **Compose** | `val (permission, registered) = rememberNotifications()` | `Aether.notifications.requestPermission(...)`، `register()`، `unregister()`، `Modifier.onNotification { ... }` |
| **SwiftUI** | `@Environment(\.aetherNotifications) private var n` | `n.requestPermission()`، `n.unregister()`، `.onNotification { ... }` |
| **JSX** | `const { permission, registered, requestPermission, register, unregister } = useNotifications()` | `requestPermission().then(() => register())`، `onNotification={(e) => ...}` |
| **Flutter** | `final n = useNotifications()` | `n.requestPermission()`، `n.register()`، `n.unregister()` |

*   **المفاتيح المخصّصة للقراءة فقط**: `sys.notifications.permission`
    (`"default"` أو `"granted"` أو `"denied"` أو `"provisional"`)
    و`sys.notifications.registered` (`boolean`). يؤدي استدعاء
    `register()` قبل أن تصبح حالة الإذن `"granted"` أو `"provisional"`
    إلى رفض الطلب محلياً بالخطأ `"permission_not_granted"`.
*   **تدوير الرموز وتبديل الحسابات**: يرسل العملاء الكائن
    `{ appVersion, locale, platform, token, transport }` إلى
    `register_endpoint`، ويعيدون إرساله تلقائياً عند تدوير نظام التشغيل
    للرمز المميز، كما يلغون التسجيل ويعيدون التسجيل تلقائياً كلما تغيّرت
    قيمة `sys.auth.account.id`.

## تنسيق الحمولة وتوجيه النقر

ضمّن غلاف `aether` إلى جانب حقول العرض الخاصة بالمنصة:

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

*   **النقرات أثناء التشغيل البارد والدافئ**: تقلع النقرات أثناء بدء
    التشغيل البارد مباشرةً إلى المسار المستهدف (`/watch?v=abc123`) بدلاً
    من `default_route`؛ بينما تدفع النقرات أثناء التشغيل الدافئ المسار
    إلى مكدس الموجّه النشط. يجب أن تبدأ المسارات المستهدفة بـ `/`، وأن
    تخلو من `//` و`#`، وأن تطابق مساراً معروفاً في التطبيق؛ وتُتجاهل
    النقرات المكررة التي تحمل المعرّف `aether.id` نفسه.
*   **وضع المقدمة**: يعرض الوضع `"banner"` (الافتراضي) شريط تنبيه نظام
    التشغيل أثناء فتح التطبيق؛ بينما يكتم الوضع `"action"` شريط التنبيه
    ويرسل الحدث `onNotification` إلى الشاشة النشطة مع الكائن
    `$event = { id, route, params, title, body }`.

## قنوات النقل والإرسال حسب المنصة

*   **Android (FCM)**: يولّد إنشاء هيكل المشروع الإذن
    `POST_NOTIFICATIONS`، والبيانات الوصفية للقنوات، والخدمة
    `AetherFcmMessagingService`. وتمرّر فئات `Activity` المضيفة المخصّصة
    نوايا التشغيل (intents) إلى
    `AetherNotifications.handleLaunchIntent(intent)` (أو تضبط قناة نقل
    مخصّصة عبر `AetherNotifications.transport`).
*   **iOS (APNs)**: اربط
    `@UIApplicationDelegateAdaptor(AetherAppDelegate.self)` أو مرّر
    استدعاءات الارتداد في `UIApplicationDelegate` لديك:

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

*   **Web Push**: يقدّم الخادم الملف `/_aether/sw.js` مع الترويسة
    `Service-Worker-Allowed: /` ويشترك عبر `PushManager.subscribe`
    باستخدام `web.vapid_public_key`.
*   **إرسال إشعار فوري**: استدعِ `POST /_aether/api/v1/push/send` مع
    الترويسة `Authorization: Bearer <secret>` أو شغّل الأمر التالي:

```bash
aether push --principal="user_123" --title="New upload" \
  --body="Ada posted a video" --route="/watch" --param="v=abc123"
```

## الخطوات التالية

*   اربط حسابات المستخدمين في [المصادقة](auth).
*   اضبط نقاط نهاية الخادم في [إعداد الخادم](server).
