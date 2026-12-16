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
title: "نظرة عامة على Aether"
sidebar_title: "نظرة عامة على Aether"
description: "تحقّق من واجهات المستخدم المولّدة بالذكاء الاصطناعي وأصلحها وضمّنها بأمان في Jetpack Compose وSwiftUI والويب وFlutter وReact Native، سواء دون اتصال أو مباشرةً وقت الطلب."
layout: "default"
---

**تحقّق من واجهة المستخدم المولّدة بالذكاء الاصطناعي وأصلحها وضمّنها
بصورة أصلية.**

يُصرّف Aether كلاً من Jetpack Compose وSwiftUI وReact (JSX) وFlutter
وA2UI بلغة Rust الخالصة لتوفير حلقة تحقق تقل مدتها عن 100 ms. استخدمه
دون واجهة رسومية لعرض واجهة المستخدم المولّدة بالذكاء الاصطناعي وتدقيق
إمكانية الوصول ومطابقتها على مستوى البكسل—سواء مسبقًا في بيئة التطوير
المتكاملة (IDE) أو مباشرةً وقت الطلب—أو ضمّن واجهة مستخدم حية يولّدها
الخادم داخل بيئة معزولة قائمة على الصلاحيات للمحتوى غير الموثوق، وذلك
باستخدام عناصر تحكم أصلية حقيقية على Android وiOS والويب وFlutter
وReact Native.

![تدرّج متحرك لبطاقة شحن مركبة كهربائية بـ Jetpack Compose بدءًا من مسودة أولية للوكيل (تطابق بكسل دقيق بنسبة 64.3%)، مرورًا بالضبط الآلي عبر aether_fix وaether_fit دون استهلاك أي رموز من النموذج (تطابق دقيق بنسبة 88.3%، وضبط بنسبة 93.5%)، وصولاً إلى واجهة المستخدم النهائية المتحقَّق منها (تطابق محاذى بنسبة 99.0%)](/images/docs/hero_mcp_fit.gif)

## ما يمكنك إنجازه باستخدام Aether

*   **[التحقق من واجهة المستخدم المولّدة بالذكاء الاصطناعي](mcp)**
    *(لا يتطلب وقت تشغيل Aether)*: اربط `npx -y @aetherux/mcp`—أو شغّل
    Aether مباشرةً على خادمك—لتصريف مكونات Compose أو SwiftUI أو React
    أو Flutter وعرضها وتدقيق إمكانية الوصول (تباين WCAG AA، وأهداف
    اللمس بحجم `48x48 dp`، وتسميات قارئ الشاشة، وتكبير النص بمقدار
    `2x`، ودعم RTL) ومطابقتها على مستوى البكسل دون استهلاك أي رموز من
    النموذج في الإصلاحات الآلية.
*   **[تضمين واجهة مستخدم مولّدة بالذكاء الاصطناعي](quickstart)**
    *(`2.4 to 3.3 MB` على الجوال، وأقل من `8 kB` على الويب)*: صرّف واجهة
    المستخدم المولّدة عبر نماذج اللغة الكبيرة وقت الطلب **بأي تنسيق
    تأليف**—Compose أو SwiftUI أو JSX أو Flutter أو [A2UI](a2ui)—إلى
    حمولات `.pb` مقتصرة على البيانات (`no WebView, no eval`) ومعزولة
    داخل بيئة صلاحيات للمحتوى غير الموثوق في تطبيقك على Android أو iOS
    أو الويب أو Flutter أو React Native.
*   **[إنشاء تطبيق ومعاينته](multiplatform_apps)**: أنشئ الشاشات مرة
    واحدة بصيغة Compose أو SwiftUI أو JSX أو Flutter (`aether init`)،
    وعاينها عبر المنصات في Aether Studio وعلى هاتفك، وأصدر نسخًا أصلية
    تتضمن حزم العمل دون اتصال والتجارب والتحديثات المباشرة عبر SSE.

## المنصات المدعومة

يعرض Aether الواجهات باستخدام عناصر التحكم الأصلية لكل منصة بدلاً من
`WebView` أو لوحة رسم مخصصة. تتطلب كل منصة مستهدفة الحد الأدنى التالي
من إصدارات حزم تطوير البرمجيات (SDK):

| المنصة | عارض الواجهة الأصلي | الحد الأدنى للإصدار |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0 (API 26)، وCompose 1.5 |
| **iOS** | SwiftUI | iOS 18.0 |
| **الويب** | HTML الدلالي وJavaScript المباشر لـ DOM | Chrome 90، وSafari 14، وFirefox 88، وEdge 90 |
| **Flutter** | ودجات Flutter عبر Rust FFI | Flutter 3.32، وDart 3.8 |
| **React Native** | مضيفا Compose على Android وSwiftUI على iOS | React Native 0.76 (New Architecture) |

## الدروس التفاعلية

افتح مجموعة الدروس التفاعلية المباشرة لاستعراض شاشات قابلة للتشغيل تغطي
التخطيط والحالة والنماذج والسمات والتدويل بالصيغة التي تفضّلها:

*   [دروس Compose التفاعلية](/compose/00_overview_hub)
*   [دروس SwiftUI التفاعلية](/swiftui/00_overview_hub)
*   [دروس JSX التفاعلية](/jsx/00_overview_hub)
*   [دروس Flutter التفاعلية](/flutter/00_overview_hub)

## الخطوات التالية

*   قارن Aether ببيئات `WebView` المعزولة وحلقات MCP المعتمدة على
    المحاكي وواجهات JSON الخادمية (SDUI) وأطر العمل متعددة المنصات، واطّلع
    على اختبارات الأداء المعيارية الكاملة في [لماذا Aether](why).
*   راجع تراكيب اللغات المدعومة وإصدارات الجوال الخفيفة في
    [فروق الصيغ والوضع الخفيف](compatibility).
