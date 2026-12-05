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
title: "واجهات برمجة تطبيقات الجهاز"
sidebar_title: "واجهات برمجة تطبيقات الجهاز"
description: "واجهات برمجة تطبيقات مدمجة متعددة المنصات للاهتزاز اللمسي، والحافظة، ولوحات المشاركة في النظام، والكاميرا ومسح رموز QR، ومربعات الحوار الأصلية، والروابط الخارجية."
layout: "default"
---

يغلّف Aether إمكانات الجهاز الشائعة—الاهتزاز اللمسي (haptics)، والحافظة،
ولوحات المشاركة في النظام، والكاميرا ومسح رموز QR، ومربعات حوار التأكيد
الأصلية، وروابط المتصفح الخارجية—في صورة أوامر محددة الأنواع عبر Android
وiOS والويب وFlutter دون الحاجة إلى كتابة تعليمات جسر مخصّصة. وتُخفَّض
الكائنات العامة المباشرة للمتصفح (`navigator.clipboard` و`window.alert`)
تلقائياً أو تُصدر تحذيرات (`AE1028` و`AE1035`)؛ بينما تُصدر خيارات
الأوامر غير المعروفة الرمز `AE2105`.

## خريطة واجهات برمجة تطبيقات الجهاز عبر الصيغ

| الإمكانية | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **الاهتزاز اللمسي** (`light`، `medium`، `heavy`، `selection`، `success`، `warning`، `error`) | `LocalHapticFeedback.current.performHapticFeedback(...)` | `haptic(.medium)` | `Aether.haptics("medium")` | `HapticFeedback.mediumImpact()` |
| **الكتابة في الحافظة** | `LocalClipboardManager.current.setText(AnnotatedString(...))` | `Aether.copyToClipboard("...")` | `Aether.clipboard.writeText("...")` | `Clipboard.setData(ClipboardData(text: '...'))` |
| **القراءة من الحافظة** | `Aether.clipboard.readText(onResult = { ... })` | `Aether.clipboard.readText { ... }` | `await Aether.clipboard.readText()` | `await Clipboard.getData(Clipboard.kTextPlain)` |
| **لوحة المشاركة في النظام** | `share(title = "...", url = "...")` | `ShareLink("...", item: URL(...)!)` | `Aether.share({ title, url })` | `Share.share('...', subject: '...')` |
| **منتقي الصور** | `Aether.camera.pickImage(onSuccess = { ... })` | `Aether.camera.pickImage(["targetStateKey": ...])` | `Aether.camera.pickImage({ targetStateKey })` | `Aether.camera.pickImage({'targetStateKey': ...})` |
| **مربع حوار التأكيد في النظام** | `confirm(message, title, onConfirm = { ... })` | `.confirmationDialog(..., isPresented: $show)` | `Aether.dialog.confirm(msg, { title, onConfirm })` | `showDialog(context: ..., builder: ...)` |
| **رابط متصفح خارجي** | `LocalUriHandler.current.openUri("https://...")` | `Link("...", destination: URL(...)!)` | `<Link href="https://..." target="_blank">` | `Link(uri: ..., target: LinkTarget.blank, ...)` |

يمكن للمسارات غير الموثوقة تشغيل استجابات غير حساسة ومحددة المعدل (مثل
الاهتزاز اللمسي أو روابط المتصفح الخارجية)، لكن لا يمكنها قراءة الحافظة
أو الوصول إلى الكاميرا دون تفاعل من المستخدم.

## الكاميرا ومسح رموز QR

يمكنك تشغيل مسح لمرة واحدة لرمز QR عبر النظام أو تضمين محدد منظر مباشر
`CameraView` باستخدام `Aether.camera` أو واجهة الماسح القياسية لكل منصة
(`GmsBarcodeScanning` على Android، و`CodeScannerView` أو
`DataScannerViewController` من VisionKit على iOS، و`MobileScanner` على
Flutter، و`Aether.camera.scanQrCode()` في JSX):

<!-- snippet: skip -->

```tsx
<Button
  onClick={() =>
    Aether.camera
      .scanQrCode()
      .then((code) => setScannedCode(code))
      .catch((e) => {
        if (e?.message !== "Cancelled") setScanError(e.message);
      })
  }
>
  Scan QR code
</Button>
```

| المنصة | المسح لمرة واحدة | محدد المنظر المباشر (`onBarcodeScanned`) |
| :--- | :--- | :--- |
| **Android** | ماسح الرموز من Google (حجم APK شبه صفري؛ مع الرجوع التلقائي إلى CameraX) | CameraX + ML Kit (يُربط تلقائياً عندما يستخدم المسار `onBarcodeScanned`) |
| **iOS** | `DataScannerViewController` من VisionKit (مع الرجوع التلقائي إلى `AVFoundation`) | `AVFoundation` (يلزم إضافة `NSCameraUsageDescription` في الملف `Info.plist`) |
| **الويب** | نافذة المتصفح المنبثقة `BarcodeDetector` | بث `BarcodeDetector` |
| **Flutter** | لوحة `mobile_scanner` بملء الشاشة | عنصر `mobile_scanner` مضمّن |

لا يؤدي إغلاق الماسح إلى أي إجراء (no-op)؛ أما رفض الإذن أو عدم توفر
العتاد فيشغّل معالج الأخطاء مع الرمز `PermissionDenied` أو
`CameraUnavailable`.

### إعداد الماسح على Android وSafari

*   **نظام Android بدون خدمات Google Play**: اضبط الخيار
    `"android": { "scanner": { "viewfinder": true, "bundled_decoder": true } }`
    في الملف `aether_app_config.json` لتضمين نموذج الباركود المستقل من
    ML Kit (`~2.4 MB` لكل معمارية ABI) بدلاً من جلبه عبر خدمات Google
    Play (`~200 kB` عند عدم التضمين).
*   **البديل في متصفحي Safari وFirefox (`jsQR`)**: تُبلّغ المتصفحات التي
    لا تدعم `BarcodeDetector` عن الخطأ `CameraUnavailable` ما لم تستضف
    الملف `jsQR.js` ذاتياً على مصدرك وتضبط الخيار
    `"web": { "head": { "qr_decoder": "/vendor/jsQR.js" } }` في الملف
    `aether_app_config.json`. ويتخطى متصفحا Chrome وEdge وعملاء الهواتف
    هذا النص البرمجي.

## الخطوات التالية

*   أدِر تسجيل الدخول وبيانات الاعتماد في [المصادقة](auth).
*   سجّل رموز الإشعارات الفورية ووجّه النقرات في
    [الإشعارات الفورية](notifications).
*   أتِح واجهات برمجة التطبيقات المخصّصة للمنصة في
    [دوال المضيف](host_functions).
