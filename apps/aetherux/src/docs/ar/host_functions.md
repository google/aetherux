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
title: "دوال المضيف"
sidebar_title: "دوال المضيف"
description: "استدعِ دوال المضيف الراجعة الأصلية المكتوبة بلغات Kotlin وSwift وTypeScript وDart من تخطيطات Aether باستخدام Aether.host وHostFunctionRegistry."
layout: "default"
---

استدعِ التعليمات البرمجية الأصلية أو الخاصة بصفحة التطبيق المضيف من أي
تخطيط بالاسم باستخدام `Aether.host(id, args?)`. استخدم دالة مضيف عندما
تحتاج الشاشة إلى منطق خاص بالتطبيق يتجاوز
[واجهات برمجة تطبيقات الجهاز](device) المدمجة—مثل فتح لوحات الدفع
الأصلية، أو تشغيل حزم SDK للتحليلات، أو قراءة حالة خاصة بالمضيف فقط.

## استدعاء دالة مضيف من تخطيط

مرّر قيمة نصية ثابتة للمعرّف `id` (استخدم بادئة نطاق الاسم الخاصة بك مثل
`acme.*`؛ لأن النطاق `aether.*` محجوز) ومعاملات تفاعلية اختيارية:

=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") { Aether.host("acme.openSettings") }
  Button("Log") { Aether.host("acme.logEvent", ["name": "opened"]) }
}
```

=== "JSX"

```tsx
<Button onClick={() => Aether.host("acme.openSettings")}>Settings</Button>
<Button onClick={() => Aether.host("acme.logEvent", { name: "opened" })}>Log</Button>
```

=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => const MethodChannel('aether/host')
      .invokeMethod('acme.logEvent', {'name': 'opened'}),
  child: const Text('Log'),
)
```

يُترجم كل استدعاء إلى أمر `INVOKE_HOST_FUNCTION`. وإذا لم تسجّل المنصة
معالجاً للمعرّف `id`، فإنها تسجّل الاستدعاء في السجلات وتتخطاه بأمان.

### انتظار القيم المُرجعة من النصوص البرمجية

داخل معالجات النصوص البرمجية غير المتزامنة، يُرجع `await Aether.host(id, args?)`
كائن `Promise` يُحسم بنتيجة JSON من المعالج (أو `undefined` عندما يكون المعالج
غير مسجّل أو لا يُرجع قيمة أو يُرجع `null`). في العملاء الأصليين، يُطبَّق أي
`StateDelta` يُرجعه المعالج قبل حسم الـ `Promise`، ويقتصر حجم كلٍّ من `args`
المتسلسلة و`resultJson` على 256 كيلوبايت بترميز UTF-8 (وحجم `functionId` على
256 بايت بترميز UTF-8). يؤدي استدعاء دالة مضبوطة على `allowUntrusted = false`
أو معرّف محجوز `aether.*` من مسار غير موثوق إلى الرفض بخطأ `SecurityError`،
وكذلك استدعاء أي دالة مضيف أخرى غير `callTool` من ضيف MCP App.

## تسجيل المعالجات في `src/host_functions/`

في تطبيقات Aether المستقلة، ضع ملفات المعالجات الاختيارية في المجلد
`src/host_functions/` (`android.kt` و`ios.swift` و`web.ts`). يربط الأمر
`aether build` هذه الملفات بكل هدف تلقائياً.

=== "Android (`src/host_functions/android.kt`)"

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // Read call.args, call.payload, and call.event; return StateDelta bytes or null.
      null
    }
  }
}
```

=== "iOS (`src/host_functions/ios.swift`)"

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // Or return serialized StateDelta bytes
    }
  }
}
```

=== "الويب (`src/host_functions/web.ts`)"

```ts
import type { HostFunctions } from "aether/host";

export default {
  "acme.openSettings": {
    run: () => {
      location.assign("/settings");
    },
  },
  "acme.logEvent": {
    allowUntrusted: true,
    run: ({ args }) => console.log("event", String(args["name"])),
  },
} satisfies HostFunctions;
```

يُشحن الملف `web.ts` كوحدة مستقلة على المسار
`/_aether/scripts/host_functions.<hash>.js`: احتفظ بالدوال المساعدة في
الملف نفسه واستورد الأنواع فقط (يرفض محزّم الوحدات استيراد القيم وصيغ
TypeScript الخاصة بوقت التشغيل مثل `enum`).

## التسجيل مباشرةً في تطبيق مضيف

عند تضمين `AetherHost` داخل تطبيق حالي، سجّل المعالجات مباشرةً في سجل
حزمة SDK:

| المنصة | واجهة برمجة تطبيقات التسجيل |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` أو `registerAsync(id, allowUntrusted) { call, cb -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` أو `registerAsync(id, allowUntrusted:) { call async throws in ... }` |
| **الويب** | `Aether.host.register(id, async (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(...)` / `registerAsyncHostFunction(...)` (أو `HostFunctionRegistry.registerAsync(...)`) |
| **React Native** | `hostFunctions={['acme.logEvent']}` و`onHostCall={(name, args) => ...}` على `<AetherHost>` |

## قواعد الثقة

*   **المسارات الموثوقة فقط افتراضياً**: لا يمكن للمسارات غير الموثوقة
    استدعاء دالة مضيف ما لم تضبط تلك الدالة الخيار
    `allowUntrusted = true` صراحةً.
*   **عزل مضيف التطوير عبر المصادر**: حتى مع ضبط
    `allowUntrusted = true`، لا يمكن أبداً لمصدر خارجي مفتوح داخل مضيف
    تطوير (`"app_kind": "dev_host"`) استدعاء دوال التطبيق المضيف. وتعمل
    الدالة المدمجة `aether.devHost.resetOrigins` على شاشات مضيف التطوير
    نفسه فقط.
*   **التحقق من صحة المدخلات**: تعامل مع `call.args` باعتبارها مدخلات
    مستخدم غير موثوقة.

## الخطوات التالية

*   غلّف عناصر المنصة المخصّصة في [العروض الأصلية](native_views).
*   ضمّن `AetherHost` في [Android](android)، أو [iOS](ios)، أو
    [الويب](web)، أو [Flutter](flutter)، أو
    [React Native](react_native).
