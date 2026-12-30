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
title: "المسارات والتخزين المؤقت والجلب المسبق"
sidebar_title: "المسارات والتخزين المؤقت والجلب المسبق"
description: "التوجيه القائم على الملفات، والتنقل متعدد المنصات، وانتقالات العروض، والتخزين المؤقت للتخطيطات بأسلوب تقديم القديم أثناء إعادة التحقق (SWR)، وطوابير العمل دون اتصال، والجلب المسبق للمسارات."
layout: "default"
---

يربط Aether الملفات الموجودة في `src/` بالمسارات مباشرةً، ويخزّن الشاشات
المترجمة مؤقتاً عبر الذاكرة والقرص وفق دلالات تقديم القديم أثناء إعادة
التحقق (SWR)، ويجلب المسارات القادمة مسبقاً قبل أن يكمل المستخدم النقر.

## التسلسل الهرمي للمسارات القائمة على الملفات

تتبع المسارات تخطيط مجلد `src/` لديك، ويمكنها المزج بين ملفات `.kt`
و`.swift` و`.tsx` و`.dart` و`.md` و`.a2ui` في المشروع نفسه:

```text
src/
├── index.kt            -> /
├── checkout.tsx        -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].swift      -> /products/:id (dynamic route parameter)
```

## الروابط والتنقل البرمجي والانتقالات

انتقل تصريحياً باستخدام `<Link href="/products/42">` (أو
`LinkAnnotation.Url` في Compose، أو `Link` في SwiftUI) أو برمجياً عبر
مختلف الصيغ:

*   **Compose**:
    `navigate("/products/42", replace = false, transition = "slide-left")`
    و`back()`.
*   **SwiftUI**:
    `@Environment(\.aetherRouter) private var router`
    (`router.push` و`router.replace` و`router.back`)، أو
    `Aether.router.push(...)`.
*   **JSX**: `const router = useRouter()` (`router.push`
    و`router.replace` و`router.back` و`router.prefetch`)، أو
    `Aether.router.push(...)`. فضّل استخدام `useRouter` على
    `useNavigate` (`AE1039`)، ولا تُشر أبداً إلى `router` أو
    `navigate` المجرّدين (`AE1050`)، ولا تربط معالج `Navigate`
    برابط يحمل `target="_blank"` (`AE1075`).
*   **Flutter**: `Navigator.of(context).pushNamed('/products/42')`
    و`pushReplacementNamed` و`pop`.

المسارات مخصّصة لشاشات التطبيق نفسه. على الويب، يُعرض الزر الذي ينتقل عند
النقر إلى عنوان URL مطلق (`http://` أو `https://`) كرابط يُفتح في علامة تبويب جديدة
(`target="_blank"` و`rel="noopener noreferrer"`)، ما لم تحدّد أنت هدفًا أو
`rel`. وعلى Android وiOS تحدّد سياسة الروابط الخارجية في التطبيق السلوك.

قيم `transition` المدعومة هي `"slide-left"` و`"slide-right"` و`"fade"`
و`"zoom"` و`"none"` (وعند إغفالها، يستنتج العملاء الاتجاه من التسلسل
الهرمي للمسارات).

### المسارات الفرعية داخل الصفحة

يمكن للشاشة أن تحتفظ بمكدّس عروض خاص بها: `<Router initialPath="/home">`
مع عناصر فرعية `<Route path="/details">` في JSX، و`NavigationStack(path:)`
في SwiftUI، و`NavHost` مع وجهات `composable(...)` في Compose. ويؤدي
الانتقال إلى أحد هذه المسارات (`router.push('/details')`
و`path.append("/details")` و`navController.navigate("/details")`) إلى
تبديل العرض الظاهر في مكانه: لا تُجلب أي صفحة، ويحتفظ شريط العناوين بعنوان
URL الخاص بالشاشة. ومع `historyMode="browser"`، يصبح كل تبديل إدخالاً في
سجل المتصفح، فتنتقل أزرار الرجوع والتقدّم في المتصفح و`router.back()` بين
العروض. ويشير المسار الذي يعرّفه موجّه الشاشة دائماً إلى ذلك العرض، حتى
عند وجود صفحة بالمسار نفسه، ويعمل بالطريقة نفسها على الخادم وعلى استضافة
ثابتة ضمن مسار فرعي.

### الموقع داخل المسار نفسه و`replace`

لتحديث `?query` أو `#hash` أو حالة السجل `state` أو عنوان الصفحة `title` دون
إعادة جلب الشاشة الحالية أو إلغاء تحميلها (مثلاً على الاستضافات الثابتة أو تحت
`base_path` أو حول عروض أصلية ذات حالة)، استخدم `Aether.router` (أو
`useRouter()`):

*   `location()`: تعيد `{ pathname, search, hash, state, title? }` للإدخال النشط
    (مُهيّأة من عنوان URL الحالي أو مسار الرابط العميق الأوّلي).
*   `pushLocation({ query?, hash?, state?, title? })`: تدفع إدخال سجل جديداً داخل
    المسار نفسه. في `query`، تعيّن السلاسل النصية المفتاح، وتحذفه `null`، وتُحفظ
    المفاتيح المحذوفة من الكائن. في `hash`، تعيّن السلسلة النصية (مع `#` أو دونها)
    الجزء، وتمسحه `null` أو `""`، ويُحفظ عند إغفاله. تُزال عمليات الدفع المتتالية
    المتطابقة (`pathname + search + hash` و`state`).
*   `replaceLocation({ query?, hash?, state?, title? })`: تحدّث الإدخال الحالي في
    مكانه دون دفع. وعند إغفال `state` تكون قيمتها الافتراضية `null` عند الدفع
    وتُحفظ قيمة `state` الحالية عند الاستبدال.
*   `onLocationChange((loc, { source }) => ...)`: تشترك في أحداث `'push'` و`'replace'`
    و`'pop'` (الرجوع/التقدم في المتصفح، التعديل اليدوي للـ hash، زر الرجوع في Android،
    الرجوع في iOS، و`PopScope` في Flutter) وتعيد دالة لإلغاء الاشتراك.
*   `replace(path, { transition? })`: تستبدل المسار الحالي عبر الويب وبيئات التشغيل
    الأصلية (مماثلة لـ `push`).

لا تغيّر `pushLocation` و`replaceLocation` الأصل أو المخطط أو `pathname` أبداً
(تمرير `pathname` يرمي `TypeError`). على الويب، تُفعَّل هذه الدوال عبر
`"web": { "plugins": { "hooks": true } }` (مُفعَّلة افتراضياً في القوالب
و`aether_studio`، وتعمل مع `"spa": false` دون تحميل جلب SPA متعدد المسارات)،
وتحافظ على `base_path`، وتستعيد `document.title`
المحفوظة عند `popstate`، وتعود إلى مكدّس داخل الذاكرة على الأصول المعتمة
(`SecurityError`). وفي المسارات غير الموثوقة وضيوف MCP App، لا يُعدّل شريط
العناوين أو العنوان أبداً ويبقى السجل داخل الذاكرة حصراً. كما أن الحمولات محدودة
(`256 KiB` لـ `state` المسلسلة، و`64 KiB` لكل من `search` و`hash`، و`4 KiB` لـ
`title`، و`200` إدخال في المكدّس داخل الذاكرة). وعلى Android وiOS وFlutter، يفعّل
الدفع اعتراض الرجوع الأصلي ويلغيه عند عودة المكدّس إلى العمق `1`.

## التخزين المؤقت للتخطيطات ثلاثي المستويات وSWR (`revalidate`)

يحلّ العملاء التخطيطات عبر ثلاثة مستويات: **المستوى 1** (ذاكرة تخزين
مؤقت للجلسة داخل الذاكرة)، و**المستوى 2** (SQLite على Android وiOS
وFlutter؛ وIndexedDB وCache Storage على الويب)، و**المستوى 3** (التحقق
من ETag عبر HTTP/2 مع الخادم الأصلي الذي يعيد `304 Not Modified` أو
فروقات تدريجية للشجرة الفرعية والحالة).

اضبط آلية SWR في الخلفية لكل شاشة عبر `@Screen(revalidateSeconds = ...)`
في Compose وSwiftUI وFlutter، أو عبر
`export const metadata = { revalidate: ... }` في JSX:

| السياسة | القيمة | السلوك |
| :--- | :--- | :--- |
| **أبداً** *(افتراضي)* | `0` | يقدّم من ذاكرة الجلسة المؤقتة دون أي طلب شبكة في الخلفية. |
| **SWR محدد بوقت** | `> 0` *(على سبيل المثال، `60`)* | يقدّم واجهة المستخدم المخزّنة مؤقتاً فوراً ويعيد التحقق في الخلفية عندما يتجاوز عمرها `N` ثانية. |
| **SWR دائماً** | `-1` | يقدّم واجهة المستخدم المخزّنة مؤقتاً فوراً ويعيد التحقق في الخلفية في كل زيارة. |

شغّل إعادة التحقق اليدوية (مثل السحب للتحديث) باستخدام
`Aether.revalidate()` أو `Aether.revalidate("/dashboard")`. تتوقف آلية
SWR في الخلفية مؤقتاً بشكل تلقائي عندما يكون الجهاز غير متصل بالإنترنت،
أو على شبكة خلوية من الجيل الثاني (2G) أو 2G البطيئة، أو في وضع توفير
البيانات، أو في وضع الطاقة المنخفضة أو موفّر البطارية (`< 20%`).

## التحزيم دون اتصال وطابور التعديلات

اضبط الحقل `"offline"` في الملف `aether_app_config.json` (وتجاوز
المسارات الحساسة باستخدام `@Screen(offline = "none")` أو
`<Screen offline="none">`):

| الوضع | الجوال (Android وiOS وFlutter) | الويب |
| :--- | :--- | :--- |
| **`"lazy"`** *(افتراضي)* | يُحزّم ضمن حزمة الأصول الأصلية للعمل دون اتصال من أجل بدء تشغيل بارد فوري. | يُجلب عند التنقل ويُخزّن مؤقتاً بعد الزيارة الأولى. |
| **`"eager"`** | يُحزّم ضمن حزمة الأصول الأصلية للعمل دون اتصال. | يُسخّن مسبقاً في الخلفية بعد التحميل الأولي للصفحة. |
| **`"none"`** | يُستبعد من الحزمة المحلية؛ ويُجلب مباشرةً في كل زيارة. | لا يُخزّن مؤقتاً على القرص أبداً. |

*   **بدء التشغيل البارد دون اتصال على الويب**: اضبط
    `"offline": { "mode": "eager", "service_worker": true, "pwa": true }`
    لتسجيل `/_aether/sw.js?offline=1` و`/site.webmanifest` حتى
    يُعاد تحميل علامات التبويب وتُشغّل دون اتصال.
*   **طابور التعديلات دون اتصال**: أضف نقاط النهاية المتكررة الآمنة
    (idempotent) إلى قائمة السماح ضمن
    `"offline": { "queue": ["/api/todos/*"] }`. تحتفظ الاستدعاءات
    دون اتصال بتحديثات واجهة المستخدم المتفائلة على الشاشة وتعيد
    تشغيلها بترتيب الوارد أولاً يُنفّذ أولاً (FIFO) مع ترويسة
    `Idempotency-Key` عند عودة الاتصال (يحصي `sys.offline.pending`
    التعديلات المنتظرة؛ بينما تتراجع عمليات رفض الخادم وتملأ
    `sys.offline.rejected`). فعّل الحفظ الدائم على الجوال عبر
    `OfflineQueue.configure(...)` على Android
    و`OfflineQueue.shared.configure(...)` على iOS، وامسح بيانات
    المستخدم المخزّنة مؤقتاً عند تسجيل الخروج باستخدام
    `OfflineQueue.clear()` أو
    `window.AetherPlugins.offline.clearOfflineData()`.

## استراتيجيات الجلب المسبق

اضبط سياسة `"prefetch"` افتراضية في الملف `aether_app_config.json` أو
لكل رابط واستدعاء `navigate()`:

| الاستراتيجية | الأسماء البديلة المقبولة | السلوك |
| :--- | :--- | :--- |
| **`"hover"`** *(افتراضي)* | `"intent"` | يجلب مسبقاً عند تحويم المؤشر أو تركيز لوحة المفاتيح أو بداية اللمس. |
| **`"viewport"`** | `"eager"`، و`"render"`، و`true`، و`prefetch` المجرّدة | يجلب مسبقاً فور دخول الرابط في منفذ العرض (وفوراً إذا كان مرئياً عند الرسم الأول). |
| **`"none"`** | `false` | يعطّل الجلب المسبق؛ استخدم دائماً `"none"` في مسارات تعديل الحالة أو تسجيل الخروج (`/logout` و`/account/delete`). |

## الخطوات التالية

*   أدِر ذاكرات التخزين المؤقت للشاشات والكيانات في
    [الحالة والتخزين والنماذج](state).
*   اضبط التخزين المؤقت لـ HTTP/2 ETag وترويسات CDN في
    [إعداد الخادم](server)
    و[النشر على شبكات CDN والاستضافة الثابتة](production).
