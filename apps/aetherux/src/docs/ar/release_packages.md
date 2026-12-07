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
title: "بناء حزم الإصدار الأصلية"
sidebar_title: "بناء حزم الإصدار الأصلية"
description: "ترجم ووقّع وانشر حزم تطبيقات Android المستقلة، وأرشيفات iOS App Store، وتوزيعات الويب، وحزم Flutter من مشروع Aether."
layout: "default"
---

بعد إنشاء هيكل تطبيقك ومعاينته (راجع
[إنشاء تطبيق ومعاينته](multiplatform_apps))، يترجم الأمر `aether build`
المسارات إلى حمولات Protocol Buffer، ويجهّز أصول `bundle.bin` للعمل دون
اتصال ورموز التصميم، ويتحقق من `client_versions.json`، ويولّد ارتباطات
`NativeViewsRegistry` لكل منصة مستهدفة.

## إصدارات النشر حسب المنصة

=== "Android"

ابنِ ووقّع بيئة التشغيل المستقلة لـ Jetpack Compose (تُركّب الفئة
`MainActivity` مكوّن `AetherHost` بملء الشاشة فوق الأصول المضمّنة مسبقاً
للعمل دون اتصال وتغلق ساحات الذاكرة في `onDestroy()`):

1.  جمّع إصدار تصحيح (debug) وشغّله على جهاز متصل أو محاكي بمستوى
    API 26+:

    ```bash
    aether build --platform=android
    cd android && ./gradlew :app:installDebug
    adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
    ```

    يمكنك أيضاً فتح المجلد `android/` في Android Studio والنقر على
    **Run** (أو تشغيل `make build-android` و`make run-android` في نسخة
    المستودع المصدرية).

2.  اضبط القيم `namespace` و`applicationId` و`versionCode`
    و`versionName` في الملف `android/app/build.gradle.kts`، ثم أنشئ
    مخزن مفاتيح للإصدار:

    ```bash
    keytool -genkey -v -keystore release.keystore -alias my-release-key \
      -keyalg RSA -keysize 2048 -validity 10000
    ```

3.  وجّه `signingConfigs.create("release")` في الملف
    `android/app/build.gradle.kts` إلى `release.keystore` مع تفعيل
    `isMinifyEnabled = true`، وترجم تخطيطات الإنتاج، ثم جمّع حزمة تطبيق
    Android الموقّعة (`.aab`):

    ```bash
    aether build --mode=production --platform=android
    cd android && ./gradlew :app:bundleRelease
    ```

    بالنسبة إلى مضيف التطوير (`"app_kind": "dev_host"`) الموجّه إلى
    Google Play، مرّر الخيار `--distribution store` حتى تطبع الحزمة
    الإعداد `sandbox.external_routes.store.allow`.

4.  ارفع الملف
    `android/app/build/outputs/bundle/release/app-release.aab` في
    [Google Play Console](https://play.google.com/console) ضمن
    **Release** > **Production**.

=== "iOS"

ابنِ وأرشف بيئة التشغيل المستقلة لـ SwiftUI (يهيّئ `ContentView` ذاكرة
التخزين المؤقت `LayoutCache` المعتمدة على SQLite، ويحمّل تخطيطات العمل
دون اتصال من `Bundle.main`، ويركّب `AetherHost`):

1.  ترجم التخطيطات وشغّلها على محاكي iOS:

    ```bash
    aether build --platform=ios
    xcrun simctl boot "iPhone 16 Pro"
    xcodebuild -scheme AetherApp \
      -destination "platform=iOS Simulator,name=iPhone 16 Pro"
    ```

    يمكنك أيضاً تشغيل `open ios` والضغط على `Cmd+R` في Xcode (أو تشغيل
    `make build-ios` و`make run-ios` في نسخة المستودع المصدرية).

2.  سجّل معرّف تطبيق (App ID) في
    [Apple Developer](https://developer.apple.com) ضمن
    **Certificates, Identifiers and Profiles**، واضبط
    `CFBundleIdentifier` في الملف `ios/Info.plist`.

3.  افتح المجلد `ios/` في Xcode، وحدّد الهدف **AetherApp**، وافتح
    **Signing and Capabilities**، ثم فعّل
    **Automatically manage signing** واختر فريقك.

4.  ترجم حزمة تخطيطات الإنتاج:

    ```bash
    aether build --mode=production --platform=ios
    ```

    بالنسبة إلى مضيف التطوير (`"app_kind": "dev_host"`) الموجّه إلى
    TestFlight أو App Store، مرّر الخيار `--distribution store`.

5.  في Xcode، اختر **Any iOS Device (arm64)**، ثم اختر **Product** >
    **Archive**، وانقر على **Distribute App** > **App Store Connect** >
    **Upload**، وأرسل التطبيق في
    [App Store Connect](https://appstoreconnect.apple.com).

=== "الويب"

ابنِ توزيعة ويب مستقلة مُصيّرة على الخادم أو ثابتة:

1.  ترجم حزمة الويب الخاصة بالإنتاج:

    ```bash
    aether build --mode=production --platform=web
    ```

    يكتب محزّم الحزم ملفات HTML المُصيّرة مسبقاً، وأوراق الأنماط المجزأة
    حسب المحتوى، ووقت تشغيل Direct-DOM المصغّر (أقل من `8 kB` مضغوطاً
    بـ gzip للصفحات التصريحية، وأقل من `40 kB` لتطبيقات الصفحة الواحدة
    الكاملة) ضمن
    `dist/_aether/`، ويركّب الشاشة الجذرية داخل
    `<div id="aether-root">`.

2.  ارفع المجلد `dist/` إلى حاوية تخزين ثابتة أو شبكة CDN، أو قدّمه
    ديناميكياً: راجع
    [النشر على شبكات CDN والاستضافة الثابتة](production)
    و[إعداد الخادم](server).

=== "Flutter"

ابنِ وحزّم بيئة التشغيل المستقلة الاختيارية لـ Flutter (تحمّل
`AppScreen` حزم العمل دون اتصال من `assets/aether/` عبر
`AppBundle.load()` وتشترك في تحديثات SSE):

1.  تحقّق من حزمة تطوير Flutter SDK (`3.24+`) وجهّز المشروع:

    ```bash
    aether doctor --platform=flutter
    aether build --platform=flutter
    cd flutter && flutter run
    ```

2.  ترجم تخطيطات الإنتاج وابنِ مخرجات الإصدار:

    ```bash
    aether build --mode=production --platform=flutter
    cd flutter && flutter build appbundle   # or flutter build ipa / web
    ```

## تقليل حجم الحزمة الثنائية وفحوصات المتجر

*   **إزالة محرك JS (`"scripting": "disabled"`)**: تُترجم الشاشات
    التصريحية إلى أشجار CEL مجرّدة (AST) وأوامر ذات أنواع ثابتة؛ ويؤدي
    تعطيل البرمجة النصية إلى ربط النواة الأصلية الخفيفة (`~380 KB`
    مقابل `~1.9 MB` بعد الضغط). راجع
    [فروق الصيغ والوضع الخفيف](compatibility).
*   **سياسة التوزيع عبر المتاجر (`--distribution store`)**: تفرض الإعداد
    `sandbox.external_routes.store.allow`، وترفض أحرف البدل `"*"`،
    وترفض الحزم المبنية مسبقاً القديمة (من `AE6001` إلى `AE6005`).
*   **الفحص المسبق لسلسلة الأدوات**: شغّل `aether doctor` في بيئة CI قبل
    التحزيم الأصلي للتحقق من إصدارات JDK 17 أو Android SDK أو Xcode أو
    Flutter.

## الخطوات التالية

*   [النشر على شبكات CDN والاستضافة الثابتة](production): انشر تحديثات
    `.pb` عبر الهواء وحزم الويب الثابتة دون شحن حزمة ثنائية جديدة إلى
    المتجر.
*   [إعداد الخادم](server): فعّل قنوات SSE المباشرة، أو إجراءات الخادم،
    أو واجهة C-ABI FFI المدمجة داخل العملية.
*   [الإشعارات الفورية](notifications): اربط بيانات اعتماد FCM وAPNs
    وWeb Push لإصدارات الإنتاج.
