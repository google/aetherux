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
title: "العروض الأصلية"
layout: "default"
---

يتيح لك Aether تضمين العروض الأصلية الخاصة بالمنصة (مثل الخرائط، وبث الكاميرا، ورسوم Lottie المتحركة، والمشاهد ثلاثية الأبعاد، أو عناصر واجهة المستخدم الحالية في React وJetpack Compose وSwiftUI) داخل تخطيطات متعددة المنصات مع خصائص محددة الأنواع وعرض بديل تلقائي.

## المكونات المخصصة مقابل العروض الأصلية

يدعم Aether ثلاث طرق لتوسيع مكتبة المكونات لديك:

*   **المكونات المخصصة (`src/components/`)**: تُبنى من خلال تركيب عناصر Aether
    الأساسية (`Column`، `Row`، `Box`، `Text`، `Button`) بلغة JSX أو Compose أو
    Dart. ولا تتطلب أي كود مضيف خاص بالمنصة وتُعرَض عبر Android وiOS والويب.
* **حِزم العروض الأصلية (`src/native_views/` أو `@aether/*`)**: مكونات مدعومة بتنفيذات خاصة بالمنصة في Jetpack Compose وSwiftUI وعناصر الويب المخصصة أو مكونات React، مقترنة بملف بيان (`aether_native_view.json`) وواجهة مستخدم بديلة (Fallback).
*   **المكونات المسجَّلة لدى المضيف**: عناصر مخصصة مسجَّلة مباشرةً في سجل
    المكونات المخصصة لتطبيق العميل (على سبيل المثال، `<my-chart />` أو
    `<NativeView type="Chart" />`). يؤدي استيراد مسار نسبي غير موجود على القرص
    إلى إصدار خطأ التشخيص `AE1062` (مع الاسترداد كمكوّن مخصص يعرضه المضيف في
    الوضع المتساهل فقط).

## هيكل الدليل

توجد حِزم العروض الأصلية المحلية في `src/native_views/<ViewName>/`:

```text
src/native_views/NativeMapView/
├── aether_native_view.json  # Package manifest, typed props, and events
├── android/                 # Jetpack Compose implementation
├── ios/                     # SwiftUI implementation
├── web/                     # Web custom element or React module
├── flutter/                 # Flutter implementation (optional)
└── fallback.tsx             # Default Aether fallback component
```

## التصريح عن عرض أصلي في مسار

بمجرد تهيئة حزمة عرض أصلي في مشروعك، يمكنك استخدامها في Compose أو SwiftUI أو
JSX أو Flutter مع التحقق من الخصائص في وقت الترجمة:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp

@Composable
fun StoreLocatorScreen() {
  NativeMapView(
    latitude = 37.7749,
    longitude = -122.4194,
    zoom = 14.0,
    modifier = Modifier.height(300.dp).clip(RoundedCornerShape(12.dp))
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Store Locator")
struct StoreLocatorScreen: View {
  var body: some View {
    NativeMapView(
      latitude: "37.7749",
      longitude: "-122.4194",
      zoom: "14"
    )
    .frame(height: 300)
    .cornerRadius(12)
  }
}
```

=== "JSX"

```tsx
import { NativeMapView } from "@aether/maps";

export default function StoreLocatorScreen() {
  return (
    <NativeMapView
      latitude={37.7749}
      longitude={-122.4194}
      zoom={14}
      style={{
        height: 300,
        borderRadius: 12,
      }}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:aether_flutter/native_map_view.dart';
import 'package:flutter/material.dart';

class StoreLocatorScreen extends StatelessWidget {
  const StoreLocatorScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(12),
      child: SizedBox(
        height: 300,
        child: const NativeMapView(
          latitude: 37.7749,
          longitude: -122.4194,
          zoom: 14,
        ),
      ),
    );
  }
}
```

## الحِزم وإدارة إصدارات العميل

كل عرض أصلي هو حزمة ذات إصدار. تتحلل المجلدات المحلية ضمن `src/native_views/` كـ `local/<Folder>` (`1.0.0`)، بينما يُشار إلى الحِزم الرسمية للطرف الأول مثل `@aether/lottie` و`@aether/three-live` باسم الحزمة. صرّح عن حِزم العروض الأصلية التي يستخدمها تطبيقك في `aether_app_config.json` إلى جانب `client_version` الحالي:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^1.0",
    "./src/native_views/CustomCard": {}
  }
}
```

إذا حذفت `native_views`، يضمّن Aether كل مجلد موجود ضمن `src/native_views/`.

يسجّل ملف `client_versions.json` الإصدارات الرئيسية لحِزم العروض الأصلية التي ربطها كل ملف ثنائي لعميل تم إصداره:

```json
{
  "android": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "ios": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "web": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1, "local/CustomCard": 1 } } } }
}
```

عند تشغيل `bin/aether build`، ينفّذ خط أنابيب البناء الخطوات التالية:

1. يحلّل جميع حِزم العروض الأصلية المهيأة ويكتب `aether.lock.json`.
2. يسجّل الإدخال الخاص بـ `client_version` في `client_versions.json` إذا لم يكن موجودًا بعد. وإذا كان الإدخال موجودًا بالفعل وتغيرت الإصدارات الرئيسية للحِزم المرتبطة، يفشل البناء ويطالبك بزيادة `client_version` حتى تظل الملفات الثنائية للأجهزة الجوالة الصادرة سابقًا متوافقة.
3.  ينشئ `aether_native_views.d.ts` (للغتَي TypeScript وJSX)
    و`aether_native_views.kt` (للغة Kotlin) وروابط Dart من بيان كل حزمة، مما
    يفرض أنواع الخصائص (`AE1066`) وينبّه إلى الخصائص غير المصرَّح عنها
    (`AE1049`) في وقت الترجمة.
4. ينشئ `NativeViewsRegistry.kt` و`NativeViewsRegistry.swift` لبيئات تشغيل عملاء الأجهزة الجوالة ويضمّن إصدار العميل المرسَل في ترويسة الطلب `X-Aether-Client-Version`.
5.  على الخادم، إذا لم يتضمن `X-Aether-Client-Version` الخاص بالعميل الطالب حزمة
    عرض أصلي مستخدمة في مسار، يستبدل الخادم تلقائيًا هذا العرض الأصلي بمحتواه
    البديل (`fallback`) قبل إرسال استجابة التخطيط.

## الحِزم الرسمية للطرف الأول

يتضمن Aether حِزم عروض أصلية رسمية للطرف الأول:

*   **`@aether/lottie` (`<Lottie>` / `Lottie()`)**: تعرض رسوم Bodymovin المتجهة
    بصيغة JSON (`.json`) ورسوم `dotLottie` (`.lottie`) المتحركة عبر Android
    (`lottie-compose`) وiOS (`lottie-ios`) والويب (`lottie-web`) وFlutter
    (`lottie`).
*   **`@aether/three-live` (`<ThreeLive>` / `ThreeLive()`, `<xr-live>`)**: تعرض
    مشاهد ثلاثية الأبعاد تفاعلية وأصول GLB/glTF عبر Android (Filament) وiOS
    (RealityKit) والويب (`<three-live>` WebGL2/WebXR).
*   **`@aether/mermaid-live` (`<MermaidLive>` / `MermaidLive()`)**: تعرض مخططات
    متوافقة مع Mermaid عبر Android وiOS والويب وFlutter باستخدام محرك
    Mermaid-Live المستقل.

راجع وثائق كل مكتبة والحِزم المصدرية في `native_views/lottie/`
و`native_views/three-live/` و`native_views/mermaid-live/` (بما في ذلك ملفات بيان
`aether_native_view.json` الخاصة بها) للاطّلاع على القائمة الكاملة للخصائص
المدعومة والأحداث وإعدادات المنصات.

\=== "Compose"

```kotlin
import androidx.compose.runtime.Composable
import coil3.compose.AsyncImage
import com.google.aetherux.Lottie

@Composable
fun CelebrationBanner() {
  Lottie(
    url = "/assets/confetti.lottie",
    playbackState = "playing",
    loop = true,
    fallback = {
      AsyncImage(model = "/assets/confetti_poster.png", contentDescription = "Celebration confetti")
    },
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct CelebrationBanner: View {
  var body: some View {
    Lottie(
      url: "/assets/confetti.lottie",
      playbackState: "playing",
      loop: true,
      fallback: {
        AsyncImage(url: URL(string: "/assets/confetti_poster.png"))
          .accessibilityLabel("Celebration confetti")
      }
    )
  }
}
```

\=== "JSX"

```tsx
import { Lottie } from "@aether/lottie";

export default function CelebrationBanner() {
  return (
    <Lottie
      url="/assets/confetti.lottie"
      playbackState="playing"
      loop
      fallback={<img src="/assets/confetti_poster.png" alt="Celebration confetti" />}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:lottie/lottie.dart';

class CelebrationBanner extends StatelessWidget {
  const CelebrationBanner({super.key});

  @override
  Widget build(BuildContext context) {
    return Lottie.network(
      '/assets/confetti.lottie',
      repeat: true,
      errorBuilder: (context, error, stackTrace) => Image.network(
        '/assets/confetti_poster.png',
        semanticLabel: 'Celebration confetti',
      ),
    );
  }
}
```

## تأليف حزمة عرض أصلي

يحتوي دليل حزمة العرض الأصلي الكامل على الملفات التالية:

*   `aether_native_view.json`: بيان الحزمة الذي يصرّح عن `name` و`version`
    و`contract` (`"^3"`) و`component` و`props` و`types` و`events` و`playback`
    و`security` وكتل المنصات (`android`، `ios`، `web`).
* `android/<View>.kt` و`ios/<View>.swift`: تنفيذات المنصات التي تسجّل المكوّن باستخدام `NativeViews.register("<Component>", allowUntrusted = ...)`.
* `web/web.html` و`web/<view>.mjs`: عنصر ويب مخصص أو وحدة مكوّن React.
*   `fallback.tsx`: تنفيذ Aether الخاص بالحزمة للمنصات التي لا تنفّذها الحزمة
    تنفيذًا أصليًا.

### التسجيل على Android

على Android، تسجّل حزمة العرض الأصلي تنفيذ Jetpack Compose الخاص بها باستخدام `NativeViews.register`:

<!-- snippet: host
@androidx.compose.runtime.Composable
fun GoogleMapView(latitude: Double, longitude: Double, modifier: androidx.compose.ui.Modifier) {}
-->

```kotlin
package com.google.aetherux.views.maps

import com.google.aetherux.render.NativeViews

fun registerNativeMapView() {
  NativeViews.register("NativeMapView", allowUntrusted = true) { modifier ->
    val lat = props.number("latitude") ?: 37.4220
    val lng = props.number("longitude") ?: -122.0841
    GoogleMapView(latitude = lat, longitude = lng, modifier = modifier)
  }
}
```

داخل كتلة التسجيل:

* يقرأ `props` خصائص العقدة باستخدام أدوات وصول محددة النوع (`string`، `number`، `boolean`، `list`، `obj`) ويعيد التركيب تلقائيًا عند تحديث الارتباطات التفاعلية.
* يشغّل `dispatch("onMarkerClick", "id" to markerId)` معالجات الأحداث المصرَّح عنها للعقدة مع حقول حمولة `$event`.
*   يعرض `Fallback(modifier)` قيمة `fallback` للعقدة.

يوفر نظام iOS واجهة برمجة التطبيقات المطابقة `NativeViews.register("NativeMapView") { scope in ... }` في SwiftUI.

### المحتوى البديل (`fallback`)

الخاصية `fallback` للعرض الأصلي هي واجهة المستخدم البديلة الخاصة بتلك النسخة. لا
يقبل العرض الأصلي عناصر فرعية: لا تستطيع حزمته تفسير عُقد Aether، لذا فإن
تمريرها خطأ في الترجمة البرمجية (`AE1104`). ويُعرَض المحتوى البديل تلقائيًا
عندما لا يتضمن الملف الثنائي للعميل الحزمة، وفي المسارات غير الموثوقة عندما تمنع
الحزمة التنفيذ غير الموثوق، وأثناء الرسم الأولي لـ HTML المعروض من الخادم على
الويب:

<!-- snippet: expr
import { Lottie } from "@aether/lottie";
---
-->

```jsx
<Lottie
  url="https://example.com/heart.json"
  playbackState="playing"
  fallback={<Image src="/heart_poster.png" alt="Heart illustration" />}
/>
```

## عروض React الأصلية على الويب

على الويب، يمكنك تركيب مكونات React الحالية ومكتبات عناصر الواجهة الخارجية داخل عروض Aether الأصلية باستخدام الإضافة `react_bridge`. عندما يتضمن مسارٌ عرضًا أصليًا مدعومًا بوحدة React من نوع `web.mjs` أو `web.js`، يعرض Aether المحتوى البديل أثناء العرض من جانب الخادم (SSR) ويركّب مكوّن React لدى العميل باستخدام `createRoot`.

### نماذج التأليف

يمكنك تأليف عروض React الأصلية للويب باستخدام ثلاثة أنماط بحسب مدى تكامل المكوّن مع حالة Aether:

#### النموذج 1: مكوّن React قياسي (موصى به لإعادة الاستخدام)

اكتب مكوّن React قياسيًا يستقبل الخصائص ودوال الاستدعاء للأحداث مباشرةً:

<!-- snippet: host -->

```jsx
// src/native_views/CustomCard/web.mjs
import React from "react";

export default function CustomCard({ title = "Featured Item", count = 0, onClick }) {
  return (
    <div className="custom-card" onClick={onClick}>
      <h3>{title}</h3>
      <span>Count: {count}</span>
    </div>
  );
}
```

يمرّر Aether تلقائيًا تحديثات الخصائص التفاعلية ويربط دوال الاستدعاء للأحداث (`onClick` و`onTap` والأحداث المخصصة المصرَّح عنها في `aether_native_view.json`). يتيح لك ذلك مشاركة المكونات مباشرةً مع تطبيقات React الحالية أو Storybook دون إضافة استيرادات خاصة بـ Aether.

#### النموذج 2: خطافات جسر React في Aether

عندما يحتاج مكوّن React إلى الاشتراك في مفاتيح حالة الشاشة المشتركة أو إرسال الإجراءات مباشرةً، استورِد `useAetherState` و`useAetherAction` من `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items, setItems] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

#### النموذج 3: خصائص وقت التشغيل المحقونة

يستقبل كل عرض أصلي مركَّب من React أيضًا `state` و`Aether` في كائن الخصائص الخاص به لتكامل خفيف الوزن دون استيراد `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/MetricCard/web.mjs
import React from "react";

export default function MetricCard({ title, state, Aether }) {
  return (
    <div className="metric-card" onClick={() => Aether?.executeAction("refreshMetrics")}>
      <span>{title}</span>: <strong>{state?.metricValue ?? "N/A"}</strong>
    </div>
  );
}
```

## خريطة الاستيراد والتحميل المسبق في SSR

لاستخدام عروض React الأصلية على الويب، هيّئ الإضافة `react_bridge` في `aether_app_config.json` واربط محدِّدَي الوحدات `react` و`react-dom/client` بشبكة CDN المفضلة لديك أو بمسارات الحِزم المستضافة ذاتيًا:

=== "CDN"

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "https://esm.sh/react@19",
          "react-dom/client": "https://esm.sh/react-dom@19/client"
        }
      }
    }
  }
}
```

=== "Self-hosted"

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "/vendor/react.19.0.0.js",
          "react-dom/client": "/vendor/react-dom.19.0.0.client.js"
        }
      }
    }
  }
}
```

يُضاف أي أصل خارجي مدرج في `imports` تلقائيًا إلى توجيه `script-src` في سياسة أمان المحتوى (CSP) للصفحة؛ بينما تحافظ الاستضافة الذاتية للحِزم على تقييد `script-src` بـ `'self'`.

### أوضاع التحميل المسبق في SSR

يتحكم إعداد `preload` في توقيت إصدار الخادم لوسوم `<link rel="modulepreload">` الخاصة بالإضافة والوحدات المرتبطة بها:

| الوضع | السلوك |
| :--- | :--- |
| **`"auto"`** *(افتراضي)* | يُصدر روابط `modulepreload` فقط في المسارات التي تحتوي على عرض أصلي، بما في ذلك حزمة `web.js` الخاصة بكل عرض أصلي نشط. |
| **`"eager"`** | يُصدر روابط `modulepreload` في كل مسار. |
| **`"never"`** | يحذف روابط `modulepreload` ويحمّل الوحدات عند الطلب عند تركيب عرض أصلي. |

في مسار يحتوي على عرض أصلي مع تهيئة CDN الموضحة أعلاه، يُصدر الخادم خريطة الاستيراد وروابط التحميل المسبق التالية داخل `<head>`:

```html
<script type="importmap">
{
  "imports": {
    "aether/plugins/react_bridge": "/_aether/scripts/plugins/react_bridge.<hash>.js",
    "react": "https://esm.sh/react@19",
    "react-dom/client": "https://esm.sh/react-dom@19/client"
  }
}
</script>
<link rel="modulepreload" href="/_aether/scripts/plugins/react_bridge.<hash>.js">
<link rel="modulepreload" href="https://esm.sh/react@19">
<link rel="modulepreload" href="https://esm.sh/react-dom@19/client">
<link rel="modulepreload" href="/_aether/native_views/ThreeLive/web.js">
```
