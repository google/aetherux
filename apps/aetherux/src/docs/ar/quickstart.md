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

يمكنك اعتماد Aether لإضافة واجهات مستخدم توليدية وتحديثات يقودها الخادم إلى
تطبيق قائم، أو لتطوير تطبيق جديد متعدد المنصات:

*   **[تضمين أسطح مباشرة في تطبيق قائم](#embed-live-surfaces-in-an-existing-app)**:
    ركِّب `AetherHost` داخل تطبيق قائم على **Android
    وiOS والويب وFlutter** لبث واجهات وكلاء [A2UI](a2ui) أو إطلاق أسطح يقودها
    الخادم عبر الهواء.
*   **[إنشاء هيكل تطبيق متعدد المنصات جديد بالكامل (greenfield)](#scaffold-a-greenfield-multiplatform-app)**:
    ألِّف الشاشات المشتركة مرة واحدة وعاينها عبر المنصات مع إعادة التحميل الفوري
    المباشر والمعاينة على الهاتف.

وفي أيٍّ من مسارَي العمل، اربط [`aether mcp`](mcp) بوكيل برمجة للتحقق السريع بلا
واجهة رسومية.

## تثبيت أداة Aether CLI

ثبِّت الملفات الثنائية المُجمَّعة مسبقًا لواجهة سطر الأوامر وبيئة تشغيل AetherUX
مباشرةً من GitHub:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

وللبناء من الكود المصدري بدلاً من ذلك، استنسخ المستودع وشغِّل `make doctor`
و`make setup`:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
make setup
```

يتحقق الأمر `make doctor` من الأدوات المحلية التالية:

*   **Python 3.9+**: تجميع الأصول وتنسيق أوامر CLI.
*   **Rust وCargo 1.75+**: المترجمات المكتوبة بلغة Rust خالصة، ومحرك العرض بلا
    واجهة رسومية، وخادم HTTP/2.
*   **Node.js 18+ أو `esbuild`**: تجميع TypeScript وبيئة تشغيل الويب.
*   **Java 17+ JDK وAndroid SDK وSwift 5.9+ وFlutter SDK** *(اختياري)*: مطلوبة
    فقط عند بناء الملفات الثنائية الأصلية للمضيف؛ أما شاشات Compose وSwiftUI
    وJSX وFlutter فتُترجَم بلغة Rust خالصة.

### ربط `aether mcp` بوكيل البرمجة لديك (اختياري)

أضف `aether mcp` إلى إعدادات MCP الخاصة بوكيل البرمجة لديك (على سبيل المثال،
`.mcp.json` أو `~/.gemini/settings.json`) حتى يتمكن وكيلك من التحقق من شاشات
Aether وإصلاحها تلقائيًا (`aether fix`) ومطابقتها على مستوى البكسل
(`aether fit`) ومحاكاتها:

```json
{
  "mcpServers": {
    "aether": {
      "command": "aether",
      "args": ["mcp"]
    }
  }
}
```

راجع [خادم MCP والتحقق عبر CLI](mcp) للاطلاع على مرجع الأدوات الكامل.

## تضمين أسطح مباشرة في تطبيق قائم {#embed-live-surfaces-in-an-existing-app}

ركِّب سطح مضيف Aether داخل أي شاشة أو بطاقة أو لوحة سفلية قائمة لعرض واجهات
مستخدم يقودها الخادم عبر الهواء أو بث استجابات وكلاء [A2UI](a2ui) المباشرة:

\=== "Android"

<!-- snippet: host -->

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun PromoCardSlot(layoutCache: LayoutCache) {
  val viewport = remember { AetherHostState() }
  val stateStore = remember { StateStore() }

  DisposableEffect(Unit) {
    RouteResolver.resolveLocal("/promo_card", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewport, stateStore, layoutCache)
    }
    onDispose {
      viewport.close()
      stateStore.close()
    }
  }

  AetherHost(
    viewportState = viewport,
    stateStore = stateStore,
    layoutCache = layoutCache,
  )
}
```

\=== "iOS"

<!-- snippet: host -->

```swift
import AetherUXSdk
import SwiftUI
import aether_client_core_shared

struct PromoCardSlot: View {
  @State private var viewport = AetherHostState()
  @State private var stateStore = StateStore()

  var body: some View {
    AetherHost(
      viewportState: viewport,
      stateStore: stateStore,
      trust: .hostOwned
    )
  }
}
```

\=== "Web"

<!-- snippet: host -->

```tsx
import { AetherHost } from '@aetherux/react';

export function PromoCardSlot() {
  return <AetherHost serverUrl="https://ui.example.com" route="/promo_card" />;
}
```

\=== "Flutter"

<!-- snippet: host -->

```dart
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class PromoCardSlot extends StatelessWidget {
  const PromoCardSlot({super.key, required this.controller});
  final RuntimeController controller;

  @override
  Widget build(BuildContext context) {
    return AetherHost(controller: controller);
  }
}
```

راجع أدلة التكامل الكاملة لأنظمة [Android](android) و[iOS](ios) و[الويب](web)
و[Flutter](flutter) لربط حالة المضيف ثنائية الاتجاه (`StateStore`
و`StateBridge`)، ودوال رد النداء في `HostFunctionRegistry`، والعروض الأصلية.

## إنشاء هيكل تطبيق متعدد المنصات جديد بالكامل (greenfield) {#scaffold-a-greenfield-multiplatform-app}

استخدم `bin/aether init` لإنشاء هيكل تطبيق متعدد المنصات جديد بالكامل
(greenfield)—أو بيئة تأليف محلية للمسارات التي تقدمها داخل تطبيق مضيف قائم—مع
الخيار `--dialect=compose` أو `--dialect=swiftui` أو `--dialect=jsx` أو
`--dialect=flutter`:

```bash
bin/aether init my-app --dialect=compose
cd my-app
bin/aether dev
```

ينشئ هذا الأمر تخطيط المشروع التالي:

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── AGENTS.md                # Preconfigured AI agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and client bundles
```

افتح `http://localhost:8080/_aether` في متصفحك لتشغيل **Aether Studio**، الذي
يضم معاينات جنبًا إلى جنب لأنظمة **Android وiOS والويب وFlutter**، ومحرر Monaco
مباشرًا، وفاحصًا لرموز التصميم، وجدولاً زمنيًا للشبكة. وللمعاينة على هاتف فعلي
دون الحاجة إلى Android Studio أو Xcode، امسح رمز QR الظاهر في الطرفية باستخدام
تطبيق **AetherUX** المصاحب على Android أو iOS.

## تعديل شاشتك الأولى

افتح `src/index.kt` (أو `src/index.swift` أو `src/index.tsx` أو
`src/index.dart`) لبناء شاشة عدّاد تفاعلية. تستخدم صيغ Compose وSwiftUI وFlutter
استيرادات المنصات القياسية، بينما تستخدم JSX الخطاف المحيط `useState` دون عبارات
استيراد:

\=== "Compose"

```kotlin
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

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
      Button(onClick = { likes += 1 }) {
        Text("Like Screen")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct HomeScreen: View {
  @State private var likes = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Hello Aether!")
        .font(.system(size: 24, weight: .bold))
        .foregroundStyle(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
      Text("Likes: \(likes)")
        .font(.system(size: 16))
        .foregroundStyle(Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255))
      Button("Like Screen") {
        likes += 1
      }
      .buttonStyle(.borderedProminent)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
  }
}
```

\=== "JSX"

```tsx
export default function HomeScreen() {
  const [likes, setLikes] = useState(0);

  return (
    <div style={{ backgroundColor: '#F8FAFC', padding: 24, minHeight: '100%' }}>
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 16,
        }}
      >
        <h1 style={{ fontSize: 24, fontWeight: 'bold', color: '#0F172A', margin: 0 }}>
          Hello Aether!
        </h1>
        <p style={{ fontSize: 16, color: '#64748B', margin: 0 }}>
          Likes: {likes}
        </p>
        <button onClick={() => setLikes((n) => n + 1)}>Like Screen</button>
      </div>
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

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

احفظ الملف لإعادة تحميل تغييراتك فوريًا عبر Aether Studio والتطبيق المصاحب على
الجوال والمحاكيات المتصلة.

## بناء حِزم مستقلة لتطبيق جديد بالكامل (greenfield)

شغِّل الأوامر التالية لبناء وتشغيل حِزم مستقلة لتطبيق جديد بالكامل (greenfield):

=== "Android"

```bash
make build-android
make run-android
```

=== "iOS"

```bash
make build-ios
make run-ios
```

\=== "Web"

```bash
bin/aether build --platform=web
make server
```

\=== "Flutter"

```bash
bin/aether build --platform=flutter
cd flutter && flutter run
```
