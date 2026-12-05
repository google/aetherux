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
title: "المصادقة"
sidebar_title: "المصادقة"
description: "اضبط محوّلات CredentialProvider على العميل، وأدوات التحقق server.auth على الخادم، والمسارات المحمية، وحالة sys.auth للقراءة فقط دون كشف بيانات الاعتماد الخام."
layout: "default"
---

يفصل Aether بين **بيانات الاعتماد**، التي تبقى داخل
`CredentialProvider` الخاص بمنصة التطبيق المضيف ولا تدخل أبدًا إلى
الحالة أو تعبيرات CEL أو النصوص البرمجية أو السجلات أو `$event`، وبين
**حالة عرض الحساب** للقراءة فقط (`sys.auth.{status, account, accounts}`).
ويؤدي استخدام واجهات برمجة تطبيقات المصادقة دون تحديد سياسة `auth` أو
سياسة نقطة نهاية إلى إصدار التحذير `AE2117`.

## إعداد سياسات `auth` ونقاط النهاية

صرّح عن وضع بيانات الاعتماد الافتراضي (`"cookie"` أو `"bearer"` أو
`"session"`)، والمصادر (origins) الإضافية المسموح لها باستلام بيانات
الاعتماد، والتجاوزات الخاصة بكل نقطة نهاية في ملف
`aether_app_config.json` (تكون القيمة الافتراضية للمفتاح `login_route`
هي `/login`):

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

قواعد إرفاق بيانات الاعتماد:

*   **المسارات الموثوقة والمصادر المسموح بها فقط**: تُرفَق بيانات
    الاعتماد فقط في المسارات الموثوقة (`sandbox.trusted_routes`) عندما
    لا تكون قيمة `auth` لنقطة النهاية مساويةً لـ `"none"` ويطابق عنوان
    URL مصدر التطبيق أو أحد عناصر `auth.origins`. ولا تستلم المسارات
    غير الموثوقة أو عمليات تحميل الأصول أو استدعاءات `http.fetch`
    البرمجية بيانات الاعتماد أبدًا.
*   **تحديث موحّد عند الخطأ `401`**: عند استلام رمز HTTP `401` أو حالة
    gRPC `UNAUTHENTICATED`، يدمج العملاء الطلبات المتزامنة في استدعاء
    `CredentialProvider.refresh` واحد ويعيدون المحاولة مرة واحدة؛ وإذا
    فشل التحديث، تصبح قيمة `sys.auth.status` مساويةً لـ `"signed_out"`
    وتعرض عمليات التنقل المحمية صفحة `errors.401` أو المسار `/login`.

## قراءة حالة المصادقة وتشغيل الإجراءات

| الصيغة | قراءة الحالة (`status`، `account`، `accounts`) | الإجراءات (`signIn`، `signOut`، `switchAccount`) |
| :--- | :--- | :--- |
| **Compose** | `val (status, account, accounts) = rememberAuth()` | `Aether.auth.signIn(...)`, `Aether.auth.signOut()` |
| **SwiftUI** | `@Environment(\.aetherAuth) private var auth` | `auth.signIn(...)`, `auth.signOut()` |
| **JSX** | `const { status, account, accounts, signIn, signOut, switchAccount } = useAuth()` | `signIn({ hint })`, `signOut()`, `switchAccount(id)` |
| **Flutter** | `final auth = useAuth()` | `auth.signIn(...)`, `auth.signOut()` |

*   **قيم `sys.auth.status`**: إما `"signed_in"` أو `"signed_out"` أو
    `"unknown"`. تعامل مع القيمة `"unknown"` باعتبارها حالة تحميل (اعرض
    هيكلاً تمهيديًا بدلاً من إعادة التوجيه إلى تسجيل الدخول؛ إذ تبدأ
    صفحات الويب المُصيّرة على الخادم SSR مسجّلة الدخول أو خارجة منه،
    ولا تبدأ أبدًا بالقيمة `"unknown"`). ويؤدي إغلاق منتقي الحسابات دون
    تسجيل الدخول إلى تشغيل `on_error` مع `$event.error = "cancelled"`.
*   **إعادة الضبط الذرية عند تغيير الحساب**: كلما تغيرت قيمة
    `account.id`، يمسح Aether البيانات المؤقتة `session.*` والكيانات
    المُطبَّعة وذاكرات التخزين المؤقت للموارد ومكدسات التراجع، ويعيد ربط
    مفاتيح `storage.*` بالنطاق `account:<id>` (`"default"` عند تسجيل
    الخروج)، ويعيد تحميل المسار النشط مع الاحتفاظ بالتخطيطات المُصرّفة
    ورموز التصميم.

## تسجيل محوّلات `CredentialProvider` على العميل

سجّل مزوّد تسجيل دخول موحّد (SSO) مخصصًا أو مزوّدًا مدمجًا
(`OidcCredentialProvider` المتوافق مع معيار RFC 7636 `S256` PKCE، أو
`CookieCredentialProvider`) عند بدء التشغيل:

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

=== "الويب"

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

## التحقق من الجلسات على الخادم (`server.auth`)

اضبط التحقق من الطلبات وحماية المسارات تصريحيًا في ملف
`aether_app_config.json` (أشِر إلى الأسرار عبر `{"env": "NAME"}` أو
`{"file": "path"}`، ولا تكتبها كقيم نصية مباشرة أبدًا):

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

*   **أنواع أدوات التحقق**: `session_endpoint` (تمرّر ترويستي `Cookie`
    و`Authorization`، وتخزّن الردود ذات الرمز `200` مؤقتًا لمدة
    `cache.ttl_secs`)، و`trusted_header` (تقرأ ترويسات الهوية خلف IAP أو
    Cloudflare Access أو oauth2-proxy؛ وتتطلب `proxy_secret`)،
    و`static` (تقرأ `auth.dev.json` للتطوير المحلي فقط؛ ويُرفض استخدامها
    في بيئة الإنتاج).
*   **أولوية المسارات والتخزين المؤقت**: تكون مسارات `errors.*`
    و`login_route` (الذي يجب أن يظهر في `sandbox.trusted_routes`) عامةً
    دائمًا، تليها `public_routes` ثم `protected_routes` ثم `require`
    (`"none"` أو `"all"`). وتختم استجابات SSR للمستخدمين المسجّلين
    الدخول الترويستين `Cache-Control: private`
    و`Vary: Authorization, Cookie` مع قيمة ETag مخصصة لكل مستخدم، ولا
    تُسقط في `sys.auth.account` سوى الحقول
    `{ id, displayName, email, avatarUrl }`.

## الخطوات التالية

*   أعد ربط رموز الإشعارات الفورية عند التبديل بين الحسابات في
    [الإشعارات الفورية](notifications).
*   اضبط نقاط نهاية الخادم الخلفي وبروتوكول TLS في
    [إعداد الخادم](server).
