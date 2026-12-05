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
title: "إنشاء تطبيق ومعاينته"
sidebar_title: "إنشاء تطبيق ومعاينته"
description: "أنشئ هيكل تطبيق Aether مستقل بصيغة Compose أو SwiftUI أو JSX أو Flutter، وعاين التعديلات المباشرة في Aether Studio وعلى هاتفك."
layout: "default"
---

أنشئ هيكل تطبيق جديد بصيغة Compose أو SwiftUI أو JSX أو Flutter، واضبط
عناصر الهوية البصرية وإعدادات الشبكة، وعاين التعديلات المباشرة عبر
Android وiOS والويب وFlutter. للتحقق من المكونات في قاعدة كود حالية دون
وقت تشغيل Aether، راجع
[التحقق من واجهة المستخدم المولّدة بالذكاء الاصطناعي](mcp)؛ ولعرض واجهة
مستخدم معزولة للوكيل داخل تطبيق حالي، راجع
[تضمين واجهة مستخدم مولّدة بالذكاء الاصطناعي](quickstart).

## قبل البدء

ثبّت أداة سطر الأوامر Aether CLI وتحقّق من بيئتك المحلية:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
aether doctor
```

لا تتطلب مترجمات الشاشات المدمجة بلغة Rust داخل العملية أي حزم تطوير
برمجيات (SDK) للأجهزة الجوالة أثناء كتابة الكود والمعاينة عبر الويب أو
رمز QR. أما بناء الحزم الثنائية الأصلية المستقلة لاحقًا (راجع
[بناء حزم الإصدار الأصلية](release_packages)) فيتطلب Java 17 وحزمة
Android SDK لمنصة Android، أو نظام macOS وXcode لمنصة iOS، أو
Flutter 3.24+ لمنصة Flutter.

## إنشاء هيكل المشروع

أنشئ مساحة عمل مبدئية بصيغة التأليف المفضلة لديك (`compose` أو
`swiftui` أو `jsx` أو `flutter`):

```bash
aether init my-app --dialect=compose
cd my-app
```

مرّر الخيار `--platform=flutter` (أو أضف `"flutter"` إلى `"platforms"`
في الملف `aether_app_config.json`) لتفعيل هدف عميل Flutter إلى جانب
Android وiOS والويب.

ينشئ الأمر `aether init` تخطيط المشروع التالي:

```text
my-app/
├── aether_app_config.json   # App manifest, routes, and trust settings
├── AGENTS.md                # Preconfigured agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled layouts, CSS, and client bundles
```

يمكنك المزج بين الصيغ أو وضع مسارات `.a2ui` و`.a2ui.json`
و`.a2ui.jsonl` مباشرةً داخل `src/`؛ إذ يبني المترجم كل مسار إلى التمثيل
الوسيط (IR) نفسه.

## المعاينة في Aether Studio وعلى هاتفك

شغّل خادم التطوير المحلي وتدفق التحديث الفوري عبر SSE:

```bash
aether dev
```

يقدّم الأمر `aether dev` تطبيقك في ثلاثة أماكن في آنٍ واحد:

*   **Aether Studio (`http://localhost:8080/_aether`)**: معاينات جنباً
    إلى جنب لمنصات Android وiOS والويب وFlutter، ومحرر مباشر، وفاحص
    رموز التصميم، ومخطط زمني للشبكة.
*   **هاتفك (`aether dev --qr`)**: امسح رمز QR المعروض في الطرفية
    باستخدام التطبيق المصاحب **AetherUX** على Android أو iOS لمعاينة
    المسارات بصورة أصلية دون تثبيت Android Studio أو Xcode.
*   **بيئات التشغيل الأصلية**: تشترك محاكيات Android ومحاكيات iOS
    ومشغّلات Flutter المتصلة في المسار `/_aether/api/v1/subscribe` عبر
    SSE للحصول على تحديثات فورية للأشجار الفرعية مع الإقلاع دون اتصال
    من الأصول المضمّنة.

عدّل الملف `src/index.kt` (أو `index.swift` أو `index.tsx` أو
`index.dart`) واحفظه لتحديث جميع المعاينات المتصلة فورياً خلال أجزاء من
الألف من الثانية.

## ضبط الهوية البصرية وشبكة التطوير

تقرأ بيئات التشغيل المستقلة البيانات الوصفية للتطبيق وعناوين الخادم من
الملف `aether_app_config.json`:

*   **الهوية البصرية للتطبيق**: يملأ الحقل `"name"` القيمة
    `@string/app_name` في Android، و`CFBundleDisplayName` /
    `CFBundleName` في iOS، والبيانات الوصفية لـ `AppBundle` في Flutter.
    ويولّد الحقل `"app_icon"` (`src/icon.svg`) أيقونات مشغّل Android،
    ومجموعة `AppIcon.appiconset` في iOS، وأيقونات مواقع الويب
    (favicons).
*   **نقطة نهاية خادم التطوير**: اضبط `host` و`port` ضمن `"server"`.
    تعيد إصدارات التصحيح (debug) على Android كتابة العنوان `127.0.0.1`
    تلقائياً إلى عنوان الاسترجاع الخاص بالمحاكي (`10.0.2.2`)، بينما يتصل
    محاكي iOS بالعنوان `127.0.0.1:8080` مباشرةً.

## استكشاف مشكلات المعاينة وإصلاحها

*   **سجلات العملاء الموحدة**: تعيد بيئات التشغيل على الجوال والويب
    توجيه الاستثناءات غير المعالجة وأخطاء التخطيط وإخفاقات الشبكة إلى
    خادم التطوير. افحصها في علامة تبويب **Console** داخل Studio أو شغّل
    الأمر `aether logs --source android` (أو `ios` أو `flutter` أو
    `web`).
*   **اتصال محاكي Android**: تحقّق من أن الملف
    `aether_network_config.json` يشير إلى `10.0.2.2` بدلاً من
    `127.0.0.1` عند الاختبار داخل المحاكي.

## الخطوات التالية

*   [بناء حزم الإصدار الأصلية](release_packages): وقّع وانشر إصدارات
    متاجر التطبيقات بصيغة `.aab` لنظام Android، و`.ipa` لنظام iOS،
    والويب، وFlutter.
*   [المسارات والتخزين المؤقت والجلب المسبق](navigation): أضف مسارات
    متعددة الشاشات، وحزم بدء التشغيل البارد دون اتصال، والجلب المسبق
    للروابط.
*   [الإشعارات الفورية](notifications): اضبط FCM وAPNs وWeb Push مع
    توجيه المسارات عند النقر أثناء بدء التشغيل البارد.
*   [النشر على شبكات CDN والاستضافة الثابتة](production): استضف حزم
    `.pb` المحدثة عبر الهواء وحزم الويب على GCS أو S3 أو شبكة CDN.
