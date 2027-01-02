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
sidebar_title: "العروض الأصلية"
description: "ضمّن حزم العروض الأصلية المقيّدة بالإصدارات في Jetpack Compose وSwiftUI وReact وFlutter، بالإضافة إلى إطارات HTML وiframe المعزولة."
layout: "default"
---

ضمّن عناصر المنصة المخصّصة—مثل الخرائط، أو رسوم Lottie المتحركة، أو
المشاهد ثلاثية الأبعاد (3D)، أو مكونات React الحالية—داخل تخطيطات Aether
كحزم عروض أصلية مقيّدة بالإصدارات مع عرض بديل تلقائي على ثنائيات الهواتف
الأقدم. ولعناصر HTML المضمّنة المعزولة أو عناصر الويب التابعة لجهات
خارجية، استخدم `<HTML>` أو `<iframe>`.

## الحزم والملف `client_versions.json`

أعلن عن الحزم الرسمية (`@aether/lottie` و`@aether/three-live`
و`@aether/mermaid-live`) أو المجلدات المحلية
(`./src/native_views/<ViewName>`) في الملف `aether_app_config.json` إلى
جانب قيمة `client_version` النشطة لديك:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^2.0",
    "./src/native_views/CustomCard": {}
  }
}
```

يتتبع الملف `client_versions.json` الإصدارات الرئيسية للعروض الأصلية
التي رُبطت بكل ملف ثنائي مُصدَر للعميل. وأثناء تنفيذ `aether build`:

1.  يحلّل Aether ملفات البيان (`aether_native_view.json`)، ويكتب الملف
    `aether.lock.json`، ويتوقف عند الخطأ إذا غيّر `client_version` موجود
    مجموعة الحزم المرتبطة به (مطالباً إياك برفع قيمة `client_version`).
2.  يولّد تعريفات ذات أنواع ثابتة (`aether_native_views.d.ts`
    و`aether_native_views.kt`) بالإضافة إلى ارتباطات
    `NativeViewsRegistry`.
3.  في وقت الطلب، إذا كانت ترويسة `X-Aether-Client-Version` الخاصة
    بالعميل تفتقر إلى حزمة مستخدمة في المسار، يستبدل الخادم بها العرض
    البديل `fallback` قبل إرسال الرد.

قواعد وتشخيصات العروض الأصلية:

*   **خاصية `type` ثابتة ودون عناصر فرعية (`AE1091` و`AE1104`)**: يتطلب
    المكون `<NativeView>` نص `type` معروفاً وقت الترجمة (`AE1091`)،
    ويستقبل المحتوى عبر الخصائص المحددة الأنواع وخاصية `fallback` بدلاً
    من العقد الفرعية (`AE1104`).
*   **وحدة مفقودة (`AE1062`)**: يفشل استيراد مسار نسبي مفقود في وضعي
    `parity` و`strict` (`AE1062`).

## إنشاء حزمة عرض أصلي وتسجيلها

تحتوي الحزمة المحلية الموجودة ضمن `src/native_views/<ViewName>/` على
الملف `aether_native_view.json` (`contract: "^3"` و`props` و`events`)،
وتنفيذات المنصات (`android/` و`ios/` و`web/` و`flutter/` الاختياري)،
والملف `fallback.tsx`.

على نظام Android، سجّل تنفيذ Compose باستخدام `NativeViews.register`
(بينما تستخدم SwiftUI الصيغة
`NativeViews.register("<Name>") { scope in ... }`):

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

داخل دالة البناء، اقرأ الخصائص التفاعلية عبر `props` (`string` و`number`
و`boolean` و`list` و`obj`)، أو أطلق الأحداث المعلَنة عبر
`dispatch("onMarkerClick", ...)`، أو صيّر `Fallback(modifier)`. احرص
دائماً على تمرير خاصية `fallback` لكل نسخة:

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

## تركيب مكونات React على الويب (`react_bridge`)

على الويب، يمكن للملف `web.mjs` الخاص بالعرض الأصلي تصدير مكون React
قياسي (يستقبل الخصائص، ودوال رد النداء للأحداث، والكائن الاختياري
`{ state, Aether }`) أو استخدام الحزمة `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

اضبط `web.plugins.react_bridge` في الملف `aether_app_config.json`
باستخدام مسارات ESM عبر شبكة CDN أو مستضافة ذاتياً (`preload`: إما
`"auto"` أو `"eager"` أو `"never"`):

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

تُبقي الاستضافة الذاتية لكل من `react` و`react-dom/client` توجيه
`script-src` في سياسة أمان المحتوى (CSP) للصفحة مقتصراً على `'self'`.

## تضمين HTML وإطارات iframe المعزولة {#embed-sandboxed-html-and-iframes}

استخدم `<HTML>` أو `<iframe>` (`AndroidView(WebView)` في Compose،
و`WKWebView` على iOS، وإطار `<iframe>` معزول على الويب، و`WebViewWidget`
على Flutter) لعرض ترميز `srcDoc` مضمّن أو مستندات `src` خارجية:

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```tsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

*   **جسر `postMessage` ثنائي الاتجاه**: يؤدي ربط `params` إلى تخزين
    التحديثات مؤقتاً حتى يكتمل تحميل الإطار الضيف (أو يرسل
    `{ type: "aether:ready" }`)، ثم يرسل
    `{ type: "aether:params", params }`. ويؤدي استدعاء
    `window.parent.postMessage({ type: "aether:message", data }, "*")`
    داخل الإطار الضيف إلى تشغيل `onMessage` مع `$event.data`
    و`$event.origin`.
*   **بيئة عزل واعية بالثقة**: تستخدم المسارات الموثوقة
    (`sandbox.trusted_routes`) القيم الافتراضية
    `allow-scripts allow-same-origin allow-forms allow-popups`. أما في
    المسارات غير الموثوقة، فيجرّد الخادم السمة `allow-same-origin` دون
    قيد أو شرط ليعمل الإطار في مصدر `null` معتم دون وصول إلى ملفات تعريف
    الارتباط أو DOM للمضيف. وتُفحص عناوين `src` الديناميكية مقابل
    `SECURITY_SAFE_URL`، بينما تمر تحديثات `srcDoc` عبر Trusted Types
    (يرصد الرمز `AE1064` رموز sandbox غير المعروفة؛ وترصد الرموز من
    `AE4001` إلى `AE4003` قوالب HTML المضمّنة غير الصالحة).
*   **تطبيقات MCP (`<McpApp>`)**: لتضمين موارد تطبيقات MCP التفاعلية
    (`ui://`) عبر JSON-RPC 2.0 (SEP-1865)، استخدم `<McpApp>` بدلاً من
    `<HTML>`. راجع [بث أسطح A2UI المباشرة](a2ui)
    و[إعداد الخادم](server#mcp-app-embeds).

## دوال المضيف للحزم {#package-host-functions}

يمكن لحزمة العرض الأصلي أيضاً التصريح عن خريطة `host_functions` اختيارية في
الملف `aether_native_view.json` حتى تستدعي التطبيقات واجهات الحزمة الأمرية عبر
`await Aether.host(id, args)` دون كتابة شيفرة ربط في `src/host_functions/`:

```json
{
  "host_functions": {
    "threeLive.readCamera": {
      "description": "Reads camera pose from a mounted <ThreeLive> view.",
      "allowUntrusted": false,
      "platforms": ["web", "android", "ios"],
      "params": {"viewId": {"type": "string"}}
    }
  }
}
```

*   **قواعد مساحة الأسماء والتعارض**: يجب أن يبدأ كل معرّف بـ `<namespace>.`
    (بصيغة camelCase لاسم الحزمة دون نطاق افتراضياً، أو
    `host_functions_namespace`). البادئة `aether.*` محجوزة، وتؤدي تعارضات
    المعرّفات بين الحزم إلى فشل البناء.
*   **يحتاج الويب إلى المكوّن الإضافي `actions`**: بدونه لا تفعل استدعاءات دوال
    المضيف شيئاً على الويب. أدرجه ضمن `web.plugins` في
    `aether_native_view.json`، وستحصل عليه التطبيقات التي تستخدم الحزمة.
*   **موثوقة افتراضياً**: القيمة الافتراضية لـ `allowUntrusted` هي `false`؛
    وتُرفض المسارات غير الموثوقة وضيوف MCP App بخطأ `SecurityError`.
*   **التسجيل التلقائي وتوليد الشيفرة**: يصدر الملف `aether_native_views.d.ts`
    كلّاً من `<Component>HostFunctions` و`<Component>HostFunctionId`. تستدعي
    أدوات التشغيل الأصلية رموز `register_host_functions` الاختيارية على
    Android وiOS وmacOS وFlutter
    (`registerAllNativeViewHostFunctions(controller)`) قبل
    `AppHostFunctions.registerAll` حتى تكون الأولوية لتجاوزات التطبيق. وعلى
    الويب، تصدر الصفحات الكاملة وسوم `<script src="..." defer>` دون تكرار
    لنصوص `web.host_functions` المجهّزة بعد بيئة التشغيل وقبل
    `src/host_functions/web.ts`، بحيث تسجّل المسارات التي لا تتضمن عنصر العرض
    دوال مضيف الحزمة وتبقى الأولوية لتجاوزات التطبيق. أما ملفات العميل الأقدم
    التي لا تحتوي على دالة فتُعيد `undefined` دون كسر `client_versions.json`.
*   **`@aether/three-live` (المحرك المثبّت `2.3.1`)**: يسجّل تلقائياً
    `threeLive.readCamera` و`threeLive.getBounds` و`threeLive.capturePhoto`
    (يحفظ الصورة في `Aether.blobs` / `AetherBlobRegistry`؛ ينطبق الخيار
    `options.mimeType` على الويب بينما يرمّز Android وiOS بصيغة PNG
    `image/png`؛ كما يتضمن `onPhotoCaptured` الحقل الاختياري `blobId`)
    و`threeLive.activateAR` (تفعيل غير متكرر الأثر) و`threeLive.exportModel`
    (`"glb"` أو `"usdz"`) و`threeLive.encodeSceneLink`
    و`threeLive.decodeSceneLink` (تنسيق raw DEFLATE + base64url دون حشو
    `#s=z:` بحد ترميز `128 KiB` وحد فك ترميز متدفق `256 KiB`). جميعها السبع
    مقصورة على المسارات الموثوقة (`allowUntrusted: false`)، وعمليات البحث عن
    العروض مقيدة بمرجع ضعيف لكل `StateStore` مالك. في الإصدار المثبّت
    `three-live` `v2.3.1`، تكون `cameraControls` و`minCameraOrbit`
    و`maxCameraOrbit` تفاعلية على المنصات الثلاث جميعها، بينما تكون
    `shadowIntensity` و`shadowSoftness` تعمل على الويب فقط. أما خصائص
    `screenSpaceContactShadows*` فتعمل على الويب وAndroid.

## الخطوات التالية

*   استدعِ دوال المضيف الراجعة المحددة الأنواع دون واجهة مستخدم مخصّصة
    في [دوال المضيف](host_functions).
*   ركّب `AetherHost` في [Android](android)، أو [iOS](ios)، أو
    [الويب](web)، أو [Flutter](flutter)، أو
    [React Native](react_native).
