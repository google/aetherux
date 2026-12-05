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
title: "التضمين في Flutter"
sidebar_title: "Flutter"
description: "ثبّت الحزمة package:aether_flutter وضمّن أسطح A2UI الأصلية أو الأسطح الموجّهة بالخادم داخل شجرة عناصر Flutter حالية."
layout: "default"
---

ثبّت الحزمة `package:aether_flutter` لتضمين أسطح A2UI المباشرة والأسطح
الموجّهة بالخادم داخل أي شجرة عناصر (widget tree) في Flutter. تصيّر حزمة
SDK عناصر Flutter أصلية مدعومة بالنواة المشتركة المكتوبة بلغة Rust عبر
`dart:ffi`.

## قبل البدء

*   **حزمة تطوير البرامج Flutter SDK**: الإصدار 3.24 أو أحدث.
*   **حزمة تطوير البرامج Dart SDK**: الإصدار 3.6 أو أحدث.

## تثبيت الحزمة

أضف `aether_flutter` كتبعية Git في الملف `pubspec.yaml`:

```yaml
dependencies:
  aether_flutter:
    git:
      url: https://github.com/google/aetherux.git
      path: client/flutter/sdk
      ref: main
```

شغّل الأمر `flutter pub get` لجلب الحزمة. وللربط بنسخة مستودع محلية
بدلاً من ذلك، استبدل `git:` بالمسار
`path: ../aetherux/client/flutter/sdk`.

تضيف حزمة Flutter SDK التصريحية نحو `2.4 MB` (مضغوطة) إلى تطبيق Flutter
حالي، أو `4.0 MB` عند تضمين محرك JavaScript المدمج للمسارات المزوّدة
بنصوص برمجية. راجع [لماذا Aether](why#runtime-cost) للاطلاع على التفصيل
الكامل.

## تضمين `AetherHost`

أنشئ كائن `RuntimeController`، وحمّل بايتات التخطيط المترجَمة، واربط
`StateBridge` لمشاركة الحالة واستدعاءات المضيف الراجعة، ثم ركّب
`AetherHost` في شجرة العناصر لديك:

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
          // Trigger native Flutter checkout flow.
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

## ربط الحالة ودوال المضيف وأدوات الوكيل

*   **الحالة ثنائية الاتجاه (`StateBridge`)**: ادفع قيم Dart إلى السطح
    المضمّن باستخدام `setInt` أو `setString` أو `setBool`، واشترك في
    تغييرات السطح دون إعادة بناء الصفحة بأكملها.
*   **استدعاءات المضيف الراجعة**: سجّل معالجات Dart غير متزامنة باستخدام
    `registerHostFunction` حتى تتمكن التخطيطات من تشغيل تنقل المضيف أو
    إضافات المنصة عبر `Aether.host("...")`. راجع
    [دوال المضيف](host_functions).
*   **أدوات الوكيل**: أتِح إجراءات الشاشة المسجّلة عبر `useTool` لوكلاء
    المضيف من خلال `AgentToolBridge`.
*   **التخلص الحتمي من الموارد**: استدعِ `_bridge.dispose()`
    و`_controller.dispose()` داخل `State.dispose()` لتحرير مقابض Rust FFI
    فوراً.

## استكشاف الأخطاء وإصلاحها

*   **سجلات وقت التشغيل الموحّدة**: أثناء التطوير، تعيد حزمة Flutter SDK
    توجيه أخطاء Dart غير الملتقطة وأخطاء تخطيط FFI إلى `aether dev`.
    افحصها في علامة التبويب **Console** داخل Studio أو شغّل الأمر
    `aether logs --source flutter`.
*   **تحميل مكتبة FFI**: شغّل الأمر `aether doctor --platform=flutter`
    للتحقق من تجهيز أصول Dart الأصلية ومكتبة النواة المشتركة المكتوبة
    بلغة Rust.

## الخطوات التالية

*   بثّ استجابات الوكيل المباشرة داخل `AetherHost` في
    [بث أسطح A2UI المباشرة](a2ui).
*   ابنِ هدف Flutter مستقلاً واشحنه في
    [إنشاء تطبيق ومعاينته](multiplatform_apps).
*   راجع التفاصيل الداخلية لوقت تشغيل Flutter في الملف
    [`client/flutter/README.md`](https://github.com/google/aetherux/blob/main/client/flutter/README.md).
