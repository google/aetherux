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
layout: "default"
---

يفصل Aether بين **بيانات الاعتماد** (التي تظل داخل موفّر بيانات الاعتماد الأصلي
الخاص بالتطبيق المضيف ولا تدخل أبدًا إلى الحالة أو تعبيرات CEL أو السكربتات أو
السجلات أو `$event`) وبين **حالة عرض الحساب**
(`sys.auth.{status, account, accounts}`) التي تقرؤها التخطيطات عبر `useAuth()`
أو `rememberAuth()`.

## إعداد المصادقة (`aether_app_config.json`)

اضبط وضع بيانات الاعتماد الافتراضي على مستوى التطبيق (`"cookie"` أو `"bearer"`
أو `"session"`)، والمصادر الإضافية المسموح لها باستلام بيانات الاعتماد،
والتجاوزات الخاصة بكل نقطة نهاية في `aether_app_config.json`:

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

الحقل `login_route` اختياري: فبموجب العرف تكون شاشة تسجيل الدخول هي `/login`
(`src/login.kt` أو `src/login.swift` أو `src/login.tsx` أو `src/login.dart`).

### قواعد إرفاق بيانات الاعتماد (`STATE_SEMANTICS.md` §22)

1.  **المسارات الموثوقة والمصادر المسموح بها فقط:** لا يرفق Aether بيانات
    الاعتماد إلا عندما يكون المسار النشط موثوقًا، وتكون قيمة `EndpointAuth`
    الفعلية للطلب غير مساوية لـ `"none"`، ويطابق مصدر عنوان URL المستهدف مصدر
    التطبيق أو أحد مدخلات `auth.origins`.
2.  **عزل الأطراف الثالثة والمسارات غير الموثوقة:** لا تتلقّى المصادر الخارجية،
    ولا المسارات غير الموثوقة، ولا طلبات جلب أصول الصور والفيديو، ولا استدعاءات
    `http.fetch` من السكربتات أي بيانات اعتماد إطلاقًا.
3.  **تجديد موحّد عند استجابة 401:** عندما يتلقّى طلب مصادَق عليه رمز HTTP `401`
    (أو `UNAUTHENTICATED` في gRPC)، يستدعي العميل `CredentialProvider.refresh`
    مرة واحدة (تُدمج عبر طلبات 401 المتزامنة) ويعيد محاولة الطلب مرة واحدة. وإذا
    فشل التجديد أو باءت إعادة المحاولة بالفشل، يضبط العميل
    `sys.auth.status = "signed_out"`، ويشغّل معالج `on_error` للإجراء مع
    `$event.error = "unauthenticated"`، وفي عمليات التنقّل بين المسارات يعرض
    `errors.401`، وإلا مسار تسجيل الدخول (`/login` افتراضيًا)، وإلا
    `errors.default`.

## قراءة حالة المصادقة وتنفيذ إجراءاتها في التخطيطات

تقرأ التخطيطات `sys.auth.*` وترسل أوامر `COMMAND_TYPE_AUTH` (`sign_in`
و`sign_out` و`switch_account` و`refresh`) عبر `rememberAuth()` في Compose، أو
`@Environment(\.aetherAuth)` في SwiftUI، أو `useAuth()` في JSX، أو `useAuth()`
في Flutter:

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

### مفاتيح الحالة للقراءة فقط

| المفتاح             | النوع    | القيمة                                     |
| :------------------ | :------- | :----------------------------------------- |
| `sys.auth.status`   | `string` | `"signed_in"` أو `"signed_out"` أو         |
:                     :          : `"unknown"`                                :
| `sys.auth.account`  | `object` | الحساب النشط `{ id, displayName, email,    |
:                     :          : avatarUrl }`                               :
| `sys.auth.accounts` | `array`  | الحسابات المعروفة لدى `CredentialProvider` |

يرفض مخزن الحالة أي كتابة مباشرة إلى `sys.auth` أو `sys.auth.*` من أوامر التخطيط
أو السكربتات أو تعديلات حالة الخادم.

### إعادة الضبط عند تغيّر الحساب (`STATE_SEMANTICS.md` §22 القاعدة 4)

كلما تغيّر معرّف الحساب المسجّل دخوله `account.id` (عند تسجيل الدخول أو الخروج
أو تبديل الحساب)، ينفّذ Aether ذريًا ما يلي:

-   يمسح `session.*`، ومخزن الكيانات المطبّعة، و`resource.*` ومفاتيح بيانات
    الموارد المعلَنة، ومكدسات التراجع التفاؤلي، وذاكرة بيانات المسارات المؤقتة؛
-   يحتفظ بالتخطيطات المترجمة والأنماط ورموز التصميم (لأنها مستقلة عن المستخدم)؛
-   يعيد ربط مفاتيح `storage.*` بنطاق الأسماء `account:<id>` (أو `"default"` عند
    تسجيل الخروج) لعزل التفضيلات الدائمة لكل حساب؛
-   يعيد طلب المسار النشط ويُطلق إشعار تغيّر حالة لـ `sys.auth`.

### القيمة `"unknown"` تعني جاري التحميل

تظل قيمة `sys.auth.status` هي `"unknown"` إلى أن يُبلّغ موفّر الاعتماد بحالته
(وتبقى كذلك عند عدم تسجيل أي موفّر). وهي لا تعني تسجيل الخروج: فلا تمسح الجلسة
ولا تبدّل نطاق `storage.*`، وعندما يُبلّغ الموفّر بالحساب نفسه كما كان من قبل لا
يُعاد ضبط أي شيء. تعامل معها بوصفها حالة تحميل: اعرض عنصرًا نائبًا ولا تُعد
التوجيه إلى صفحة الدخول أو تعرض زر «تسجيل الدخول» حتى تصبح الحالة
`"signed_out"`. أمّا صفحات الويب التي يعرضها الخادم فتبدأ دائمًا إمّا مسجّلة
الدخول أو مسجّلة الخروج، ولا تبدأ أبدًا بحالة `"unknown"`.

## محوّلات `CredentialProvider` على العميل

تسجّل التطبيقات `CredentialProvider` عند بدء التشغيل—سواء كان موفّرًا مخصّصًا
(مثل حسابات Google أو حزمة SSO مؤسسية) أو أحد الموفّرين المدمجين
(`OidcCredentialProvider` مع PKCE بخوارزمية `S256` وفق RFC 7636، أو
`CookieCredentialProvider`).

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

### الويب

تثبّت بيئة تشغيل الويب واجهة الموفّر على `window.Aether`. وتُرجع دوال جلب الرمز
الكائن `{token, expiresAt?}` (أو `null` في حال عدم توفّره):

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

إذا انتهى استدعاء `signIn` أو `switchAccount` دون تسجيل دخول حساب (على سبيل
المثال إذا أغلق المستخدم محدّد الحسابات)، فلن يتغيّر شيء وسيعمل معالج `on_error`
مع `$event.error = "cancelled"` على جميع المنصات.

## التحقّق من تسجيل الدخول على الخادم (`server.auth`)

يفحص الخادم بيانات اعتماد كل طلب ويحدّد المسارات التي تتطلّب مستخدمًا مسجّل
الدخول. ويُضبط كلاهما في `aether_app_config.json` دون كتابة أي شيفرة خادم.
وتُكتب الأسرار كمراجع (`{"env": "NAME"}` أو `{"file": "path"}`) وليس كقيم نصية
حرفية في الملف.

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

### أدوات التحقّق (Verifiers)

-   **`session_endpoint`** (موصى به): يمرّر الخادم ترويستَي `Cookie`
    و`Authorization` (`forward_headers`) من الطلب إلى خادمك الخلفي. أجب برمز
    `200` مع كائن JSON للمستخدم المسجّل دخوله (تُربط حقوله عبر `principal`)، أو
    `200` مع `{"signed_in": false}` أو `204` للزائر غير المسجّل، أو `401` للجلسة
    غير الصالحة أو المنتهية، أو `403` للحساب المحظور. ويبقى أي منطق مخصّص (مثل
    حزمة SSO أو مخزن جلسات) خلف نقطة النهاية هذه بأي لغة برمجة. تُخزَّن الإجابات
    مؤقتًا لمدة `cache.ttl_secs` بمفتاح تجزئة لبيانات الاعتماد، بينما لا تُخزَّن
    الأخطاء أبدًا.
-   **`trusted_header`**: للاستخدام خلف وكيل عكسي يتولّى مصادقة المستخدمين (مثل
    IAP أو Cloudflare Access أو oauth2-proxy). حدّد ترويسات الهوية (`id_header`
    و`email_header` و`name_header` و`avatar_header` واختياريًا `strip_prefix`)
    وسرًا مشتركًا يضيفه الوكيل إلى كل طلب (`"proxy_secret": {"header":
    "X-Aether-Proxy-Secret", "value": {"env": "PROXY_SECRET"}}`). ومن دون هذا
    السر يرفض الخادم بدء التشغيل، إذ يمكن لأي عميل انتحال ترويسات الهوية.
-   **`static`** (للتطوير فقط): هويات مدرجة في ملف `auth.dev.json` بجوار ملف
    الإعداد، لكل منها رمز `bearer` أو `cookie`. ويرفضه خادم الإنتاج.

### قواعد المسارات

أول قاعدة تطابق المسار هي التي تحسم القرار:

1.  شاشات الأخطاء (`errors.*`) ومسار تسجيل الدخول والمسارات المدمجة عامة دائمًا.
2.  `public_routes` (يطابق `*` مقطع مسار واحدًا، ويطابق `**` أي عدد من المقاطع).
3.  `protected_routes`.
4.  `require`: إمّا `"none"` (الافتراضي) أو `"all"`.

يؤدي الطلب غير المسجّل الدخول على مسار محمي إلى عرض شاشة تسجيل الدخول برمز حالة
`401` على عنوان URL المطلوب نفسه: `errors.401` إن وُجدت، وإلا مسار تسجيل الدخول،
وإلا `errors.default`. وبعد تسجيل الدخول يُعاد تحميل المسار بحالة مصادَق عليها.
وعلى المسارات العامة، يؤدي ملف الارتباط المنتهي أو تعذّر الوصول إلى أداة التحقّق
إلى عرض الصفحة دون تسجيل دخول بدلًا من إفشالها.

إذا كانت أداة التحقّق متوقفة، تجيب المسارات المحمية بالرمز `503` (بينما يوجّهها
الخيار `"on_verifier_error": "unauthenticated"` إلى شاشة تسجيل الدخول بدلًا من
ذلك). ويوقف أي إعداد `server.auth` غير صالح الخادم عند بدء التشغيل.

### مسار تسجيل الدخول

يمتلك كل تطبيق شاشة تسجيل دخول بموجب العرف على المسار **`/login`** من الملف
`src/login.kt` (أو `src/login.swift` أو `src/login.tsx` أو `src/login.dart`)،
وتتضمّنها التطبيقات الجديدة المنشأة من القالب الفارغ تلقائيًا. لاستخدام مسار
آخر، اضبط `"auth": {"login_route": "/signin"}`. ويكون مسار تسجيل الدخول عامًا
دائمًا، ويجب إدراجه ضمن `sandbox.trusted_routes` لأن أوامر تسجيل الدخول لا تعمل
إلا على المسارات الموثوقة.

### ما يرسله الخادم

تحمل الصفحات المعروضة لمستخدم مسجّل الدخول حالته في `sys.auth.*` منذ الرسمة
الأولى، وتُرسل مع الترويستين `Cache-Control: private`
و`Vary: Authorization, Cookie` مع قيمة ETag مملّحة لكل مستخدم بحيث لا تخزّنها
ذاكرات التخزين المؤقت المشتركة أبدًا. ولا يُسقَط في `sys.auth.*` سوى حقول العرض
في `Principal` (`id` و`displayName` و`email` و`avatarUrl`)؛ أمّا بقية حقول
استجابة أداة التحقّق وبيانات الاعتماد الخام فلا تُسلسَل أبدًا في HTML أو
`__AE_STATE__` أو استجابات protobuf.
