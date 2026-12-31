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
title: "بنية النظام"
sidebar_title: "بنية النظام"
description: "كيف يصرّف Aether صيغ Compose وSwiftUI وJSX وFlutter وMarkdown وA2UI بلغة Rust الخالصة إلى تخطيطات Protocol Buffer وأشجار CEL ASTs وعروض أصلية معزولة."
layout: "default"
---

يصرّف Aether ملفات المصدر التصريحية لواجهة المستخدم بلغة Rust الخالصة
(`5 to 38 ms` للتصريف الدافئ) إلى تخطيطات Protocol Buffer مدمجة (`.pb`)
وكود HTML مُصيَّر مسبقاً تعرضه بيئات تشغيل Android وiOS والويب وFlutter
كعروض أصلية—دون شحن WebView أو الحاجة إلى آلة JavaScript افتراضية للشاشات
التصريحية.

## مصرّفات Rust داخل العملية

تُصرَّف كل صيغة تأليف مباشرة داخل سلسلة أدوات Rust دون أي خدمات خلفية
(daemons) لحزم SDK خارجية:

*   **Compose (`compilers/compose`)**: يصرّف شاشات `@Composable` المكتوبة
    في ملفات `.kt` دون آلة JVM أو خدمة Gradle الخلفية.
*   **SwiftUI (`compilers/swiftui`)**: يصرّف هياكل `View` في ملفات
    `.swift` دون الحاجة إلى Xcode أو `swiftc`.
*   **JSX (`compilers/jsx`)**: يصرّف مسارات `.tsx` / `.jsx` عبر OXC دون
    الحاجة إلى Node.js أو Webpack.
*   **Flutter (`compilers/flutter`)**: يصرّف فئات `StatelessWidget`
    و`StatefulWidget` في ملفات `.dart` دون آلة Dart الافتراضية.
*   **Markdown وA2UI (`compilers/md`، `compilers/a2ui`)**: يصرّف نقاط
    تركيب الوثائق `.md` وتدفقات الوكلاء المباشرة `.a2ui` / `.a2ui.json` /
    `.a2ui.jsonl` إلى التمثيل الوسيط `.pb` نفسه.

## خط أنابيب التصريف والتشغيل

```mermaid
flowchart TD
    subgraph Authoring["1. المصدر التصريحي"]
        UI["مسارات واجهة المستخدم (.kt, .swift, .tsx, .dart)"]
        MD["الوثائق وتدفقات الوكلاء (.md, .a2ui)"]
        NV["العروض الأصلية (src/native_views/)"]
    end

    subgraph Toolchain["2. سلسلة الأدوات المبنية بلغة Rust الخالصة"]
        Transcoder["المصرّفات داخل العملية + محوّل الرموز التصميمية"]
        Scaffolder["السجل وأداة توليد كود المضيف"]
    end

    subgraph IR["3. التمثيل الوسيط المحمول للتخطيط (IR)"]
        PB["Protocol Buffers (.pb) + أشجار CEL ASTs + SSR HTML"]
        TOK["رموز تصميم المنصات وCSS المحدود النطاق"]
    end

    subgraph Runtimes["4. بيئات تشغيل العملاء الأصلية"]
        AND["Android (Compose)"]
        IOS["iOS (SwiftUI)"]
        WEB["الويب (HTML + DOM)"]
        FLT["Flutter (FFI)"]
    end

    subgraph Persistence["5. التخزين المؤقت المحلي والحالة الدائمة"]
        SQL["SQLite (Android, iOS, Flutter)"]
        DOM_DB["localStorage + Cache Storage (الويب)"]
    end

    UI & MD --> Transcoder
    NV --> Scaffolder
    Transcoder --> PB & TOK
    Scaffolder --> PB
    PB & TOK --> AND & IOS & WEB & FLT
    AND & IOS & FLT <--> SQL
    WEB <--> DOM_DB
```

## التنسيق الأصلي لكل منصة

تُصرَّف خصائص الأنماط و[رموز تصميم W3C](theming) مسبقاً قبل وقت التشغيل
إلى عناصر التنسيق الأساسية الأصلية لكل منصة:

*   **Android**: سلاسل `Modifier` في Jetpack Compose ورموز `MaterialTheme`
    دون أي تحليل لملفات CSS وقت التشغيل.
*   **iOS**: معدِّلات عرض SwiftUI وأصول ألوان `Color` الديناميكية للوضعين
    الفاتح والداكن.
*   **الويب**: فئات CSS محدودة النطاق وخصائص مخصصة (`var(--...)`) يُفعّلها
    وقت تشغيل Direct-DOM المضغوط بـ gzip بحجم `9.6 KB`.
*   **Flutter**: قيود الصناديق `RenderFlexLayout` وكائنات `ThemeData` /
    `TextStyle`.

## تقييم التعبيرات والعزل الأمني

يفصل Aether التفاعلية التصريحية لواجهة المستخدم عن تنفيذ الكود العشوائي:

*   **أشجار CEL ASTs والأوامر التصريحية**: تُصرَّف الارتباطات والشروط
    والتنسيق وتعديلات الحالة إلى أشجار صياغة مجردة للغة التعبيرات المشتركة
    (`google.api.expr.v1alpha1.Expr`) ورسائل `Command` محددة النوع داخل
    حمولة `.pb`، ويجري تقييمها مباشرة على الخيط الرئيسي دون محرك
    JavaScript.
*   **محرك Boa الاختياري مقابل الوضع الخفيف**: عند ضبط
    `"scripting": "enabled"`، تعمل الدوال الإغلاقية الحتمية (imperative
    closures) داخل محرك Boa مقيّد الذاكرة في حزمة Rust الأساسية دون أي
    وصول إلى نظام التشغيل أو نظام الملفات. أما ضبط
    `"scripting": "disabled"` فيربط النواة الأصلية الخفيفة (`~380 KB`
    مقابل `~1.9 MB` بعد الضغط) ويرفض النصوص البرمجية الحتمية وقت التصريف
    (`AE1087`).
*   **المسارات الموثوقة مقابل غير الموثوقة**: يحدّد
    `sandbox.trusted_routes` في `aether_app_config.json` مسارات الطرف
    الأول التي تعمل في سياق المضيف. أما المسارات غير الموثوقة فتعمل داخل
    عنصر `<iframe>` بمصدر `null` (`sandbox="allow-scripts"`) على الويب،
    وتُقيّد مشغّلات الأحداث بحد أقصى يبلغ 8 أوامر تصريحية (`AE1040`). تعمل
    نصوصها البرمجية هناك داخل Worker؛ وإذا لم يسمح المتصفح أو سياسة الصفحة
    بذلك فإنها تعمل داخل الإطار نفسه، وهو ما يوفّر حماية أقل للصفحة. اضبط
    `"sandbox": { "require_isolated": true }` كي لا تعمل إطلاقاً في هذه الحالة.
*   **حصر جذر المصدر**: يجب أن تبقى عمليات الاستيراد النسبية (`./Card`،
    `../data.json`) داخل المجلد `src/`؛ ويفشل اجتياز المسارات خارج جذر
    المصدر وقت التصريف (`AE1061`).

### عزل المصادر المتعددة (`sandbox.external_routes`)

يتحكم الإعداد `sandbox.external_routes` فيما إذا كان التطبيق يفتح مسارات
من مصادر خارجية داخل التطبيق، ويُطبَّق ذلك بصرامة من الإعداد المدمج في
حزمة العميل (ولا يمكن لخادم بعيد تجاوزه أبداً):

*   **التطبيقات القياسية (`"allow": []` افتراضياً)**: تُفتح عناوين URL
    الخارجية غير المدرجة في متصفح النظام. أما المصادر المدرجة صراحةً في
    `allow` فتُفتح داخل التطبيق بمستوى ثقة `"trust": "untrusted"`.
*   **تطبيقات الاستضافة للمطورين (`"app_kind": "dev_host"`،
    `"trust": "per_origin"`)**: تعزل تطبيقات المعاينة المرافقة (مثل
    AetherUX) كل مصدر في جلسته الخاصة مع فصل الحالة وSQLite/`localStorage`
    وملفات تعريف الارتباط وبيانات الاعتماد وقنوات الشبكة—دون مشاركة مسارات
    المضيف أو قناة gRPC أو المصادقة أبداً (لا يمكن لتطبيقات `dev_host`
    التصريح عن `auth`). تطلب المصادر الجديدة إذن المستخدم في المرة الأولى
    حتى عند فتحها من رمز QR، وترتبط برمز `X-Aether-Token` الخاص بكل مشروع
    في خادم التطوير (`?_aether_token=`)، وتطلب الإذن قبل قراءة الكاميرا أو
    الحافظة أو الموقع الجغرافي.
*   **رموز البدل مقابل إصدارات المتاجر**: يجب أن تستجيب المصادر المطابقة
    عبر `"*"` أو `"local_network"` (عنوان الاسترجاع loopback، وشبكة LAN
    وفق RFC1918، وشبكات VPN ضمن `100.64.0.0/10`، وعناوين link-local،
    وعناوين IPv6 ULA، والنطاق `.local`) أو رموز البدل للمضيف كخادم
    `aether dev`. لإصدارات متاجر التطبيقات، صرِّح عن
    `external_routes.store.allow` وابنِ الحزمة عبر
    `aether build --distribution store`؛ ترفض إصدارات المتاجر رموز البدل
    `"*"` ولا تتراجع أبداً إلى الحزم المبنية مسبقاً (`AE6001`-`AE6005`).

### تعزيز `fetch` في النصوص البرمجية وHTTP الاسترجاعي (`sandbox.allow_loopback_http`)

تدعم دالة `fetch(url, options)` في النصوص البرمجية الخيارات `signal`
(`AbortController` / `AbortSignal` بما في ذلك `AbortSignal.abort()` و
`AbortSignal.timeout(ms)`)، و`timeoutMs` (بحد أقصى `300000` مللي ثانية)،
و`maxBytes` (بحد أقصى `262144` بايت لنصوص الاستجابة؛ تُرفض الاستجابات الأكبر
بخطأ بدلاً من اقتطاعها)، و`cache` (`"default"` أو `"no-store"` أو `"no-cache"`).
وتوفر `headers` الدالتين `.get(name)` و`.has(name)` دون حساسية لحالة الأحرف مع
إزالة `set-cookie` و`set-cookie2`. كما تُلغى الطلبات الجارية تلقائياً عند إنهاء
الشاشة المالكة أو بيئة العزل.

في العملاء الأصليين، يتطلب `fetch` استخدام `https://` في إصدارات النشر (يمكن
للمسارات الموثوقة غير التابعة لضيف MCP App الاتصال بمضيفي `https://` خارجيين
دون إدراجهم في `allowed_rpc`؛ وتتطلب المسارات غير الموثوقة `allowed_rpc`، بينما
يتبع ضيوف MCP App إعداد `connectDomains`). للاتصال بخدمة محلية مرافقة في إصدار
النشر، اضبط `"sandbox": { "allow_loopback_http": true }` في
`aether_app_config.json` (القيمة الافتراضية `false`). يسمح ذلك باستخدام
`http://` حصرياً للمضيفين الاسترجاعيين المحلّلين (`127.0.0.1` و`localhost`
و`::1`) على المسارات الموثوقة غير التابعة لضيف MCP App أو جلسة خارجية؛ وتظل
عناوين الشبكة المحلية/الرابط المحلي وخفض إعادة التوجيه من `https://` إلى
`http://` محظورة.

تُقيد كتل ترويسات الاستجابة بحد أقصى `128` ترويسة و`32768` بايت UTF-8 إجمالاً
(تُرفض الكتل الأكبر بخطأ). تحافظ عمليات إعادة التوجيه على HTTPS بمجرد الدخول
إليه (تُحظر عمليات الخفض `http://` → `https://` → `http://`)، وتُزيل ترويسات
المحتوى عند التحول إلى `GET` في `301`/`302`/`303`، وتُزيل الترويسات الحساسة
(`authorization` و`proxy-authorization` و`cookie` و`x-api-key` و
`x-goog-api-key`) عبر الأصول المختلفة. ملاحظات المنصات: تستدعي مسارات الويب
الموثوقة `window.fetch` الأصلية مباشرةً، لذا استخدم `AbortController` /
`AbortSignal.timeout` القياسية وفحوصات الحجم اليدوية لتوحيد السلوك عبر المنصات
(ينطبق `timeoutMs` و`maxBytes` المخصصان على بيئات تشغيل Boa الأصلية وبيئة عزل
الويب غير الموثوقة). في Flutter، يُضبط `allowLoopbackHttp` حالياً برمجياً على
`ActionDispatcher` (لم يُمرّر بعد من `bundle.bin` عبر C FFI)، كما أن
`AbortSignal.timeout(ms)` غير مدعومة بعد لأن `TimerSet` غير مُنفّذة في Flutter.

### التخزين الآمن وترويسات `secretHeaders` المقيّدة النطاق

لمفاتيح API والرموز التي يوفّرها المستخدم (BYOK)، يوفّر `Aether.secureStorage`
مخزناً للكتابة فقط (`set` و`has` و`remove` — مع استبعاد `get()` عمداً حتى لا
تتمكن النصوص البرمجية من قراءة النص الصريح). يُسمح فقط للمسارات الموثوقة التي
ليست ضيوف MCP باستدعاء `Aether.secureStorage` أو تمرير `secretHeaders` إلى
`fetch()`.

```ts
const apiKey = 'sk-...'; // Typed in by the user, never hard-coded.
await Aether.secureStorage?.set('openai', apiKey, {
  allowedHosts: ['api.openai.com'],
});
const configured = await Aether.secureStorage?.has('openai');
const res = await fetch('https://api.openai.com/v1/models', {
  secretHeaders: [{ headerName: 'Authorization', secretKey: 'openai', prefix: 'Bearer ' }],
});
await Aether.secureStorage?.remove('openai');
```

*   **المفاتيح والقيم والمضيفون**: تطابق المفاتيح `^[A-Za-z0-9._-]{1,64}$`؛
    والقيم سلاسل ASCII قابلة للطباعة (`0x20`–`0x7E`) غير فارغة حتى `16 KiB`
    (تُرفض أحرف التحكم والبايتات غير ASCII)؛ وتقبل `allowedHosts` من `1` إلى
    `32` اسم مضيف مطابقاً تماماً (دون أحرف بدل `*` أو مخططات أو مسارات أو منافذ؛
    ويُطبّع `::1` و`[::1]` إلى `::1`). لا تُسجَّل القيم السرية أبداً ولا تُضمَّن
    في رسائل الخطأ.
*   **حقن الترويسات**: تظل `Authorization` و`Cookie` الخام محظورتين في `headers`
    التي يمررها النص البرمجي. يمكن لـ `secretHeaders` (حتى `16` إدخالاً، رموز
    RFC 9110 فريدة، و`prefix` اختياري حتى `128` بايت من أحرف ASCII القابلة
    للطباعة `0x20`–`0x7E`) حقن `Authorization` والترويسات المخصصة (مثل
    `x-api-key` و`x-goog-api-key`)، مع استمرار حظر `cookie` و`host` و`origin` و
    `referer` و`set-cookie` و`set-cookie2` و`connection` و`content-length` و
    `transfer-encoding` و`keep-alive` و`te` و`trailer` و`upgrade` و`expect` و
    `proxy-*` و`sec-*`. وتُزال أي ترويسة متعارضة يمررها النص البرمجي.
*   **النقل وإعادة التوجيه**: يتطلب الحقن تطابقاً تاماً مع `allowedHosts` الخاصة
    بالسر عبر `https://` — أو على العملاء الأصليين، عبر `http://` حصراً إلى
    loopback عند تفعيل `allow_loopback_http` على مسار مملوك للمضيف (غير جلسة).
    على الويب، يخضع `http://` الاسترجاعي (`127.0.0.1` و`localhost` و`[::1]`)
    لقواعد المحتوى المختلط والأصل في المتصفح وليس لإعداد
    `sandbox.allow_loopback_http` الأصلي. على Android وiOS وFlutter، تزيل كل
    إعادة توجيه 3xx الترويسة السرية المحقونة ما لم يطابق الهدف أيضاً
    `allowedHosts` الخاصة بالسر عبر مخطط مسموح به. على الويب، لأن المتصفحات
    تتبع عمليات إعادة التوجيه بشفافية دون إزالة الترويسات المخصصة، يفرض
    `fetch()` الخيار `redirect: 'error'` كلما كانت `secretHeaders` غير فارغة.
*   **التخزين والعزل حسب المنصة**: يستخدم iOS/macOS سلسلة المفاتيح Keychain
    (`kSecClassGenericPassword` و
    `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`، مع
    `SecureStorageRegistry.shared.backend` للخلفيات المخصصة أو الاختبارية).
    ويستخدم Android مخزن Android Keystore بتشفير AES-256-GCM مرتبطاً بخانة
    `(namespace, key)` عبر AAD ومخزناً في `SharedPreferences` خاص (مع
    `SecureStorageRegistry.backend`). يعزل كلاهما الأسرار حسب معرّف التطبيق/الحزمة
    و`sessionOrigin` بحيث لا تتمكن تطبيقات `dev_host` متعددة الأصول من الوصول إلى
    أسرار بعضها. يتطلب Flutter تثبيت `SecureStorageAdapter` (و`secureStorageNamespace`
    اختيارياً، والذي يعطّل أيضاً `http://` الاسترجاعي للأسرار عندما لا يكون
    فارغاً) على `RuntimeController` ويفشل بشكل مغلق عند عدم التهيئة. وعلى الويب
    يكون اختيارياً عبر `"web": { "plugins": { "secure_storage": true } }` (مع
    إبقاء الحزم الافتراضية دون تغيير؛ وعند حذفه يكون `Aether.secureStorage`
    `undefined` ويستدعي `fetch(..., { secretHeaders })` الدالة الأصلية
    `window.fetch` التي تتجاهل `secretHeaders` بصمت دون إطلاق خطأ أو فرض
    `redirect: 'error'`). يخزن الويب الإدخالات في `localStorage` مقسماً حسب الأصل
    لتحقيق تكافؤ الاستمرارية عبر عمليات إعادة التشغيل؛ ولا تملك المتصفحات مخزن
    أسرار مدعوماً بالعتاد دون خادم خلفي أو عبارة مرور، لذا يعتمد الويب على عزل
    الأصل نفسه وCSP و`allowedHosts` الصارمة و`redirect: 'error'` وعدم وجود
    `get()`.
*   **أدوات المضيف**: يمكن لشيفرة المضيف الأصلية نقل سر كانت تحفظه في مكان آخر
    إلى هذا المخزن عبر `migrateIfAbsent`، وتغيير الوجهات المسموح إرسال سر محفوظ
    إليها عبر `rebindAllowedHosts`، والتحقق من اسم مضيف عبر `normalizeHost`.
    توجد في `SecureStorageRegistry` (Android) و`SecureStorageRegistry.shared`
    (iOS؛ و`normalizeHost` ثابتة) و`SecureStorageHost` (Flutter)، وتطبق قواعد
    `set` ولا تتداخل معه أبداً. لا يوجد مكافئ للسكربتات، لأن السكربت القادر على
    تغيير مضيفي السر يستطيع إرساله إلى خادم من اختياره. لتغيير المضيفين من
    سكربت، استدعِ `set` مع القيمة من جديد.

### مقابض البيانات الثنائية المبهمة على نطاق الجلسة (`Aether.blobs`)

لإبقاء الحمولات الثنائية الكبيرة (التقاطات الكاميرا، ملفات PDF/الصور المختارة،
صور PNG المُولَّدة) خارج كومة Boa المضمّنة دون إضعاف
`SECURITY_SCRIPT_MAX_VALUE_BYTES` (`256 KiB`)، يخزن المضيف البيانات الثنائية
في سجل `AetherBlobRegistry` محصور بـ `StateStore` ولا يمرر للنصوص البرمجية سوى
بيانات وصفية JSON من نوع `BlobHandle` بحجم `< 500 B`
(`{ blobId, mimeType, byteLength, name? }`):

*   **النطاق والعزل**: تقتصر واجهات `Aether.blobs.*` (`stat` و`release` و`url`)
    و`Aether.device.showFilePicker({ returnHandles: true })` و
    `Aether.share({ blobId })` وخيارات blob في `fetch()` على المسارات الموثوقة
    التي ليست ضيفاً لـ MCP App. يرتبط كل معرّف مبهم `blob_<uuid>` بـ `StateStore`
    المالك وبالمجموعة `(isTrusted, isMcpGuest, sessionOrigin)` (و
    `window.location.origin` على الويب). في حزم SDK الأصلية تبقى الكائنات حتى
    `512 KiB` في الذاكرة، وتُكتب الأكبر منها إلى ملفات مؤقتة خاصة تُحذف عند
    `release()` وعند التفكيك (`StateStore.close()` على Android، و
    `RouteTrustRegistry.shared.unregister(_:)` على iOS/macOS، و
    `ActionDispatcher.dispose()` على Flutter، و`pagehide` / `dispose()` على
    الويب).
*   **الحدود والتعقيم**: الميزانية الافتراضية لكل مخزن هي `128 MiB` (قابلة للضبط
    عبر `setMaxStoreBytes`) و`512` كائناً. يُطبَّع `mimeType` إلى أحرف صغيرة
    بصيغة `type/subtype` (افتراضياً `application/octet-stream`، بحد أقصى `256`
    بايت)، ويزيل `name` فواصل المسارات وعلامات الاقتباس و`..` وأحرف التحكم (بحد
    أقصى `255` بايت).
*   **منتجو ومستهلكو `fetch()`**: مرّر `responseType: 'blob'` (محدود بـ
    `maxBytes`، افتراضياً `32 MiB`، دون تجاوز الميزانية المتبقية للمخزن) لبث
    الاستجابة مباشرة إلى السجل واستلام `{ ok, status, headers, blob }`. لأجسام
    الطلبات (غير المسموح بها في `GET`/`HEAD` والمتنافية فيما بينها)، مرّر
    `bodyBlobId` (ثنائي خام)، أو `bodyMultipart` (حتى `64` جزءاً نصياً/ثنائياً)،
    أو `bodyBlobSubstitutions` مع قالب نصي غير فارغ في `body` (حتى `16` مفتاح
    ASCII قابل للطباعة بطول `1..128` بايت، بترميز `'base64'` أو `'utf8'`
    (علماً بأن `'utf8'` يدرج البايتات الخام كما هي دون تحقق من UTF-8 أو تهريب
    JSON)، مع استبدال أحادي المرور بأولوية المفتاح الأطول وبحد أقصى `64` موضعاً
    وحجم موسّع `128 MiB`). تسقط حزم SDK الأصلية أجسام blob عند التحويل
    `301`/`302`/`303` إلى `GET` وتفشل بخطأ `SecurityError` في عمليات إعادة
    التوجيه عبر الأصول `307`/`308`؛ بينما يفرض الويب `redirect: 'error'` عند
    وجود جسم طلب blob. وتبقى `Aether.share` خاضعة لحد `50 MiB`
    (`shareMaxBytesTrusted`)، وهو أصغر من ميزانية مخزن blob البالغة `128 MiB`.
*   **العرض ودوال المضيف**: يعيد `Aether.blobs.url(blobId)` الرابط
    `aether-blob://<blobId>` على المنصات الأصلية ورابط كائن `blob:` مؤجلاً على
    الويب (يقبله `<Image>` فقط لأنواع الصور النقطية الآمنة
    `png`/`jpeg`/`gif`/`webp`/`avif` مع استبعاد SVG وتجاوز ذاكرة التخزين
    المؤقت المشتركة للصور). تستدعي معالجات `Aether.host()` الأصلية دوال
    `AetherBlobRegistry` (`register` / `registerFile` / `read` / `stat` /
    `release` / `releaseAll`)؛ وعلى الويب تكون الميزة اختيارية عبر
    `"web": { "plugins": { "blobs": true } }` (مع `"device": true` لتغليف
    `showFilePicker`/`share`؛ وعند حذفه يكون `Aether.blobs` `undefined` وتبقى
    روابط `blob:` محظورة وتتجاهل `window.fetch` الأصلية خيارات blob في
    `fetch()` بصمت) وتوفر `Aether.blobs.register` و`Aether.blobs.read` لدوال
    المضيف على الويب.

### حدود تشغيل النصوص البرمجية وSSE بنقطة نهاية صريحة

تشغّل بيئات التشغيل الأصلية (Android وiOS وFlutter) نصوص الشاشة داخل بيئة عزل
Boa مضمّنة محمية بحدود في `core/src/constants.rs` حتى لا يعطّل معالج واحد
العرض أو يستنزف الذاكرة:

*   **حد وقت التنفيذ**: `50 ms` لكل استدعاء
    (`SECURITY_SCRIPT_EXECUTION_CEILING_MS`، يُفحص عند عبور حدود JS→Rust؛ ويعطّل
    مراقب `5×` مساحة الاسم المعلّقة بعد `250 ms`).
*   **تكرارات الحلقات**: `25,000` لكل استدعاء دالة في نص مسار موثوق،
    و`10,000` في مسار غير موثوق أو تطبيق MCP
    (`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`). تتشارك كل الحلقات في الاستدعاء
    الواحد هذا الحد.
*   **عمق الاستدعاء الذاتي**: `64` إطار استدعاء
    (`SECURITY_SCRIPT_MAX_RECURSION_DEPTH`).
*   **حدود التعبيرات النمطية (CEL `matches`)**: نص بحث `64 KiB`
    (`SECURITY_REGEX_MAX_HAYSTACK_BYTES`)، وآلة NFA مُجمّعة `64 KiB`
    (`SECURITY_REGEX_SIZE_LIMIT_BYTES`)، و`256` حرفاً للنمط
    (`SECURITY_REGEX_MAX_PATTERN_CHARS`).
*   **قيمة واحدة / متن `fetch`**: `256 KiB`
    (`SECURITY_SCRIPT_MAX_VALUE_BYTES`).
*   **حجم مصدر النص البرمجي**: `1 MiB` (`SECURITY_SCRIPT_MAX_SOURCE_BYTES`).
*   **`ArrayBuffer` / `TypedArray` واحد**: `16 MiB`، أو `4 MiB` في مسار غير
    موثوق أو تطبيق MCP (`SECURITY_SCRIPT_MAX_BUFFER_BYTES`).
*   **استدعاءات الإضافات لكل دفعة**: `64` (`SECURITY_MAX_PLUGIN_CALLS_PER_BATCH`).

انقل العمليات الكثيفة للمعالج أو ذات الحمولات الكبيرة (الضغط، ترميز QR،
التعبيرات النمطية على النصوص الطويلة، التحويلات الثنائية) إلى دوال مضيف خفيفة
بدلاً من النصوص البرمجية المضمّنة.

لأحداث Server-Sent Events من جهات خارجية أو ذات الاستخدام الواحد (مثل بثوث تقدم
المهام أو خدمة محلية مرافقة)، تقبل `Aether.subscribe` معامل `endpoint` صريحاً
مع `channels` فارغة أو محذوفة: `Aether.subscribe([], { endpoint, onEvent })` أو
`Aether.subscribe(null, { endpoint, onEvent })` أو
`Aether.subscribe({ endpoint, onEvent, reconnect: false })`. عندما تكون
`channels` فارغة و`endpoint` غير فارغ، يتصل العملاء بـ `endpoint` حرفياً (دون
إضافة `?channels=` أو `platform` أو `route`)، ويمررون جميع أحداث SSE المسماة
(`{ event, data }` بما في ذلك النصوص غير JSON) إلى `onEvent` دون تعديل
`StateStore` ضمنياً، ويطبقون قواعد `https://` و`sandbox.allow_loopback_http`
و`allowed_rpc` وحظر خفض إعادة التوجيه نفسها المطبقة على `fetch`. ينطبق
`sandbox.allow_loopback_http` على العملاء الأصليين؛ أما على الويب فتفرض
المتصفحات قواعد المحتوى المختلط وCORS الخاصة بها (تستخدم مسارات الويب غير
الموثوقة `credentials: 'omit'` و`redirect: 'error'` و`allowed_rpc`، بينما
تستخدم `fetch` في مسارات الويب الموثوقة `redirect: 'follow'`). مرّر
`reconnect: false` (الافتراضي `true`) للتوقف بنظافة عند نهاية البث أو الخطأ دون
إعادة الاتصال واستدعاء `onClose` الاختيارية.

## البدء البارد دون اتصال والبث المباشر

1.  **البدء البارد دون اتصال**: تشحن التطبيقات الأصلية الملف `bundle.bin`
    ضمن أصول التطبيق بحيث تُعرض الشاشة الأولى فوراً عند التشغيل قبل
    استجابة الشبكة.
2.  **التخزين الدائم المحلي**: تحفظ بيئات التشغيل مسارات `.pb` المخزّنة
    مؤقتاً ومفاتيح `storage.*` في SQLite (على Android وiOS وFlutter) أو في
    `localStorage` وCache Storage (على الويب).
3.  **البث التزايدي عبر SSE**: يشترك العملاء في قنوات Server-Sent Events
    لتطبيق تحديثات الحالة التفاضلية المباشرة، أو إعادة التحميل الفوري
    (hot reload)، أو الأشجار الفرعية المتدفقة بصيغة [A2UI](a2ui) في
    موضعها.

## الخطوات التالية

*   [فروق الصيغ والوضع الخفيف](compatibility): قارن بين تصريف الوضع
    `parity` والوضع `lean` وخفض التعبيرات إلى CEL.
*   [السمات والأنماط](theming): اضبط رموز تصميم W3C ولوحات الألوان الفاتحة
    والداكنة.
*   [الخصوصية ومعالجة البيانات](privacy): راجع نطاقات التخزين وحدود العزل
    الأمني.
