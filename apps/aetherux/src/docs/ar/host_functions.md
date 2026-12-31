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

يُحزَّم الملف `web.ts` (أو `src/host_functions/web/index.ts` عند غياب `web.ts`؛
ووجود كليهما يُعدّ خطأً) مع جميع استيراداته النسبية المتعدية في سكربت واحد على
المسار `/_aether/scripts/host_functions.<hash>.js`.

### دوال المضيف متعددة الملفات والوحدات المشتركة

*   **الويب (`web.ts` / `web/index.ts`)**: استورد الدوال المساعدة المجاورة تحت
    `src/host_functions/web/` أو الوحدات المشتركة تحت `src/lib/` باستخدام مسارات
    نسبية (`./...` أو `../...`)، بما في ذلك ملفات `.mjs` الصريحة المشتركة مع
    أدوات Node. تُدعم صيغ الاستيراد المسمّاة والمستعارة والافتراضية واستيراد مساحة
    الأسماء (`import * as ns`) وإعادة التصدير (`export { ... } from` و`export * from`
    و`export * as ns`)، وتُغلف كل وحدة مستوردة في نطاقها الخاص، وتُقيَّم التبعيات
    الماسية مرة واحدة فقط. تُرفض محدّدات npm المجردة (باستثناء `import type` مثل
    `import type { HostFunctions } from "aether/host"`)، والاستيرادات التي تخرج
    عن `src/` نصياً أو عبر الروابط الرمزية (`AE1061`)، والاستيرادات الدائرية،
    و`await` / `for await` على المستوى الأعلى، و`import()` الديناميكية، و`import.meta`،
    وصيغ TypeScript/JSX الخاصة بوقت التشغيل (`enum`، و`namespace` غير المحيطية،
    وخصائص المعاملات، والمزخرفات، وJSX). استخدم المُعدِّل `type` للاستيرادات وإعادات
    التصدير الخاصة بالأنواع فقط (`import type` و`import { type Foo }` و`export type { ... }`،
    بما يطابق `verbatimModuleSyntax`). تُربط الاستيرادات المسمّاة والافتراضية كلقطة
    عند تقييم الوحدة، بينما تقرأ استيرادات مساحة الأسماء وإعادات التصدير عبر دوال
    جلب حيّة. لاحظ أنه على عكس ملفات `.ts` (وعلى عكس `src/host_functions/` التي لا
    تُنسخ أبداً كأصل عام)، تُنسخ وحدات `.mjs` الموضوعة تحت `src/lib/` حرفياً أيضاً
    إلى `dist/lib/` كأصول ثابتة. يتطلب تعديل `web.ts` أو `web/` أو أي ملف مساعد
    مستورد تشغيل `aether build` لإخراج السكربت المحدّث ذي التجزئة الجديدة؛ ويلتقط
    `aether dev` عنوان URL الجديد (ويزيل السكربتات المحذوفة) فور إعادة البناء.
*   **Android**: وفّر `src/host_functions/android.kt` وحده، أو
    `src/host_functions/android/**/*.kt` وحده (مع تعريف
    `AppHostFunctions.registerAll`)، أو كليهما معاً للترحيل التدريجي. تُنسخ ملفات
    `*.kt` فقط إلى `app/src/main/java/com/google/aetherux/app/host/`.
*   **iOS وmacOS**: وفّر `ios.swift` وحده، أو `ios/**/*.swift` وحده، أو كليهما
    معاً، ليُجهَّز داخل `Sources/Host/`. على macOS، يُستخدم `macos.swift` و/أو
    `macos/**/*.swift` عند وجودهما؛ وإذا لم يقدّم أي منهما أي ملفات `.swift`،
    يرجع التجهيز إلى `ios.swift` / `ios/`. يجب أن يحمل كل ملف `.swift` مُجهَّز
    اسماً أساسياً فريداً (دون حساسية لحالة الأحرف) عبر جميع المجلدات الفرعية
    (لبناءات Debug في Xcode)، وألا يعيد استخدام أسماء الإطار المحجوزة
    (`AetherApp.swift`، و`ContentView.swift`، و`NativeViewsRegistry.swift`،
    و`AetherGeneratedAppIntents.swift`، و`MediaCast.swift`).
*   **Flutter**: وفّر `flutter.dart` وحده، أو `flutter/**/*.dart` وحده (يجب أن
    يتضمن `flutter/app_host_functions.dart` لأن الإطار يستورد
    `host/app_host_functions.dart`)، أو كليهما معاً، ليُجهَّز داخل `lib/host/` مع
    إعادة كتابة استيرادات SDK تلقائياً.
*   **الحصر والتعارضات**: تُتجاهل الملفات غير المطابقة (مثل `README.md` أو
    `.DS_Store`). وتُرفض تعارضات الأسماء مع ملف الدخول المُجهَّز
    (`AppHostFunctions.kt`، و`AppHostFunctions.swift`، و`app_host_functions.dart`،
    دون حساسية لحالة الأحرف) والروابط الرمزية الخارجة عن `src/host_functions/`.
    وتُزال الملفات القديمة من البناءات السابقة قبل التجهيز.

## التسجيل مباشرةً في تطبيق مضيف

عند تضمين `AetherHost` داخل تطبيق حالي، سجّل المعالجات مباشرةً في سجل
حزمة SDK:

| المنصة | واجهة برمجة تطبيقات التسجيل |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` أو `registerAsync(id, allowUntrusted) { call, cb -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` أو `registerAsync(id, allowUntrusted:) { call in ... }` |
| **الويب** | `Aether.host.register(id, async (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(...)` / `registerAsyncHostFunction(...)` (أو `HostFunctionRegistry.registerAsync(...)`) |
| **React Native** | `hostFunctions={['acme.logEvent']}` و`onHostCall={(name, args) => ...}` على `<AetherHost>` |

## إرسال أحداث إلى شاشة

تتيح دالة المضيف للنص البرمجي استدعاء التطبيق. أما في الاتجاه المعاكس (ملف
فُتح من تطبيق آخر، أو اختصار لوحة مفاتيح، أو ملف أُفلت)، فيرسل التطبيق حدثاً
ويستمع نص الشاشة البرمجي إلى نوعه:

```tsx
export default function Viewer() {
  const [path, setPath] = useState("");
  useEffect(() => {
    return Aether.onHostEvent?.("file-opened", (file) => setPath(file.path));
  }, []);
  return <Text>{path}</Text>;
}
```

| المنصة | الإرسال |
| :--- | :--- |
| Android | `HostEvents.emit(stateStore, "file-opened", """{"path": "/a.pdf"}""")` |
| iOS | `HostEvents.emit(stateStore, type: "file-opened", payloadJson: #"{"path": "/a.pdf"}"#)` |
| Flutter | `controller.emitHostEvent('file-opened', {'path': '/a.pdf'})` |
| Web | `Aether.emitHostEvent("file-opened", { path: "/a.pdf" })` |

*   **لا يضيع شيء عند التشغيل البارد**: يبقى الحدث المُرسل قبل أن يستمع نص
    برمجي إلى نوعه في الانتظار، حتى بعد تغيير المسار. ينتظر ما يصل إلى 64 حدثاً
    و1 MiB، وبعد ذلك تُحذف الأقدم.
*   **الحدود**: الحمولة JSON بحجم 256 KiB و16 مستوى كحد أقصى، والنوع 256 بايت.
    تُرجع `emit` القيمة `false` للحدث المرفوض.
*   **المسارات الموثوقة فقط**: لا تتلقى المسارات غير الموثوقة وتطبيقات MCP
    والأصول الخارجية المفتوحة داخل مضيف المطوّر أي أحداث.
*   **اختياري على الويب**: أضف
    `"web": { "plugins": { "host_events": true } }` إلى
    `aether_app_config.json`. أما كود الصفحة الذي قد يعمل قبل تحميل بيئة
    التشغيل فيستخدم `(window.__ae_host_events ??= []).push([type, payload])`.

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
