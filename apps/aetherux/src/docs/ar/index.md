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
title: "نظرة عامة"
sidebar_title: "نظرة عامة"
layout: "default"
---

Aether هو إطار عمل لواجهات المستخدم الأصلية يضع الذكاء الاصطناعي أولاً، ويجمع
بين مترجم، ومحرك تحقق بلا واجهة رسومية (headless)، وبيئة تشغيل للعرض متعدد
المنصات لأنظمة **Android وiOS والويب وFlutter**.

## طريقتان لاعتماد Aether

يمكنك اعتماد Aether لإضافة واجهات مستخدم توليدية وتحديثات يقودها الخادم إلى
تطبيق قائم، أو لتطوير تطبيق جديد متعدد المنصات:

*   **تضمين أسطح مباشرة في تطبيق قائم**: ركِّب `AetherHost` (أو العنصر المخصص
    `<aether-host>`) داخل أي شاشة أو بطاقة أو لوحة سفلية قائمة على
    [Android](android) أو [iOS](ios) أو [الويب](web) أو [Flutter](flutter). ابثّ
    استجابات وكلاء [A2UI](a2ui) المباشرة أو أطلِق أسطحًا يقودها الخادم عبر
    الهواء—معروضة بعناصر Jetpack Compose وSwiftUI وHTML الدلالي وعناصر Flutter
    الأصلية بدلاً من `WebView` أو لوحة رسم بكسل بتقنية Wasm.
*   **[بناء تطبيق متعدد المنصات جديد بالكامل (greenfield)](quickstart)**: ألِّف
    الشاشات المشتركة مرة واحدة بصيغ Compose أو SwiftUI أو JSX أو Flutter وأطلِق
    تطبيقات أصلية عبر **Android وiOS والويب وFlutter** مع حِزم تعمل دون اتصال،
    ودعم التوطين، وتحديثات مباشرة عبر الأحداث المرسلة من الخادم (SSE).

وفي كلا مسارَي العمل، يمنح [`bin/aether mcp`](mcp) وكلاء البرمجة حلقة تحقق سريعة
بلا واجهة رسومية (`inspect` ← `validate` ← `fix` ← `fit` ← `render` ← `sim`) دون
الحاجة إلى تشغيل Xcode أو Gradle أو متصفح.

## البنية الأساسية

*   **أربع صيغ تأليف**: تُترجَم كل من **Compose** (`--dialect=compose`)،
    و**SwiftUI** (`--dialect=swiftui`)، و**JSX** من دون عبارات استيراد
    (`--dialect=jsx`)، و**Flutter** (`--dialect=flutter`) بسرعة ودون أي عبء من
    JVM أو خدمة Xcode إلى التمثيل نفسه تمامًا متعدد المنصات.
*   **شجرة تخطيط واجهة المستخدم**: تُترجَم الشاشات إلى شجرة تخطيط حتمية لواجهة
    المستخدم مع ارتباطات بيانات تفاعلية، ورموز تصميم W3C، وتحديثات تزايدية
    لواجهة المستخدم.
*   **عرض أصلي على كل منصة**:
    *   **Android**: عرض Jetpack Compose أصلي (`AetherHost`) مع دعم كامل
        لإمكانية الوصول عبر TalkBack.
    *   **iOS**: عرض SwiftUI أصلي (`AetherHost`) مع دعم كامل لإمكانية
        الوصول عبر VoiceOver.
    *   **الويب**: عناصر HTML دلالية معروضة من جانب الخادم (SSR) مع بيئة تشغيل
        JavaScript خفيفة تعمل مباشرةً على DOM ودعم كامل لإمكانية الوصول.
    *   **Flutter**: عناصر Flutter أصلية (`AetherHost`) عبر Dart FFI مع
        دعم كامل لإمكانية الوصول.
*   **تفاعل قابل للتوسعة مع المضيف**: سجِّل [دوال المضيف](host_functions) ذات
    الأنواع المحددة، أو اعرض إجراءات الشاشة لوكلاء الذكاء الاصطناعي باستخدام
    `useTool`، أو ضمِّن [تطبيقات MCP](mcp)، أو ركِّب
    [عروضًا أصلية](native_views) خاصة بالمنصة (مثل الخرائط أو رسوم Lottie
    المتحركة أو المشاهد ثلاثية الأبعاد) مع عرض احتياطي تلقائي والتحكم حسب
    الإصدار.

## المنصات المستهدفة

يوضّح الجدول التالي المنصات المدعومة وأدوات العرض الأساسية والحد الأدنى لإصدارات
بيئة التشغيل:

| المنصة      | أداة العرض الأساسية          | الحد الأدنى للإصدار             |
| :---------- | :--------------------------- | :------------------------------ |
| **Android** | Jetpack Compose              | Android 8.0+ (API 26+), Compose |
:             :                              : 1.5+                            :
| **iOS**     | SwiftUI                      | iOS 15.0+                       |
| **الويب**   | HTML وJavaScript المباشر على | Chrome 90+, Safari 14+, Firefox |
:             : DOM                          : 88+, Edge 90+                   :
| **Flutter** | عناصر Flutter وRust FFI      | Flutter 3.19+, Dart 3.3+        |

## التأليف بصيغتك المفضّلة

تُترجَم جميع صيغ **Compose**، و**SwiftUI**، و**JSX**، و**Flutter**،
و**Markdown**، و**A2UI** إلى التمثيل الوسيط نفسه، ويُحفَظ تبويب الكود الذي
تختاره عبر صفحات التوثيق. وتستخدم صيغ Compose وSwiftUI وFlutter استيرادات
المنصات القياسية، بينما توفّر JSX خطافات وعناصر أساسية محيطة جاهزة للاستخدام دون
عبارات استيراد.

يعرض المثال التالي مكوّن عدّاد تفاعلي:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun Counter() {
  var count by remember { mutableStateOf(0) }

  Row(
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Text("Count: $count", fontSize = 18.sp, fontWeight = FontWeight.Bold)
    Button(onClick = { count += 1 }) {
      Text("Increment")
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct Counter: View {
  @State private var count = 0

  var body: some View {
    HStack(spacing: 8) {
      Text("Count: \(count)")
        .font(.system(size: 18, weight: .bold))
      Button("Increment") {
        count += 1
      }
    }
  }
}
```

\=== "JSX"

```tsx
export function Counter() {
  const [count, setCount] = useState(0);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
      <span style={{ fontSize: 18, fontWeight: 'bold' }}>Count: {count}</span>
      <button onClick={() => setCount((c) => c + 1)}>Increment</button>
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class Counter extends StatefulWidget {
  const Counter({super.key});

  @override
  State<Counter> createState() => _CounterState();
}

class _CounterState extends State<Counter> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return Row(
      spacing: 8,
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Text(
          'Count: $count',
          style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
        ),
        ElevatedButton(
          onPressed: () => setState(() => count += 1),
          child: const Text('Increment'),
        ),
      ],
    );
  }
}
```

## الخطوات التالية

*   **[البدء السريع](quickstart)**: ضمِّن سطحًا مباشرًا في تطبيق قائم، أو اربط
    `aether mcp`، أو أنشئ هيكل تطبيق متعدد المنصات جديد بالكامل (greenfield).
*   **[خادم MCP والتحقق عبر CLI](mcp)**: اربط أدوات التحقق في Aether بوكيل
    برمجة.
*   **[توليد الكود بالذكاء الاصطناعي](ai_codegen)**: أنشئ شاشات باستخدام العناصر
    الدلالية الأساسية أو طابق نماذج التصميم باستخدام `inspect` و`fix` و`fit`.
*   **[A2UI والبث المباشر للوكلاء](a2ui)**: ابثّ أسطح وكلاء **A2UI** في الوقت
    الفعلي عبر **Android وiOS والويب وFlutter**.
*   **[حِزم SDK للعملاء](android)**: ضمِّن مضيف `AetherHost` في تطبيقات
    **Android وiOS والويب وFlutter** القائمة.
