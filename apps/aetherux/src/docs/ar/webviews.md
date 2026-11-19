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
title: "عناصر HTML المعزولة وعروض الويب"
layout: "default"
---

يدمج `<HTML>` (أو `<iframe>`) منفذ عرض ويب معزولاً لعرض مقتطفات HTML السطرية، أو أدوات الطرف الثالث التفاعلية، أو مستندات الويب الخارجية عبر الويب (عنصر `<iframe>` معزول)، وAndroid (`AndroidView(WebView)`)، وiOS (`WKWebView`).

للاطّلاع على المكونات المدعومة بـ Jetpack Compose وSwiftUI والعناصر المخصّصة للويب بصورة أصلية، راجع [العروض الأصلية](native_views).

## الخصائص

يوضّح الجدول التالي الخصائص المدعومة في `<HTML>` / `<iframe>`:

```props
- name: src
  type: "string"
  description: عنوان URL بعيد أو نسبي لتحميله داخل منفذ العرض المعزول. يتم التحقق من صحته مقابل `SECURITY_SAFE_URL`.

- name: "srcDoc / sourceHTML"
  type: "string"
  description: سلسلة ترميز HTML سطرية لعرضها داخل بيئة العزل. تدعم ارتباطات الحالة التفاعلية.

- name: params
  type: "Record<string, any> | string"
  description: حمولة JSON تفاعلية تُوجَّه إلى الإطار الضيف عبر `postMessage` (`{ type: "aether:params", params }`) كلما تغيّرت الحالة المرتبطة.

- name: title
  type: "string"
  default: '"HTML Viewport"'
  description: عنوان متاح تعلنه قارئات الشاشة.

- name: sandbox
  type: "string"
  description: رايات أذونات بيئة العزل لعنصر iframe مفصولة بمسافات (مثل `"allow-scripts allow-forms"`).

- name: onMessage
  type: "(event: { data: any; origin: string }) => void"
  description: الإجراء الذي يتم تشغيله عندما يرسل الإطار الضيف رسالة (`{ type: "aether:message", data }`) إلى المضيف.
```

## ترميز HTML السطري وعناوين URL البعيدة

استخدم `srcDoc` (أو `WebView.loadDataWithBaseURL` داخل `AndroidView` في Compose)
لعرض ترميز HTML معزول، أو `src` (`WebView.loadUrl`) لتضمين عنوان URL خارجي:

\=== "Compose"

```kotlin
AndroidView(
  factory = { context ->
    WebView(context).apply {
      contentDescription = "Status widget"
      loadDataWithBaseURL(
        null,
        "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
        "text/html",
        "UTF-8",
        null,
      )
    }
  },
  modifier = Modifier.fillMaxWidth().height(120.dp).clip(RoundedCornerShape(8.dp)),
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var page = WebPage()
-->

```swift
// import WebKit; @State private var page = WebPage()
WebView(page)
  .accessibilityLabel("Status widget")
  .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120)
  .clipShape(RoundedRectangle(cornerRadius: 8))
  .onAppear {
    page.load(
      html: "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
    )
  }
```

=== "JSX"

```jsx
<HTML
  title="Status widget"
  srcDoc="<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
  style={{ width: "100%", height: 120, borderRadius: 8 }}
/>
```

\=== "Flutter"

```dart
// package:webview_flutter/webview_flutter.dart
Semantics(
  label: 'Status widget',
  child: ClipRRect(
    borderRadius: BorderRadius.circular(8),
    child: SizedBox(
      height: 120,
      child: WebViewWidget(
        controller: WebViewController()
          ..loadHtmlString(
            "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
          ),
      ),
    ),
  ),
)
```

## المراسلة بين المضيف والضيف (`params` و`onMessage`)

تدير إضافة وقت التشغيل `iframe` في Aether التواصل ثنائي الاتجاه عبر `postMessage` بين الشاشة المضيفة والإطار المضمَّن:

1. **من المضيف إلى الضيف (`params`)**: عند ربط `params` على `<HTML>` أو `<iframe>`، تخزّن بيئة التشغيل التحديثات مؤقتًا حتى ينتهي الإطار الضيف من التحميل (أو يرسل `{ type: "aether:ready" }`)، ثم ترسل `{ type: "aether:params", params }` إلى كائن `window` الخاص بالإطار كلما تغيّر كائن JSON المتسلسل.
2. **من الضيف إلى المضيف (`onMessage`)**: عندما يستدعي الكود داخل الإطار الضيف `window.parent.postMessage({ type: "aether:message", data: payload }, "*")`، يرسل Aether الإجراء `onMessage` على عنصر `<HTML>` / `<iframe>` المالك مع `$event.data` و`$event.origin`.

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```jsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

## أمان بيئة العزل المدرك للثقة

يفرض Aether عزلاً صارمًا للأصل والنصوص البرمجية على عروض الويب المضمَّنة:

* **المسارات الموثوقة**: المسارات المدرجة في `sandbox.trusted_routes` في `aether_app_config.json` تستخدم افتراضيًا `sandbox="allow-scripts allow-same-origin allow-forms allow-popups"`، وتحترم سلاسل رايات `sandbox` المخصّصة.
* **المسارات غير الموثوقة**: في المسارات غير الموثوقة، يزيل الخادم تلقائيًا الراية `allow-same-origin` من السمة `sandbox` (`sandbox="allow-scripts allow-forms allow-popups"`)، حتى لو تضمنتها سلسلة `sandbox` مخصّصة. يضمن ذلك تشغيل الإطارات المضمَّنة في المسارات غير الموثوقة داخل أصل `null` معتم وعدم قدرتها على قراءة ملفات تعريف ارتباط المضيف أو `localStorage` أو عقد DOM الأبوية.
* **فرض عناوين URL الآمنة والأنواع الموثوقة (Trusted Types)**: يتم التحقق من صحة ارتباطات `src` الديناميكية مقابل `SECURITY_SAFE_URL` (مما يحظر مخططَي `javascript:` و`vbscript:`)، وتُغلَّف تحديثات `srcDoc` الديناميكية عبر سياسة Trusted Types الخاصة بالمتصفح قبل الإسناد.
