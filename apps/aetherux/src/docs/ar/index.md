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

Aether هو إطار عمل لواجهات المستخدم الأصلية يضع الذكاء الاصطناعي أولاً لأنظمة
Android وiOS والويب وFlutter، ويوفّر تحديثات سريعة يقودها الخادم. يمكنك دمج
Aether كواجهة مستخدم يقودها الخادم داخل تطبيق قائم، أو استخدام Aether لبناء
تطبيق متعدد الشاشات.

## البنية الأساسية والنموذج الذهني

*   **تأليف يضع الذكاء الاصطناعي أولاً**: تُعدّ **Compose**
    (`--dialect=compose`، الصيغة الافتراضية)، و**SwiftUI**
    (`--dialect=swiftui`)، و**JSX** (`--dialect=jsx`)، و**Flutter**
    (`--dialect=flutter`) صيغ تأليف من الدرجة الأولى تُترجَم في أقل من مللي
    ثانية بلغة Rust خالصة دون أي عبء من JVM أو Xcode.
* **تمثيل وسيط (IR) متعدد المنصات**: تُترجَم الشاشات إلى تمثيل وسيط خفيف ومدمج ومستقل عن المنصة، ومصمَّم باستخدام رموز التصميم القياسية المعتمدة من W3C.
* **عرض أصلي (Native rendering)**:
  - **Android**: عرض Jetpack Compose أصلي (`UiViewportCanvas`) مع دعم كامل لإمكانية الوصول.
  - **iOS وmacOS**: عرض SwiftUI أصلي (`UiViewportCanvas`) مع دعم كامل لإمكانية الوصول.
  - **Web**: عناصر HTML دلالية مع بيئة تشغيل JS خفيفة ودعم كامل لإمكانية الوصول.
* **قابلية التوسعة**: يمكنك بناء مكونات مخصصة بالكامل من عناصر Aether الأساسية متعددة المنصات، أو تسجيل مكونات أصلية مخصصة بالكامل (مثل بطاقة مخصصة أو خريطة أو مشغّل فيديو محسَّن لكل منصة) عبر بروتوكول العروض الأصلية (`src/native_views/`) مع عرض احتياطي تلقائي والتحكم حسب الإصدار.

## آلية العمل

تؤلّف المكونات بصيغ Compose أو SwiftUI أو JSX أو Flutter، وتترجمها إلى حزمة
واجهة مستخدم ثنائية مدمجة، وتبثّها إلى عملاء الأجهزة الأصلية والويب.

## المنصات المستهدفة

يوضّح الجدول التالي المنصات المدعومة وأدوات العرض الأساسية والحد الأدنى للإصدارات:

| المنصة | أداة العرض الأساسية | الحد الأدنى للإصدار |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0+ (API 26+), Compose 1.5+ |
| **iOS** | SwiftUI | iOS 15.0+ |
| **Web** | HTML وJavaScript | Chrome 90+, Safari 14+, Firefox 88+, Edge 90+ |

## التأليف

يمكنك تأليف شاشات Aether بصيغ Compose (الافتراضية) أو SwiftUI أو JSX أو Flutter
أو Markdown. ويُحفَظ تبويب الكود الذي تختاره عبر جميع صفحات الوثائق. يعرض المثال
التالي مكوّن عدّاد تفاعلي مكتوبًا بصيغ Compose وSwiftUI وJSX وFlutter:

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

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

@Screen(title: "Counter")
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

```jsx
import { Stack, Text, Button, useState } from 'aetherux';

export function Counter() {
  const [count, setCount] = useState(0);

  return (
    <Stack direction="horizontal" spacing={8} alignment="center">
      <Text style={{ fontSize: 18, fontWeight: "bold" }}>Count: {count}</Text>
      <Button title="Increment" onClick={() => setCount(c => c + 1)} />
    </Stack>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Counter')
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

* **[البدء السريع](quickstart)**: أنشئ أول مشروع Aether وشغّله في خمس دقائق.
* **[توليد الكود بالذكاء الاصطناعي وتحويل التصميم إلى كود](ai_codegen)**: أنشئ شاشات باستخدام مكونات دلالية بدون CSS أو حوّل النماذج المرئية باستخدام `bin/aether inspect`.
* **[واجهة المستخدم التوليدية باستخدام A2UI](a2ui)**: أنشئ واجهات [A2UI](https://a2ui.org) التصريحية وابثّها عبر المنصات المتعددة.
* **[عناصر التخطيط الأساسية](primitives)**: استكشف حاويات التخطيط مثل `Box` و`Stack` و`ScrollView`.
* **[الحالة والتفاعلية](state)**: تعرّف على كيفية عمل الحالة المحلية وتخزين العميل وبيانات الخادم معًا.
* **[حِزم SDK للعملاء](android)**: ادمج Aether في تطبيقات Android أو iOS أو الويب الحالية.
