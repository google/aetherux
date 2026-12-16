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
title: "تضمين واجهة مستخدم مولّدة بالذكاء الاصطناعي"
sidebar_title: "تضمين واجهة مستخدم مولّدة بالذكاء الاصطناعي"
description: "صرّف واجهات Compose أو SwiftUI أو JSX أو Flutter أو A2UI المولّدة عبر نماذج اللغة الكبيرة وقت الطلب واعرضها داخل بيئة معزولة غير موثوقة للصلاحيات على Android وiOS والويب وFlutter وReact Native."
layout: "default"
---

اعرض واجهات المستخدم المولّدة بواسطة نموذج لغة كبير (LLM) أو خدمة خلفية
وقت الطلب مباشرةً داخل تطبيقك الحالي على Android أو iOS أو الويب أو
Flutter أو React Native—دون استخدام `eval` أو تنفيذ تعليمات JavaScript
عشوائية أو الاعتماد على `WebView`.

يصرّف خادمك واجهات Compose (`.kt`) أو SwiftUI (`.swift`) أو JSX
(`.tsx`) أو Flutter (`.dart`) المولّدة من النموذج خلال `5 to 38 ms` إلى
حمولة Protocol Buffer تقتصر على البيانات فقط (`.pb`)، ويركّبها
`AetherHost` داخل **بيئة معزولة غير موثوقة للصلاحيات** باستخدام عناصر
التحكم الأصلية للمنصة (`60/120 fps`، والوضع الداكن للنظام، وميزة
Dynamic Type). وللبث التدريجي رمزاً برمز عبر بروتوكول A2UI، راجع
[بث أسطح A2UI المباشرة](a2ui).

![مسار معالجة واجهة المستخدم المولّدة بالذكاء الاصطناعي وقت الطلب، ويوضّح وكيلاً في الخادم يولّد واجهة .kt أو .tsx، ومصرّف Rust الذي ينتج حمولة Protocol Buffer للبيانات فقط وشجرة CEL AST خلال 5 إلى 38 مللي ثانية، ومكوّن AetherHost الذي يركّب سطحاً أصلياً غير موثوق مع حظر الوصول إلى مصادقة المضيف والتخزين ونقاط النهاية غير المدرجة في القائمة المسموح بها](/images/docs/embed_sandbox_flow.png)

## كيف تحمي البيئة المعزولة غير الموثوقة تطبيقك المضيف

يفرض تركيب مسار مولّد بواسطة وكيل باعتباره **غير موثوق** خمسة حدود صارمة
وقت التشغيل عبر جميع المنصات:

*   **حمولة نقل تقتصر على البيانات فقط**: تُصرَّف التخطيطات التصريحية
    وروابط البيانات وتحديثات الحالة إلى عُقد Protocol Buffer وأشجار
    CEL AST محدودة النطاق. وعند ضبط `"scripting": "disabled"`، تُشحن
    نسخ الهواتف الجوّالة دون أي محرّك JavaScript على الإطلاق.
*   **حصر الحالة في النطاق `sandbox.*`**: لا تستطيع الأسطح غير الموثوقة
    قراءة أو كتابة سوى مفاتيح `sandbox.*` المؤقتة (التي تُمسح تلقائياً
    عند التنقّل)—ولا يمكنها أبداً الوصول إلى مفاتيح المضيف `session.*`
    أو التخزين الدائم `storage.*` أو بيانات الاعتماد `sys.auth.*`.
*   **استدعاءات RPC المسموح بها فقط (`sandbox.allowed_rpc`)**: لا يمكن
    للنماذج وإجراءات الخادم الإرسال إلا إلى المسارات النسبية التي تدرجها
    صراحةً في القائمة المسموح بها؛ أما عناوين URL غير المدرجة فتفشل.
*   **جسور المضيف بالاشتراك الصريح (`allowUntrusted`)**: تُحظر دوال
    المضيف والعروض الأصلية المخصّصة وقراءة الحافظة ما لم تُسجَّل صراحةً
    بالخيار `allowUntrusted = true`. وتتطلّب الأدوات المميّزة بالخيار
    `consequential: true` تأكيداً بشرياً عبر نموذج (`AE1099`).
*   **تنفيذ محدود السقف**: تقتصر معالجات الأحداث على 8 أوامر تصريحية كحد
    أقصى (`AE1040`)، وتُخفَّض استدعاءات النوافذ المنبثقة `alert` و`confirm`
    إلى إشعارات غير حاجبة داخل السطح، وتعمل النصوص البرمجية للويب (عند
    تفعيلها) داخل إطار `<iframe>` معزول بمصدر `null`.

## صرّف واجهة المستخدم وقت الطلب على خادمك

عندما يولّد خادمك أو وكيلك مكوّناً وقت الطلب (مثل بطاقة تفاعلية للموافقة
على رحلة مكتوبة بصيغة Compose أو JSX)، صرّفه داخل نفس العملية خلال
`5 to 38 ms` باستخدام أداة سطر أوامر مصرّف Rust أو عبر
[واجهة C-ABI FFI](server#in-process-native-ffi-and-host-adapters) وأعِد
وحدات البايت بصيغة `.pb`:

```bash
aether compile response_card.kt --scripting=disabled -o response_card.pb
```

## ركّب سطحاً غير موثوق في تطبيقك المضيف

الحد الأدنى لحزم تطوير المنصات (SDK): نظام Android 8.0 (المستوى API 26
مع Compose 1.5)، أو iOS 18.0 (مع Xcode 16)، أو متصفحات Chrome 90 /
Safari 14 / Firefox 88، أو Flutter 3.32، أو React Native 0.76 (البنية
الجديدة New Architecture).

=== "Android"

أضِف الحزمة `com.google.aetherux:aether-compose`، وأبقِ الخيار
`viewport.isTrusted = false` (الوضع الافتراضي) مع قائمة `allowedRpc`
صريحة، ثم طبّق وحدات البايت بصيغة `.pb`:

<!-- snippet: host -->

```kotlin
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout

@Composable
fun AgentResponseSlot(layoutBytes: ByteArray) {
  val viewport = remember { AetherHostState() }
  val stateStore = remember { StateStore() }

  DisposableEffect(layoutBytes) {
    viewport.isTrusted = false
    viewport.allowedRpc = listOf("/api/agent/action")
    applySerializedLayout(layoutBytes, viewport, stateStore)
    onDispose {
      viewport.close()
      stateStore.close()
    }
  }

  AetherHost(
    viewportState = viewport,
    stateStore = stateStore,
  )
}
```

=== "iOS"

أضِف حزمة Swift المسماة `AetherSwiftUI` (`AetherUXSdk`) ومرّر الخيار
`trust: .untrusted(route:allowedRpc:)` إلى `AetherHost`:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

struct AgentResponseSlot: View {
  let layoutBytes: Data

  @State private var viewport = AetherHostState()
  @State private var stateStore = StateStore()

  var body: some View {
    AetherHost(
      viewportState: viewport,
      stateStore: stateStore,
      trust: .untrusted(
        route: "/agent/card",
        allowedRpc: ["/api/agent/action"]
      )
    )
    .onAppear {
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewport,
        stateStore: stateStore
      )
    }
  }
}
```

=== "الويب"

ثبّت الحزمة `@aetherux/react` (أو استخدم العنصر `<aether-host>` في HTML
العادي). يعمل أي مسار غير مدرج ضمن `sandbox.trusted_routes` في ملف
`aether_app_config.json` بوصفه غير موثوق:

<!-- snippet: host -->

```tsx
import { AetherHost } from '@aetherux/react';

export function AgentResponseSlot() {
  return <AetherHost serverUrl="https://ui.example.com" route="/agent/card" />;
}
```

=== "Flutter"

أضِف الحزمة `aether_flutter` في ملف `pubspec.yaml`، وحمّل وحدات البايت
المصرّفة بصيغة `.pb` في كائن `RuntimeController`، ثم ركّب `AetherHost`:

<!-- snippet: host -->

```dart
import 'dart:typed_data';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class AgentResponseSlot extends StatefulWidget {
  const AgentResponseSlot({super.key, required this.layoutBytes});
  final Uint8List layoutBytes;

  @override
  State<AgentResponseSlot> createState() => _AgentResponseSlotState();
}

class _AgentResponseSlotState extends State<AgentResponseSlot> {
  late final RuntimeController _controller;

  @override
  void initState() {
    super.initState();
    _controller = RuntimeController()..loadLayoutBytes(widget.layoutBytes);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AetherHost(controller: _controller);
  }
}
```

=== "React Native"

ثبّت الحزمة `@aetherux/react-native` ومرّر الخاصية `trust="untrusted"`:

<!-- snippet: skip -->

```tsx
import { AetherHost } from '@aetherux/react-native';

export function AgentResponseSlot({ tripId }: { tripId: string }) {
  return (
    <AetherHost
      source="https://ui.example.com/agent/card"
      trust="untrusted"
      state={{ 'sandbox.trip_id': tripId }}
      style={{ height: 260 }}
    />
  );
}
```

## الخطوات التالية

*   بثّ أجزاء A2UI التزايدية عبر SSE فور وصول الرموز في
    [بث أسطح A2UI المباشرة](a2ui).
*   اضبط مزامنة الحالة والتخلّص من الموارد في دورة الحياة والبنيات
    الخفيفة لمنصات [Android](android) أو [iOS](ios) أو [الويب](web) أو
    [Flutter](flutter) أو [React Native](react_native).
*   أتح دوال رد النداء المعتمدة صراحةً وعناصر الواجهة المخصّصة عبر
    [دوال المضيف](host_functions) و[العروض الأصلية](native_views).
*   قدّم التخطيطات المصرّفة وقت الطلب داخل نفس العملية أو عبر HTTP/2 في
    [إعداد الخادم](server) و[المصادقة](auth).
