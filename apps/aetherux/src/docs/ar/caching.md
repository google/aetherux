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
title: "التخزين المؤقت للتخطيطات وSWR"
layout: "default"
---

يتضمن Aether نظام تخزين مؤقت متعدد الطبقات بدلالات تقديم المحتوى القديم أثناء إعادة التحقق (stale-while-revalidate أو SWR) بحيث يتم تحميل الشاشات بسرعة وتظل متاحة دون اتصال بالإنترنت.

## بنية التخزين المؤقت

تبحث بيئات تشغيل العملاء عن الشاشات المترجمة عبر ثلاث طبقات تخزين:

1. **الطبقة 1 (التخزين المؤقت في الذاكرة)**: تخزّن التخطيطات النشطة في ذاكرة الوصول العشوائي (RAM) للتنقل السريع ذهابًا وإيابًا أثناء الجلسة.
2. **الطبقة 2 (التخزين المؤقت الدائم على القرص)**: تخزّن تخطيطات Protocol Buffer وJSON المترجمة في SQLite (على Android وiOS) أو في IndexedDB وCache Storage (على الويب) عبر مرات إعادة تشغيل التطبيق.
3. **الطبقة 3 (الخادم الأصلي)**: تجلب التخطيطات المحدّثة أو تصحيحات الفروق (delta patches) عبر الشبكة عند عدم العثور على البيانات في ذاكرة التخزين المؤقت أو عند إعادة التحقق في الخلفية.

## إعادة التحقق من الشاشة (`revalidate`)

بشكل افتراضي، يخزّن Aether تخطيطات الشاشات المترجمة مؤقتًا في الذاكرة ولا يعيد
التحقق منها في الخلفية أبدًا (`0`)، مما يتجنب طلبات الشبكة في الخلفية عندما
يتنقل المستخدمون بين الشاشات الثابتة.

بالنسبة إلى الشاشات التي تعرض بيانات تتغير باستمرار، يمكنك ضبط سياسة إعادة
التحقق: `revalidateSeconds` في `@Screen` في Compose وSwiftUI وFlutter، أو
`revalidate` في تصدير `metadata` لشاشة JSX. يوضّح الجدول التالي السياسات
المدعومة:

| السياسة                      | القيمة | السلوك                               |
| :--------------------------- | :----- | :----------------------------------- |
| **أبدًا** *(افتراضي)*        | `0`    | تخزّن الشاشة مؤقتًا في الذاكرة       |
:                              :        : للجلسة النشطة دون إعادة تحقق تلقائية :
:                              :        : في الخلفية.                          :
| **دائمًا**                   | `-1`   | تقدّم الشاشة المخزّنة مؤقتًا على     |
:                              :        : الفور وتطلق عملية إعادة تحقق SWR في  :
:                              :        : الخلفية عند كل زيارة.                :
| **ثوانٍ** *(على سبيل المثال، | `> 0`  | تعيد التحقق في الخلفية فقط عندما     |
: `60`)*                       :        : يكون عمر الإدخال المخزّن مؤقتًا أقدم :
:                              :        : من عدد الثواني المحدد.               :

تضبط الأمثلة التالية سياسات إعادة التحقق من الشاشة في JSX وCompose وDart:

\=== "Compose"

<!-- snippet: file
@Composable fun OverviewContent() { Text("OverviewContent") }
@Composable fun LiveFeedContent() { Text("LiveFeedContent") }
@Composable fun CheckoutContent() { Text("CheckoutContent") }
-->

```kotlin
// 1. Static UI: never revalidates in the background (the default)
@Screen(title = "Overview", revalidateSeconds = 0)
@Composable
fun OverviewScreen() {
  OverviewContent()
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title = "Live Feed", revalidateSeconds = 60)
@Composable
fun LiveFeedScreen() {
  LiveFeedContent()
}

// 3. Always: revalidates in the background on every visit
@Screen(title = "Checkout", revalidateSeconds = -1)
@Composable
fun CheckoutScreen() {
  CheckoutContent()
}
```

\=== "SwiftUI"

```swift
import SwiftUI

// 1. Static UI: never revalidates in the background (the default)
@Screen(title: "Overview", revalidateSeconds: 0)
struct OverviewScreen: View {
  var body: some View {
    Text("Overview")
  }
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: "Live Feed", revalidateSeconds: 60)
struct LiveFeedScreen: View {
  var body: some View {
    Text("Live Feed")
  }
}

// 3. Always: revalidates in the background on every visit
@Screen(title: "Checkout", revalidateSeconds: -1)
struct CheckoutScreen: View {
  var body: some View {
    Text("Checkout")
  }
}
```

\=== "JSX"

```tsx
// 1. Static UI (overview.tsx): never revalidates in the background (the default)
export const metadata = { title: "Overview", revalidate: 0 };

// 2. Time-based (live_feed.tsx): revalidates in the background once the cached screen is older than 60 seconds
export const metadata = { title: "Live Feed", revalidate: 60 };

// 3. Always (checkout.tsx): revalidates in the background on every visit
export const metadata = { title: "Checkout", revalidate: -1 };
```

\=== "Flutter"

<!-- snippet: file
class OverviewContent extends StatelessWidget {
  const OverviewContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Overview');
}
class LiveFeedContent extends StatelessWidget {
  const LiveFeedContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Live Feed');
}
class CheckoutContent extends StatelessWidget {
  const CheckoutContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Checkout');
}
-->

```dart
// 1. Static UI: never revalidates in the background (the default)
@Screen(title: 'Overview', revalidateSeconds: 0)
class OverviewScreen extends StatelessWidget {
  const OverviewScreen({super.key});
  @override
  Widget build(BuildContext context) => const OverviewContent();
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: 'Live Feed', revalidateSeconds: 60)
class LiveFeedScreen extends StatelessWidget {
  const LiveFeedScreen({super.key});
  @override
  Widget build(BuildContext context) => const LiveFeedContent();
}

// 3. Always: revalidates in the background on every visit
@Screen(title: 'Checkout', revalidateSeconds: -1)
class CheckoutScreen extends StatelessWidget {
  const CheckoutScreen({super.key});
  @override
  Widget build(BuildContext context) => const CheckoutContent();
}
```

### التحكم في الشبكة المدرك لحالة الجهاز

للحفاظ على طاقة البطارية وبيانات الجوال، توقف بيئات تشغيل العملاء تلقائيًا إعادة التحقق SWR في الخلفية مؤقتًا عند انطباق أي من الشروط التالية:

* الجهاز في **وضع الطاقة المنخفضة (Low Power Mode)** أو **وضع توفير البطارية (Battery Saver)** (أو مستوى البطارية أقل من 20%).
* فعّل المستخدم **توفير البيانات (Data Saver)** (ترويسة `Save-Data` أو `prefers-reduced-data`).
* الجهاز متصل بشبكة خلوية من الجيل الثاني **2G أو slow-2G**.
* الجهاز غير متصل بالإنترنت.

### إعادة التحقق البرمجية

يمكنك تشغيل إعادة تحقق صريحة في أي وقت (على سبيل المثال، استجابةً لإيماءة السحب للتحديث أو بعد اكتمال عملية تعديل):

```jsx
// Revalidate the active screen in the background
Aether.revalidate();

// Revalidate a specific route
Aether.revalidate("/dashboard");
```

## تجميع المسارات للعمل دون اتصال

اضبط استراتيجية التجميع الافتراضية للعمل دون اتصال لتطبيقك في `aether_app_config.json`:

```json
{
  "name": "My App",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager"
}
```

يتحكم الإعداد `offline` (`"eager"` أو `"lazy"` أو `"none"`) في كيفية تخزين المسارات مؤقتًا على الويب وتجميعها في الحِزم الثنائية لتطبيقات الجوال:

| وضع عدم الاتصال | سلوك الويب        | سلوك الجوال      | مجمَّع في أصول |
:                 :                   : (Android وiOS)   : التطبيق        :
| :-------------- | :---------------- | :--------------- | :------------- |
| **`"eager"`**   | يُجلب في الخلفية  | يُجمَّع داخل ملف | نعم            |
:                 : بعد تحميل الصفحة  : APK وكتالوج أصول :                :
:                 : الأولى ويُخزَّن   : تطبيق iOS        :                :
:                 : مؤقتًا مع النص    :                  :                :
:                 : البرمجي للصفحة    :                  :                :
:                 : ومواردها المحفوظة :                  :                :
| **`"lazy"`**    | يُجلب عبر HTTP    | يُجمَّع داخل ملف | نعم            |
: *(افتراضي)*     : عند التنقل        : APK وكتالوج أصول :                :
:                 : ويُخزَّن مؤقتًا   : تطبيق iOS        :                :
:                 : بعد الزيارة       :                  :                :
:                 : الأولى            :                  :                :
| **`"none"`**    | يُجلب مباشرةً من  | يُستبعد من حزمة  | لا             |
:                 : الخادم عند كل     : الأصول المحلية   :                :
:                 : زيارة (لا يُخزَّن :                  :                :
:                 : مؤقتًا على القرص  :                  :                :
:                 : أبدًا)            :                  :                :

على نظامَي Android وiOS، يتم تجميع المسارات المميّزة بالقيمة `"eager"` أو
`"lazy"` في حزمة الأصول الأصلية للتطبيق بحيث يتم عرض التطبيق فورًا
عند التشغيل البارد حتى بدون اتصال بالشبكة. يمكنك تجاوز السياسة الافتراضية على
المسارات الفردية باستخدام `<Screen offline="none">` في JSX أو
`@Screen(offline = "none")` في Compose أو `@Screen(offline: 'none')` في Dart.

### التشغيل البارد دون اتصال على الويب

افتراضيًا، يعمل دعم عدم الاتصال على الويب داخل علامة تبويب مفتوحة: إذا انقطع
الاتصال، يستمر التنقل بين المسارات المخزّنة مؤقتًا. أما المتصفح الذي يبدأ بدون
شبكة (علامة تبويب جديدة، أو إعادة تحميل، أو تطبيق مثبَّت يُفتح دون اتصال) فلا
يمكنه تحميل الصفحة إطلاقًا ما لم يقدّمها عامل خدمة (Service Worker). يمكن
لتطبيقات الأجهزة اللوحية وأجهزة Chromebook والعمل الميداني تفعيله:

```json
{
  "offline": { "mode": "eager", "service_worker": true, "pwa": true }
}
```

*   **`service_worker`**: تسجّل الصفحات `/_aether/sw.js?offline=1`. يحتفظ بصفحات
    المسارات التي تسمح بالتخزين المؤقت دون اتصال (`"eager"` أو `"lazy"`، وليس
    `"none"` أبدًا، ولا الاستجابات الموسومة بـ `Cache-Control: no-store` أبدًا)،
    وبوقت التشغيل وورقة الأنماط والنصوص البرمجية ذات تجزئة المحتوى، ويقدّمها عند
    تعذّر الوصول إلى الشبكة. تتجه عمليات التنقل دائمًا إلى الشبكة أولًا.
*   **`pwa`**: يربط أيضًا بيان تطبيق الويب (`/site.webmanifest`) ليمكن تثبيت
    التطبيق. يتضمّن `service_worker`.
*   **`mode`**: وضع المسار الافتراضي، كما تضبطه الصيغة النصية لـ `offline`.

### التعديلات دون اتصال

أدرِج في `offline.queue` إجراءات الخادم التي يمكنها انتظار عودة الاتصال:

```json
{
  "offline": { "queue": ["/api/todos/*"] }
}
```

عند عدم الاتصال، يُبقي هذا الإجراء تعديله المتفائل ظاهرًا على الشاشة ويُرسَل عند
عودة الاتصال، من الأقدم إلى الأحدث، مع ترويسة `Idempotency-Key`. اربط
`sys.offline.pending` لعرض عدد التعديلات المنتظرة. إذا رفض الخادم أحدها (مثلًا
`409 Conflict`)، يُتراجَع عن تعديل الكيان الخاص به ويحتوي `sys.offline.rejected`
على `{url, status}`. تفشل الإجراءات الأخرى دون اتصال بالرسالة
`Network error: offline`. لا تُدرِج إلا الإجراءات الآمنة عند إرسالها مرتين أو
التي يحترم خادمها `Idempotency-Key` (تتضمّن `conformance/STATE_SEMANTICS.md` §6a
القواعد الكاملة).

يضع Android وiOS الإجراءات نفسها في قائمة الانتظار عندما لا يتلقّى الطلب أي
استجابة. تبقى قائمة الانتظار محفوظة حتى بعد إعادة تشغيل التطبيق، وتُرسَل عند
عودة الشبكة أو عند رجوع التطبيق إلى الواجهة. يفعّلها المضيف من الحزمة التي
يشحنها:
`OfflineQueue.configure(context, OfflinePolicy.fromBundle(bundle), stateStore)`
على Android و `OfflineQueue.shared.configure(policy: .fromBundle(bundleBytes:
bundle), stateStore: store)` على iOS. يبقى تعديل الكيان المتفائل ظاهرًا على
الشاشة حتى إعادة تشغيل التطبيق؛ وبعدها تجلب استجابة الطلب المُعاد إرساله حالة
الخادم.

لمسح كل ما يحتفظ به التطبيق على الجهاز (مثلًا عند تسجيل الخروج)، استدعِ
`window.AetherPlugins.offline.clearOfflineData()` على الويب أو
`OfflineQueue.clear()` على Android وiOS؛ فهو يتجاهل أيضًا التعديلات المنتظرة،
كما يفعل تسجيل الدخول بحساب آخر.

## تجزئة المحتوى وإعادة التحقق التزايدي

يحسب Aether تجزئات محتوى حتمية للمسارات والأصول عبر التطبيق بأكمله:

* **ترويسات الطلب الشرطي**: يرسل العملاء ترويسات `If-None-Match` (ETag) وترويسات التحقق القياسية عند إعادة التحقق من الشاشات والأصول المخزّنة مؤقتًا مع الخادم.
* **التحديثات التزايدية**: عند إعادة التحقق، يرسل الخادم فقط الأشجار الفرعية وفروق البيانات المعدّلة، ويعيد `304 Not Modified` عندما يكون المحتوى المخزّن مؤقتًا محدّثًا.
* **تحديثات دقيقة لواجهة المستخدم**: تحتفظ بيئات تشغيل العملاء بنسخ العروض الحالية للمكونات غير المتغيرة وتحدّث العقد المعدّلة فقط دون إعادة رسم الشاشة بالكامل.
