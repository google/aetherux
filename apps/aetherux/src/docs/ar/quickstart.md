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
title: "البدء السريع"
layout: "default"
---

ابدأ استخدام Aether في أقل من خمس دقائق. يوضّح لك هذا الدليل كيفية التحقق من بيئتك، وإنشاء هيكل مشروع، وتشغيل خادم التطوير، ومعاينة التخطيطات المباشرة على Android وiOS والويب.

## إعداد بيئتك

### تثبيت واجهة سطر الأوامر المستقلة (CLI)

ثبّت الملفات الثنائية المُجمّعة مسبقًا لواجهة سطر الأوامر وبيئة تشغيل AetherUX
مباشرةً من GitHub:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

### أو البناء من الكود المصدري

استنسخ المستودع وشغّل أمر التشخيص المدمج للتحقق من تثبيت المترجمات وبيئات التشغيل المطلوبة على جهازك:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
```

يتحقق الأمر `make doctor` من الأدوات التالية:

* **Python 3.9+**: تجميع الأصول وأدوات واجهة سطر الأوامر (CLI).
* **Rust وCargo 1.75+**: المترجمات الأساسية، ومحرك التخطيط، والخادم.
* **Node.js 18+ أو `esbuild`**: حازم TypeScript وبيئة تشغيل الويب.
*   **Java 17+ JDK** *(اختياري)*: مطلوب فقط لبناء حِزم APK لنظام Android؛ أما
    شاشات Compose فتُترجَم بلغة Rust خالصة دون JVM.
* **Swift 5.9+ وAndroid SDK** *(اختياري)*: بيئات تشغيل الجوال الأصلية.

إذا كانت إحدى الأدوات مفقودة، يطبع `make doctor` أوامر التثبيت الخاصة بنظام التشغيل لديك.

### تثبيت الاعتماديات المحلية

شغّل هدف الإعداد لتثبيت الاعتماديات المحلية وتكوين أغلفة CLI:

```bash
make setup
```

## بدء تشغيل خادم التطوير

ابدأ تشغيل الخادم المحلي مع تفعيل إعادة التحميل الفوري (Hot Reload):

```bash
make dev
```

افتح `http://localhost:8080/_aether` في متصفحك لتشغيل **Aether Studio**، وهي بيئة العمل التفاعلية التي تتضمن:

*   معاينات متعددة المنصات لأنظمة Android وiOS والويب وWindows وFlutter.
* محرر كود مباشر مع إعادة تحميل فوري.
* فاحص رموز التصميم والجدول الزمني للشبكة.

### المعاينة على هاتفك (رمز QR)

لاختبار تطبيقك على هاتف فعلي قبل بناء تطبيق جوال مستقل، امسح رمز QR المطبوع في
الطرفية بواسطة `make dev` (أو `bin/aether dev`) باستخدام تطبيق **AetherUX**
المصاحب على Android أو iOS. يفتح التطبيق المصاحب مشروعك في جلسة تطوير معزولة
ويعرض واجهات Jetpack Compose وSwiftUI أصلية مع إعادة التحميل الفوري دون الحاجة
إلى تثبيت Xcode أو Android Studio.

لبدء تشغيل الخادم في وضع الإنتاج بدون مراقبات التطوير، شغّل الأمر التالي:

```bash
make server
```

## إنشاء هيكل مشروع

أنشئ تطبيقًا جديدًا من القالب القياسي (تُعدّ **Compose** عبر `--dialect=compose`
الصيغة الافتراضية؛ مرِّر `--dialect=swiftui` أو `--dialect=jsx` أو
`--dialect=flutter` لصيغ SwiftUI أو JSX أو Flutter):

```bash
bin/aether init my-app
cd my-app
```

ينشئ هذا الأمر تخطيط المشروع التالي:

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── src/
│   ├── index.kt             # Default landing screen (or index.swift / index.tsx / index.dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and Kotlin/Swift artifacts
```

## إنشاء شاشتك الأولى

عدّل `src/index.kt` (أو `src/index.swift` أو `src/index.tsx` أو
`src/index.dart`) لبناء شاشة عدّاد تفاعلية:

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Home")
@Composable
fun HomeScreen() {
  var likes by remember { mutableStateOf(0) }

  Box(
    modifier = Modifier
      .background(Color(0xFFF8FAFC))
      .padding(24.dp)
      .fillMaxHeight()
  ) {
    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      Text(
        "Hello Aether!",
        fontSize = 24.sp,
        fontWeight = FontWeight.Bold,
        color = Color(0xFF0F172A),
      )
      Text(
        "Likes: $likes",
        fontSize = 16.sp,
        color = Color(0xFF64748B),
      )
      Button(
        variant = ComponentVariant.Primary,
        onClick = { likes += 1 },
      ) {
        Text("Like Screen")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Home")
struct HomeScreen: View {
  @State private var likes = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Hello Aether!")
        .font(.system(size: 24, weight: .bold))
        .foregroundStyle(Color(hex: 0x0F172A))
      Text("Likes: \(likes)")
        .font(.system(size: 16))
        .foregroundStyle(Color(hex: 0x64748B))
      Button("Like Screen") {
        likes += 1
      }
      .buttonStyle(.borderedProminent)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(hex: 0xF8FAFC))
  }
}
```

\=== "JSX"

```jsx
import { Box, Stack, Text, Button, useState } from 'aetherux';

export default function HomeScreen() {
  const [likes, setLikes] = useState(0);

  return (
    <Box style={{ backgroundColor: "#F8FAFC", padding: 24, minHeight: "100%" }}>
      <Stack direction="vertical" spacing={16} alignment="center">
        <Text style={{ fontSize: 24, fontWeight: "bold", color: "#0F172A" }}>
          Hello Aether!
        </Text>
        <Text style={{ fontSize: 16, color: "#64748B" }}>
          Likes: {likes}
        </Text>
        <Button
          variant="primary"
          onClick={() => setLikes(likes + 1)}
        >
          Like Screen
        </Button>
      </Stack>
    </Box>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Home')
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int likes = 0;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(24),
      color: const Color(0xFFF8FAFC),
      child: Column(
        spacing: 16,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          const Text(
            'Hello Aether!',
            style: TextStyle(
              fontSize: 24,
              fontWeight: FontWeight.bold,
              color: Color(0xFF0F172A),
            ),
          ),
          Text(
            'Likes: $likes',
            style: const TextStyle(fontSize: 16, color: Color(0xFF64748B)),
          ),
          ElevatedButton(
            onPressed: () => setState(() => likes += 1),
            child: const Text('Like Screen'),
          ),
        ],
      ),
    );
  }
}
```

احفظ الملف. ستُعاد قراءة تغييراتك تلقائيًا في المتصفح ومحاكي الأجهزة المحمولة المتصل.

## البناء للأجهزة المحمولة

استخدم الأوامر التالية لبناء مشروعك وتشغيله على محاكي Android أو محاكي iOS:

=== "Android"

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on an Android emulator or connected device with hot reload
make run-android
```

=== "iOS"

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with hot reload
make run-ios
```
