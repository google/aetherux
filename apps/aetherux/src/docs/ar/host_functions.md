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
layout: "default"
---

**دالة المضيف** هي شيفرة تابعة للتطبيق تعمل على الجهاز (أو داخل الصفحة على
الويب) وتستدعيها تخطيطاتك بالاسم. استخدمها عندما يحتاج التخطيط إلى سلوك لا
توفّره واجهات الجهاز المدمجة: مثل فتح شاشة إعدادات تطبيقك، أو تمرير حدث إلى حزمة
تحليلاتك (SDK)، أو قراءة قيمة لا تعرفها سوى شيفرتك الأصلية.

يستدعي التخطيط دالة المضيف عبر `Aether.host(id, args?)`:

\=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

\=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") {
    Aether.host("acme.openSettings")
  }
  Button("Log") {
    Aether.host("acme.logEvent", ["name": "opened"])
  }
}
```

\=== "JSX"

```tsx
<Button onClick={() => Aether.host('acme.openSettings')}>Settings</Button>
<Button onClick={() => Aether.host('acme.logEvent', {name: 'opened'})}>Log</Button>
```

\=== "Flutter"

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () =>
          const MethodChannel('aether/host').invokeMethod('acme.openSettings'),
      child: const Text('Settings'),
    ),
    ElevatedButton(
      onPressed: () => const MethodChannel('aether/host')
          .invokeMethod('acme.logEvent', {'name': 'opened'}),
      child: const Text('Log'),
    ),
  ],
)
```

يجب أن يكون المعرّف قيمة نصية حرفية، بحيث تكون كل دالة يمكن للتخطيط الوصول إليها
مرئية صراحةً في مصدره. ويمكن لقيم الوسائط قراءة الحالة، إذ يجري تقييمها عند
تنفيذ الأمر.

تُحوّل جميع المترجمات الأربعة كل استدعاء إلى أمر `INVOKE_HOST_FUNCTION` مضمّن في
المعالج تمامًا مثل `router.push`. وتشغّل كل منصة ما تم تسجيله تحت ذلك المعرّف.
أمّا المنصة التي لم يُسجَّل فيها شيء فتدوّن الاستدعاء في السجل وتتخطّاه، مما
يتيح لتخطيط واحد العمل على كل منصة.

## الطريقة البسيطة: `src/host_functions/`

ضع ما يصل إلى ثلاثة ملفات في تطبيقك، ملفًا لكل منصة تحتاج إليها. يقوم الأمر
`bin/aether build` بتضمينها في التطبيقات المولّدة وفي بناء الويب، وتسجّلها كل
منصة تلقائيًا عند بدء التشغيل دون الحاجة إلى فتح مشروع Android أو iOS.

```text
src/host_functions/
├── android.kt   # optional
├── ios.swift    # optional
└── web.ts       # optional
```

### Android: `android.kt`

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // call.args, call.payload and call.event; return a StateDelta's bytes, or null.
      null
    }
  }
}
```

ينسخ البناء هذا الملف إلى تطبيق Android في المسار
`com/google/aetherux/app/host/AppHostFunctions.kt`، ويستدعي التطبيق
`AppHostFunctions.registerAll(applicationContext)` مرة واحدة قبل عرض أول تخطيط.

### iOS: `ios.swift`

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // or a serialized StateDelta
    }
  }
}
```

ينسخ البناء الملف إلى المجلد `Sources/Host/` في تطبيق iOS، ويستدعي التطبيق
`AppHostFunctions.registerAll()` عند بدء التشغيل.

وإذا لم يكن لمنصةٍ ما ملف، يولّد البناء دالة `registerAll` فارغة.

### الويب: `web.ts`

```ts
import type {HostFunctions} from 'aether/host';

function track(name: string) {
  console.log('event', name);
}

export default {
  'acme.openSettings': {run: () => { location.assign('/settings'); }},
  'acme.logEvent': {allowUntrusted: true, run: ({args}) => track(String(args['name']))},
} satisfies HostFunctions;
```

يربط التصدير الافتراضي كل معرّف بدالته `run(call, event?)`. ويمكن للدالة إرجاع
تعديل حالة (state delta) لتطبيقه أو وعد (Promise) به.

يزيل الحازم أنواع TypeScript ويكتب الملف في المسار
`/_aether/scripts/host_functions.<hash>.js`. تحمّله الصفحات الكاملة بعد بيئة
التشغيل، ويسجّل كل مدخل قبل إقلاع الصفحة. يُشحَن هذا الملف منفردًا دون حزم وحدات
خارجية: فيجوز له استيراد الأنواع فقط دون غيرها، لذا أبقِ الدوال المساعدة داخله.
ويُفشل الحازم عملية البناء عند وجود استيراد لقيمة، أو تصدير ثانٍ، أو صياغة
TypeScript لها أثر وقت التشغيل مثل `enum`؛ فمن دون هذا الفحص قد تختفي دالة بصمت
ولا تفشل إلا عند نقر المستخدم.

تعمل المسارات غير الموثوقة داخل إطار معزول لا يحمّل هذا السكربت أبدًا.

## الطريقة اليدوية: التسجيل في شيفرتك الخاصة

إذا كان تطبيقك يضمّن حزمة SDK أو يخصّص إطار التشغيل المولّد، فاستدعِ السجلات
مباشرةً أينما شئت. لا تحتاج إلى المجلد في هذه الحالة، كما يمكنك الجمع بين
الطريقتين معًا.

| المنصة  | الاستدعاء                                 |
| ------- | ----------------------------------------- |
| Android | `HostFunctionRegistry.register(id,        |
:         : allowUntrusted) { call -> … }`            :
| iOS     | `HostFunctionRegistry.shared.register(id, |
:         : allowUntrusted\:) { call in … }`          :
| الويب   | `Aether.host.register(id, (call, event)   |
:         : => …, {allowUntrusted})`                  :
| Windows | `HostFunctionRegistry.Shared.Register(id, |
:         : call => …, allowUntrusted)`               :
| Flutter | `HostFunctionRegistry.register(id,        |
:         : (instanceId, args, payload, type) async   :
:         : => …, allowUntrusted\: …)`                :

## الثقة والأمان

*   **للمسارات الموثوقة فقط بشكل افتراضي.** تشغّل دالة المضيف شيفرة التطبيق
    بصلاحيات التطبيق نفسه، لذلك لا يستطيع مسار لا يثق به العميل استدعاءها.
*   **`allowUntrusted` يفعّل الوصول لكل دالة على حدة.** الراية هي نفسها عبر
    المنصات، ولا يوجد ملف منفصل للدوال غير الموثوقة، بحيث يعرض ملف واحد كل ما
    يمكن لتخطيطاتك الوصول إليه.
*   **لا يُسمح به أبدًا من جلسة مضيف المطورين.** تغطّي `allowUntrusted` المسارات
    غير الموثوقة التابعة *لتطبيقك أنت*. أمّا تطبيق من مصدر آخر مفتوح داخل جلسة
    مضيف المطورين فلا يمكنه أبدًا استدعاء دوال المضيف مهما كانت درجة ثقته؛ إذ
    يرفض Android وiOS الاستدعاء، بينما لا يحتوي الويب على جلسات مضيف.
*   **المعرّفات البادئة بـ `aether.*` محجوزة** للدوال التي توفّرها التطبيقات
    المولّدة نفسها. امنح دوالك بادئة خاصة بك مثل `acme.*`.
*   **الوسائط هي بيانات قادمة من التخطيط.** تحقّق من صحتها كما تتحقّق من أي
    مدخلات خارجية.

## دوال المضيف المدمجة

| المعرّف                       | أين تتوفّر          | الوظيفة                |
| ----------------------------- | ------------------- | ---------------------- |
| `aether.devHost.resetOrigins` | مضيفات المطورين على | يمسح جميع خيارات       |
:                               : Android وiOS        : «الفتح كموثوق / غير    :
:                               : (`"app_kind"\:      : موثوق» المحفوظة وجميع  :
:                               : "dev_host"`)        : إجابات الأذونات، ويغلق :
:                               :                     : أي جلسة مفتوحة.        :

يستدعي زر **Clear** ضمن قسم **Recent layouts** في مشغّل AetherUX الدالة
`aether.devHost.resetOrigins` بعد مسح قائمة التطبيقات الأخيرة. وعلى الويب لا
يوجد شيء مسجّل تحت هذا المعرّف، لذا لا يفعل الاستدعاء شيئًا.
