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
title: "واجهة المستخدم التوليدية باستخدام A2UI"
sidebar_title: "A2UI"
layout: "default"
---

بالإضافة إلى Compose (`.kt`) وSwiftUI (`.swift`) وJSX (`.tsx`) وFlutter
(`.dart`) وMarkdown (`.md`)، يدعم Aether أصليًا معيار
**[A2UI](https://a2ui.org)** بحيث تتمكن وكلاء الذكاء الاصطناعي والنماذج اللغوية
الكبيرة (LLMs) من توليد وبث واجهات مستخدم تصريحية تُعرض أصليًا عبر Android وiOS
والويب وWindows وFlutter.

للاطلاع على مواصفات A2UI وتنسيق الرسائل وكتالوج المكونات القياسي، راجع الوثائق
الرسمية لمعيار A2UI على **[https://a2ui.org](https://a2ui.org)**.

## الاختيار بين A2UI وصيغ التأليف الكاملة في Aether

* **استخدم A2UI (`.a2ui` أو `.a2ui.json` أو `.a2ui.jsonl`)** عندما يقوم وكيل ذكاء
  اصطناعي أو نقطة نهاية لنموذج لغوي كبير ببث نماذج وبطاقات ونوافذ حوارية تصريحية
  من كتالوج مكونات A2UI القياسي دون الحاجة إلى تنسيقات مخصصة أو برمجة نصية من
  جانب العميل.
*   **استخدم Compose أو SwiftUI أو JSX أو Flutter بدون CSS** عندما تريد تأليفًا
    دلاليًا مدمجًا مع وصول كامل إلى معالجة البيانات (`map`/`filter`/`reduce`)
    والتخطيطات المتجاوبة والتنسيق المراعي للغة والمنطقة (`Intl` /
    `formatNumber`) والرسوم المضمنة `<svg>` / `<canvas>` وتنسيقات السمات
    المخصصة. راجع
    [توليد الكود بالذكاء الاصطناعي وتحويل التصميم إلى كود](ai_codegen).

## استخدام A2UI في مشروع Aether

### 1. ضع ملفات A2UI داخل `src/`

أضف ملفات `.a2ui` أو `.a2ui.json` أو `.a2ui.jsonl` في أي مكان داخل المجلد `src/`
في تطبيق Aether الخاص بك إلى جانب مسارات `.kt` و`.swift` و`.tsx` و`.dart`
و`.md`:

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── flights/
        └── booking.a2ui.json
```

### 2. شغّل أو ابنِ باستخدام `bin/aether`

استخدم أوامر سطر الأوامر القياسية `bin/aether` لمعاينة تطبيقك أو حزمه:

```bash
# بدء خادم التطوير المباشر والمعاينة عبر المنصات
bin/aether dev --app apps/my_app

# بناء حزمة التطبيق متعددة المنصات
bin/aether build --app apps/my_app
```

يكتشف الأمر `bin/aether` تلقائيًا جميع مسارات A2UI الموجودة في `src/` ويترجمها
لتُعرض أصليًا على Android وiOS والويب وWindows وFlutter دون أي إعداد إضافي على
العميل.

### 3. مهارة الوكيل المثبّتة مسبقًا

يتضمن كل مشروع يتم إنشاؤه باستخدام `bin/aether init <app_name>` مهارة
`aether_a2ui` داخل `.agents/skills/aether_a2ui/`، مما يمنح وكلاء البرمجة بالذكاء
الاصطناعي إرشادات مدمجة لتوليد واجهات A2UI صالحة في مساحة العمل الخاصة بك.
