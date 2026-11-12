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
layout: "default"
---

يترجم Aether الكود المصدري التصريحي لواجهة المستخدم إلى تمثيل وسيط (IR) مستقل عن المنصة يعتمد على Protocol Buffers، والذي تعرضه تطبيقات عملاء Android وiOS والويب بشكل أصلي.

## مسار التنفيذ

يوضّح الرسم التخطيطي التالي كيف تتدفق الملفات المصدرية عبر سلسلة أدوات مترجم Aether إلى بيئات التشغيل الأصلية للعملاء:

```mermaid
flowchart TD
    subgraph Authoring["1. المصدر التصريحي"]
        KT["مسارات Compose (src/**/*.kt)"]
        SWIFT["مسارات SwiftUI (src/**/*.swift)"]
        JSX["مسارات JSX وTSX (src/**/*.tsx)"]
        DART["مسارات Flutter (src/**/*.dart)"]
        MD["مسارات Markdown (src/**/*.md)"]
        NV["حِزم العروض الأصلية (src/native_views/)"]
        Versions["بيان إصدارات العميل (client_versions.json)"]
    end

    subgraph Toolchain["2. سلسلة أدوات البناء وتوليد الهياكل"]
        Transcoder["محرك المترجم (نواة Rust Compose / SwiftUI / JSX / Flutter / MD)"]
        Scaffolder["مولّد الهياكل والسجلات"]
    end

    subgraph IR["3. التمثيل الوسيط المهيكل للتخطيط والحِزم"]
        PB["ملفات Protocol Buffers الثنائية (.pb) وSSR HTML"]
        TOK["رموز التصميم وأوراق الأنماط"]
        NET["إعدادات الشبكة والأصول المجمّعة"]
    end

    subgraph Runtimes["4. بيئات تشغيل العملاء الأصلية"]
        WEB["متصفح الويب (SSR HTML + بيئة تشغيل JS)"]
        AND["تطبيق Android (Jetpack Compose + UiViewportCanvas)"]
        IOS["تطبيق iOS (SwiftUI + UiViewportCanvas)"]
    end

    subgraph Persistence["5. التخزين المحلي والتخزين المؤقت"]
        WEB_DB["localStorage وCache Storage"]
        AND_DB["مزوّد SQLite في Android"]
        IOS_DB["AppleStorageProvider (SQLite)"]
    end

    KT --> Transcoder
    SWIFT --> Transcoder
    JSX --> Transcoder
    DART --> Transcoder
    MD --> Transcoder
    NV --> Scaffolder
    Versions --> Scaffolder

    Transcoder --> PB
    Transcoder --> TOK
    Scaffolder --> NET

    PB --> WEB
    PB --> AND
    PB --> IOS
    TOK --> WEB
    TOK --> AND
    TOK --> IOS

    WEB <--> WEB_DB
    AND <--> AND_DB
    IOS <--> IOS_DB
```

## التنسيق والترجمة

يترجم Aether خصائص الأنماط ورموز التصميم إلى نماذج تنسيق أصلية لكل منصة مستهدفة:

* **الويب**: يترجم الأنماط ورموز التصميم إلى فئات CSS ذات نطاق محدد وخصائص CSS مخصصة (`var(--...)`).
* **Android**: يحوّل سمات الأنماط إلى سلاسل `Modifier` في Jetpack Compose ورموز `MaterialTheme` ذات أنواع محددة دون تحليل CSS أثناء وقت التشغيل.
* **iOS**: يربط سمات الأنماط بمعدِّلات عرض SwiftUI وأصول `Color` الديناميكية دون الحاجة إلى عرض ويب (WebView).

للحصول على تفاصيل حول ملفات الرموز وقواعد الربط، راجع [رموز التصميم والسمات](theming).

## تقييم التعبيرات والعزل (Sandboxing)

يقيّم Aether ارتباطات الحالة التفاعلية ومعالجات الأحداث من خلال نموذج تنفيذ متعدد المستويات:

* **أشجار الصياغة المجردة التصريحية (CEL) والإجراءات**: تُترجَم تعبيرات الحالة التفاعلية، وفحوصات الرؤية الشرطية، واستدعاءات التنسيق، وتعديلات الحالة إلى أشجار صياغة مجردة (ASTs) للغة التعبيرات المشتركة (CEL) (`google.api.expr.v1alpha1.Expr`) ورسائل `Command` تصريحية مدمجة في تخطيط Protocol Buffer. وتقيّمها بيئات تشغيل العميل مباشرةً على الخيط الرئيسي دون استدعاء محرك JavaScript.
* **محرك Boa المدمج على الجوال (اختياري)**: عند تفعيل البرمجة النصية، تعمل مغلقات JavaScript المعقدة والدوال المساعدة داخل محرك Boa محدد الذاكرة ومترجم في حزمة نواة العميل بلغة Rust، ومعزول عن نظام التشغيل المضيف وواجهات برمجة تطبيقات نظام الملفات.
* **أهداف الجوال الخفيفة**: عند تعطيل البرمجة النصية (`"scripting": false`)، ترتبط عمليات بناء Android وiOS بالمكتبة الأساسية الخفيفة، مما يزيل محرك JavaScript من الملف الثنائي المترجم للتطبيق.
* **صندوق عزل iframe على الويب**: على الويب، تعمل البرامج النصية للمسارات غير الموثوقة داخل إطار `<iframe>` معزول ذي أصل `null` (`sandbox="allow-scripts"`)، وتتواصل مع الصفحة المضيفة عبر طبقات وسيطة مهيكلة لـ `postMessage`.
* **المسارات الموثوقة**: يسرد الحقل `sandbox.trusted_routes` في `aether_app_config.json` المسارات المملوكة للتطبيق. تعمل البرامج النصية للمسارات الموثوقة في سياق المضيف، بينما تعمل البرامج النصية للمسارات غير الموثوقة داخل صندوق العزل فقط (وتقتصر على 8 أوامر كحد أقصى لكل مشغّل حدث، وهو ما يفرضه التشخيص `AE1040`).
* **حصر جذر المصدر**: تُحلّ عمليات الاستيراد النسبية (`./Card`، و`../components/Card`، و`../data.json`) داخل دليل `src/` الخاص بالتطبيق. ويُرفض أي مسار استيراد يشير إلى خارج جذر المصدر في وقت الترجمة مع التشخيص `AE1061`.

## بيئة التشغيل والتخزين المؤقت

يجمع Aether بين تجميع الأصول للعمل دون اتصال والتحديثات التدريجية من الخادم:

1. **البدء البارد دون اتصال**: تضمّن تطبيقات الجوال تخطيطات Protocol Buffer المترجمة في أصول التطبيق بحيث تُعرض الشاشة الأولية محليًا عند التشغيل الأول قبل اكتمال أي طلبات شبكة.
2. **الاستمرارية المحلية**: تخزّن بيئات تشغيل العميل التخطيطات والحالة الدائمة مؤقتًا على الجهاز باستخدام SQLite على Android وiOS، و`localStorage` وCache Storage على الويب.
3. **التحديثات التدريجية والبث المباشر**: أثناء كلٍّ من التطوير وتقديم الخدمة في الإنتاج، يمكن للعملاء الاشتراك في قنوات الأحداث المرسلة من الخادم (SSE) وتطبيق فروق الحالة التدريجية أو تحديثات تخطيط الأشجار الفرعية في مكانها.
