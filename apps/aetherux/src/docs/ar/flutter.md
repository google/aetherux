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
title: "التكامل مع Flutter"
sidebar_title: "التكامل مع Flutter"
layout: "default"
---

يوفّر Aether حزمة SDK اختيارية لعميل Flutter (`package:aether_flutter`) مدعومة
بنواة Rust المشتركة عبر `dart:ffi`، مع تجميع الأصول للعمل دون اتصال وإعادة
التحميل الفوري المباشر عبر الأحداث المرسلة من الخادم (SSE). يمكنك تضمين
`AetherHost` بوصفه سطحًا يقوده الخادم عبر الهواء أو سطح [A2UI](a2ui) داخل تطبيق
Flutter قائم، أو إنشاء هيكل هدف Flutter مستقل وإطلاقه إلى جانب Android وiOS
والويب.

> [!TIP] بالإضافة إلى استهداف Flutter كبيئة تشغيل للعميل، يمكن للفرق التي تمتلك
> قواعد كود Flutter قائمة تأليف شاشات Aether متعددة المنصات مباشرةً بلغة Dart
> (`StatelessWidget` و`StatefulWidget` باستخدام `package:flutter/material.dart`)
> عن طريق تشغيل `bin/aether init my-app --dialect=flutter` أو
> `bin/aether migrate <src> --from=flutter`. ويُترجَم كل مسار بامتداد `.dart`
> إلى حمولات واجهة المستخدم الأصلية وHTML المُعرَض من جانب الخادم (SSR) نفسها
> عبر **Android وiOS والويب وFlutter**.

## تضمين `AetherHost` في تطبيق Flutter قائم

ضمِّن `AetherHost` داخل أي شجرة عناصر (Widget tree) قائمة في Flutter لعرض
التخطيطات المترجمة أو بطاقات وكلاء A2UI المتدفقة، وشارك الحالة ودوال رد النداء
مع تطبيقك المضيف عبر `StateBridge`:

<!-- snippet: host -->

```dart
import 'dart:typed_data';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class CartHostPage extends StatefulWidget {
  const CartHostPage({super.key, required this.initialLayoutBytes});
  final Uint8List initialLayoutBytes;

  @override
  State<CartHostPage> createState() => _CartHostPageState();
}

class _CartHostPageState extends State<CartHostPage> {
  late final RuntimeController _controller;
  late final StateBridge _bridge;

  @override
  void initState() {
    super.initState();
    _controller = RuntimeController();
    _controller.loadLayoutBytes(widget.initialLayoutBytes);

    _bridge = StateBridge.fromController(_controller)
      ..setInt('cart.count', 2)
      ..registerHostFunction(
        'checkout',
        (instanceId, args, payload, payloadType) async {
          // Trigger native Flutter checkout flow
          return null;
        },
      );
  }

  @override
  void dispose() {
    _bridge.dispose();
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: AetherHost(controller: _controller),
    );
  }
}
```

## إنشاء هيكل هدف Flutter جديد بالكامل (greenfield) وبناؤه

بالنسبة إلى التطبيقات متعددة المنصات الجديدة بالكامل (greenfield)، يُعدّ Flutter
منصة مستهدفة اختيارية. أضف `"flutter"` إلى مصفوفة `"platforms"` في
`aether_app_config.json`، أو مرِّر `--platform=flutter` إلى أداة CLI:

```bash
# 1. Scaffold a project with Flutter enabled
bin/aether init my-app --platform=flutter

# 2. Compile layouts and stage the Flutter package in apps/my-app/flutter/
bin/aether build my-app --platform=flutter

# 3. Verify Flutter toolchain prerequisites (Flutter SDK, Dart FFI)
bin/aether doctor --platform=flutter
```

أثناء عملية البناء، تنفّذ سلسلة الأدوات أربع خطوات تلقائيًا:

1.  تترجم شاشات Compose وSwiftUI وJSX وFlutter (`.dart`) إلى تخطيطات واجهة
    مستخدم ثنائية مسبقة الترجمة.
2.  تجهّز الحِزم المترجمة مسبقًا ورموز التصميم والحالة الأولية داخل
    `flutter/assets/aether/`.
3.  تولّد الملف `flutter/lib/aether_bundle.dart` مع البيانات الوصفية للمسارات
    وإعدادات الشبكة من `aether_app_config.json`.
4.  تحلّل حِزم العروض الأصلية الخاصة بالتطبيق، وتدمج `pubspec_deps` في
    `pubspec.yaml`، وتولّد الملف `flutter/lib/native/native_views_registry.dart`
    من بيانات الحِزم.

### دورة حياة الإقلاع

يوضّح الرسم التخطيطي التالي كيفية تهيئة عميل Flutter عند بدء التشغيل:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AppBundle.load())        │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live subtree rebuilds on code edits (hot reload)    │
└────────────────────────────────────────────────────────┘
```

1.  **البدء البارد دون اتصال**: عند تشغيل التطبيق، يقرأ `AppScreen` التخطيطات
    المدمجة مباشرةً من أصول Flutter (`assets/aether/`) ويعرض الإطار الأول محليًا
    دون انتظار استجابة من الشبكة.
2.  **بث التحديثات المباشرة (SSE)**: في وضع التطوير، يتصل `SseClient` بالمسار
    `/_aether/api/v1/subscribe?platform=flutter` لتلقي تحديثات واجهة المستخدم
    الفورية وفروق الحالة أثناء تعديلك للملفات.

### ضبط الشبكة والهوية البصرية

يقرأ مسار بناء Flutter إعدادات الشبكة والهوية البصرية لمشروعك مباشرةً من
`aether_app_config.json`:

*   **إعداد الشبكة**: اضبط المضيف والمنفذ في كتلة `server` داخل
    `aether_app_config.json`. يكتب نص التجهيز إعدادات نقطة النهاية في
    `lib/aether_bundle.dart`:

    ```json
    {
      "host": "127.0.0.1",
      "port": 8080,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": "/index",
      "client_version": "v1"
    }
    ```

*   **الهوية البصرية للتطبيق**: يملأ نص البناء عنوان التطبيق في `AppBundle`
    و`pubspec.yaml` من الخاصية `"name"` في `aether_app_config.json`.

## التشغيل أثناء التطوير

### بدء تشغيل خادم التطوير

لتفعيل إعادة التحميل الفوري عبر SSE أثناء التطوير، ابدأ تشغيل خادم تطوير Aether:

```bash
bin/aether dev --app=my-app
```

### التشغيل باستخدام أداة Flutter CLI

انتقل إلى دليل Flutter المجهَّز وشغِّل التطبيق على جهازك المستهدف:

```bash
cd apps/my-app/flutter
flutter run
```

## فحص أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط حزمة Flutter SDK أخطاء التخطيط غير المعالجة في Dart وFFI
وتعيد توجيهها إلى خادم التطوير:

*   **الإبلاغ عن الأعطال**: يلتقط أخطاء وقت التشغيل غير المعالجة، وأخطاء إرفاق
    التخطيطات، وإخفاقات الشبكة.
*   **السجلات الموحّدة**: تظهر أخطاء Flutter الملتقطة في علامة التبويب
    **Console** داخل Studio، ويمكن الاستعلام عنها من الطرفية باستخدام الأمر
    `bin/aether logs --source flutter`.
