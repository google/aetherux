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
title: "فروق الصيغ والوضع الخفيف"
sidebar_title: "فروق الصيغ"
description: "قواعد الاستيراد بين التحقق المستقل ووقت التشغيل، وملفات تعريف المصرّف، والإصدارات الخفيفة مع تعطيل البرمجة النصية، والتراكيب المدعومة في Compose وSwiftUI وJSX وFlutter."
layout: "default"
---

يُصرّف Aether الجزء التصريحي الخاص بواجهة المستخدم من Jetpack Compose
وSwiftUI وJSX وFlutter بلغة Rust الخالصة إلى بروتوكول تخطيط أصلي موحّد.
استخدم هذا المرجع للتحقق من قواعد الاستيراد بين التحقق المستقل وتطبيقات
وقت تشغيل Aether، وضبط ملفات تعريف المصرّف وإصدارات الجوال الخفيفة،
ومراجعة ميزات اللغات المحوَّلة. وللاطّلاع على دعم A2UI v1.0 وA2UI Express،
راجع [بث أسطح A2UI المباشرة](a2ui).

## التحقق المستقل مقابل استيرادات وقت تشغيل Aether

تعتمد طريقة كتابة الاستيرادات على ما إذا كان الملف يعمل داخل تطبيق قائم
دون وقت تشغيل Aether أو يُصرَّف ضمن حزمة Aether:

| الوضع | قواعد الاستيراد والامتدادات | التشخيصات |
| :--- | :--- | :--- |
| **التحقق المستقل** (`--standalone` أو `standalone: true`) | احتفظ باستيرادات إطار العمل المعتادة (`import React, { useState } from "react"`، و`import SwiftUI`، و`androidx.compose.*`، و`package:flutter/material.dart`). لا تستخدم `@Screen` أو `AetherTheme` أو `Color(hex:)` أو المعرّفات العامة غير المستوردة في JSX. | يرصد التراكيب الخاصة بـ Aether فقط بالرمز `AE2119` مع اقتراح الصياغة القياسية لإطار العمل؛ ويكتم `AE1093` ومن `AE6001` إلى `AE6003`. |
| **وقت تشغيل Aether** (مضيف `AetherHost` المضمّن أو تطبيق Aether مستقل) | تستخدم Compose وSwiftUI وFlutter استيرادات واجهة المستخدم القياسية. **لا تستخدم JSX أي استيرادات افتراضيًا**: إذ تتوفر الخطافات (`useState` و`useMemo` و`useCallback` و`useRouter` و`useSession` و`useStorage` و`useQuery` و`useEntity` و`useTranslation` و`useTool`) والعناصر الأساسية (`<VStack>` و`<HStack>` و`<Box>` و`<Text>` و`<Button>` و`<Icon>` و`<McpApp>`) كمعرّفات عامة محيطية (`ambient.d.ts`). | تُصدر استيرادات `'react'` أو `'aetherux'` الزائدة التحذير `AE1032`. وتُقبل طبقات التوافق الانتقالية لحزم `'react-router-dom'` و`'react-i18next'` و`'clsx'` و`'lucide-react'`؛ بينما تُصدر حزم واجهات المستخدم العشوائية من npm الخطأ `AE1004`. |

## ملفات تعريف المصرّف

اضبط `compiler.profile` في ملف `aether_app_config.json` (أو مرّر
`--profile` إلى الأمر `aether build`) للتحكم في حدود التشخيص:

```json
{
  "compiler": {
    "profile": "parity"
  }
}
```

| ملف التعريف | السلوك | متى يُستخدم |
| :--- | :--- | :--- |
| **`permissive`** | يفشل فقط عند أخطاء الصياغة أو الإعداد الجسيمة (`FATAL`). | النمذجة الأولية المحلية السريعة وإعادة الهيكلة الاستكشافية. |
| **`parity`** *(افتراضي)* | يفشل عند الأخطاء الجسيمة وأخطاء التصريف (`total_errors > 0`)؛ وتمر التحذيرات. | التطوير اليومي للميزات. |
| **`strict`** | يفشل عند أي خطأ أو تحذير (`total_errors > 0` أو `total_warnings > 0`). | إصدارات الإنتاج النهائية وبوابات فحص CI. |

## الإصدارات الخفيفة (`"scripting": "disabled"`)

بصورة افتراضية، تضمّن أوقات تشغيل الجوال محرك Boa JavaScript لتشغيل
دوال الإغلاق الأمرية للأحداث والنصوص البرمجية المساعدة. وعندما تقتصر
شاشاتك على واجهة المستخدم التصريحية وتعبيرات CEL والإجراءات المدمجة،
عطّل البرمجة النصية في `aether_app_config.json` (أو مرّر الأمر
`aether build --scripting disabled`):

```json
{
  "scripting": "disabled"
}
```

يربط تعطيل البرمجة النصية النواة الأصلية الخفيفة على Android وiOS
وFlutter، مما يوفّر `1.5 to 1.6 MB` مضغوطة (بإجمالي فرق حجم للجوال يبلغ
`2.4 to 3.3 MB`):

*   **استمرار عمل الإجراءات التصريحية**: تُنفَّذ إجراءات `SetState`
    و`ToggleState` و`Navigate` و`Back` و`OpenUrl` و`ServerAction`
    و`Parallel` بصورة أصلية على جميع المنصات دون JavaScript.
*   **تقليم دوال الإغلاق الأمرية (`AE2101`، `AE2102`)**: تُقلَّم معالجات
    الأحداث التي لا يمكن خفضها إلى أوامر شجرة صياغة تصريحية (`AE2101`)،
    وتُحذف الدوال المساعدة `script_module` على مستوى الشاشة (`AE2102`).
    ويُعدّ كلاهما خطأً في وضعَي `parity` و`strict` لضمان عدم إسقاط أي
    ميزات بصمت.
*   **استقلالية مستوى ثقة المسار**: تظل المسارات غير الموثوقة خارج
    `sandbox.trusted_routes` قادرة على تشغيل النصوص البرمجية عند تفعيل
    البرمجة النصية، لكنها تُعزل داخل محرك Boa على الجوال أو إطار
    `<iframe>` بمصدر `null` على الويب، وتُقيَّد بثمانية أوامر كحد أقصى
    لكل حدث تشغيل (`AE1040`).

## خفض عناصر HTML وسماتها في JSX

تُخفَض عناصر HTML القياسية وسمات ARIA في JSX إلى عقد متعددة المنصات مع
الاحتفاظ بوسومها الدلالية لأغراض العرض الخادمي (SSR) على الويب:

| عنصر HTML أو السمة | العقدة المحوَّلة أو السلوك | ملاحظات |
| :--- | :--- | :--- |
| `<div>`، `<section>`، `<main>`، `<article>`، `<header>`، `<footer>`، `<nav>`، `<aside>`، `<form>` | `<Box>` (يضبط `<form>` السمة `role="form"` ويربط أزرار الإرسال) | يُفضَّل استخدام الوسوم الدلالية أو `<VStack>` و`<HStack>`. |
| `<span>`، `<label>`، `<p>`، من `<h1>` إلى `<h6>` | `<Text>` (تضبط الوسوم من `<h1>` إلى `<h6>` الخاصية `a11yHeadingLevel` من `1` إلى `6`) | يحافظ على دلالات العنصر السطري `<span>` مقابل الكتلي `<p>` على الويب. |
| `<button>`، `<input>`، `<textarea>`، `<select>` | `<Button>`، `<Input>`، `<TextArea>`، `<Picker>`، `<Checkbox>`، `<RadioButton>`، `<DatePicker>` | يُخفَض العنصر المتحكَّم به `<Input value={x} onChange={...} />` إلى ربط حالة أصلي ثنائي الاتجاه دون دالة إغلاق وقت التشغيل. |
| `<a href>`، `<Link href>` | رابط تفاعلي (`Navigate` لمسارات التطبيق، و`OpenUrl` للروابط الخارجية) | يؤدي الجمع بين `target="_blank"` ومعالج `Navigate` إلى إصدار `AE1075`. |
| `<img>`، `<picture>`، `<video>`، `<audio>` | `<Image>`، وربط الصور المتجاوبة، و`<Video>`، و`<Audio>` | يجب أن تكون سمات `<source>` داخل `<picture>` سلاسل نصية ثابتة (`AE1085`). راجع [المكونات والتخطيط](components). |
| `<iframe>` | منفذ عرض ويب معزول `<HTML>` | يحافظ على `src` و`srcDoc` و`params` و`sandbox` و`title`. راجع [العروض الأصلية](native_views#embed-sandboxed-html-and-iframes). |
| `<svg>`، `<canvas>` | قائمة عرض متجهية `AE2D` أو لوحة `<Canvas>` إجرائية | راجع [المكونات والتخطيط](components#svg-and-2d-canvas). |
| `<table>`، `<thead>`، `<tbody>`، `<tfoot>`، `<tr>`، `<th>`، `<td>` | حاويات وخلايا جداول أصلية (`colSpan` و`rowSpan` و`scope="col"` أو `"row"`) | تُصدر قيمة `scope` غير الصالحة (`AE1045`) أو الامتداد غير الصالح (`AE1046`) تشخيصًا. |
| `aria-label`، `alt`، `role`، `aria-hidden`، `aria-description`، `aria-level` | `a11yLabel`، `a11yRole`، `a11yHidden`، `a11yHint`، `a11yHeadingLevel` | تُربط بخدمات TalkBack وVoiceOver وARIA وعنصر `Semantics` في Flutter. |
| `lang="..."` أو `lang={...}` | تضبط `language_tag` وتحدد نطاق اللغة الافتراضية للمنسّقات | تُصدر خيارات المنسّق في وقت التشغيل داخل نطاق `lang` الرمز `AE2504`. |

هرّب الأقواس الحرفية أو معادلات TeX الرياضية في نصوص JSX (`$x^{2}$`،
`\frac{a}{b}`)؛ إذ تُصدر أقواس TeX غير المهرَّبة التشخيص `AE1101`
(ويُصلحها الأمر `aether fix` تلقائيًا).

## الخطافات وأنماط المكونات

| النمط | سلوك المصرّف | القيود والتشخيصات |
| :--- | :--- | :--- |
| `function Comp(p)` و`const Comp = (p) => ...` | تُدمج سطريًا عبر حدود الوحدات والملفات مع التقاط النطاق المعجمي وحالة مستقلة لكل نسخة | صرّح عن المكونات باستخدام `function` أو `const` (وليس `let` أو `var` مطلقًا، `AE1047`). تُصدر المكونات العودية الرمز `AE1057`. |
| `React.memo(Comp)` و`forwardRef((p, ref) => ...)` | تُفكّ تغليفاتها وقت التصريف؛ وترتبط `ref` بخاصية `ref` الخاصة بالمستدعي | تُفكّ `useMemo` و`useCallback` أيضًا إلى ارتباطات CEL تفاعلية وإجراءات شجرة صياغة مجردة. |
| الإرجاع المبكر عبر `if` / `else` و`switch` | يولّد فروع `render_condition` متنافية؛ ويقلّم الفروع الثابتة الميتة | استدعِ جميع الخطافات قبل أي تعليمة `return` مبكرة؛ إذ تُصدر الخطافات الواقعة بعد شرط حراسة أو عبارات غير `const` الرمز `AE1071`. |
| خصائص الباقي (`...rest`)، ونشر JSX (`{...rest}`)، وخصائص المكونات (`<IconSlot />`) | يوسّع خرائط الخصائص المعروفة سكونيًا، ويدمج `style` بترتيب المصدر، ويدمج الخصائص ذات قيم المكونات سطريًا | تُصدر عمليات النشر الديناميكية غير القابلة للتوسيع الرمز `AE1070`؛ ويُصدر تحديد `children` كخاصية وكعنصر متداخل معًا الرمز `AE1072`. |
| خرائط البحث السكونية في JSX (`{VIEWS[tab] ?? <Fallback />}`) | تخفض جداول الكائنات أو المصفوفات المعرّفة بـ `const` لعناصر JSX إلى فروع `render_condition` | تدعم المفاتيح النصية والرقمية، والإسقاطات (`STEPS[i].panel`)، والقيم الاحتياطية عبر `??` أو `\|\|`. |
| `useEffect(fn, [])` و`useLayoutEffect(fn, [])` | تخفض التأثيرات ذات التبعيات الفارغة إلى حدث `onAppear` للعقدة ودالة التنظيف إلى `onDisappear` (`AE1027`) | تُصدر مصفوفات التبعيات غير الفارغة الرمز `AE1002`؛ وتُصدر الخطافات داخل وحدات النصوص البرمجية الرمز `AE2107`. |

## التعبيرات والتنسيق والاستعلامات المتجاوبة

تُصرَّف التعبيرات إلى أشجار صياغة CEL أصلية يجري تقييمها بصورة متطابقة
على Android وiOS والويب وFlutter:

*   **المجموعات والسلاسل النصية**: تدعم الدوال `.map` و`.filter`
    و`.flatMap` و`.reduce` و`.find` و`.findLast` و`.findIndex`
    و`.findLastIndex` و`.some` و`.every` تفكيك البنى وأجسام الكتل النقية
    (`const`، و`let`، و`if`، و`switch`، والحلقات المحدودة، و`return`).
    وتُصرَّف جميع عمليات نشر المصفوفات والكائنات (`[...a, b]`،
    `{ ...obj, [k]: v }`)، و`clsx` / `classnames`، ودوال `Object.keys` /
    `values` / `entries` السكونية، و`.join`، و`.split`، و`.padStart`،
    و`.padEnd`، و`.repeat`، و`.at`، و`.charAt`، و`.indexOf`، و`.concat`،
    و`parseInt`، و`parseFloat`، ودوال التحقق `Number.*` إلى CEL. ويُقيَّم
    المشيد متعدد الأجزاء `new Date(y, m, ...)` بالتوقيت العالمي المنسق
    (UTC) عبر المنصات (`AE1079`).
*   **التنسيق المراعي للغة والمنطقة**: تُخفَض دوال `formatNumber`
    و`formatDateTime` و`formatRelativeTime` و`formatList` ومنسّقات
    `Intl.*` ودالة `.toLocaleString()` (التي يُحسم نوع مستقبلها وقت
    التصريف بين `Date` والقيم الرقمية)، بالإضافة إلى فئات Kotlin وهي
    `NumberFormat` و`DateFormat` و`RelativeDateTimeFormatter`
    و`ListFormatter` والتعبير ذي المحدد الواحد `"%.2f".format(n)`، إلى
    استدعاءات أصلية في `android.icu` وApple Foundation و`Intl` على الويب
    وحزمة `intl` في Flutter.
*   **استعلامات `@media` المتجاوبة ودالة `useMedia`**: تدعم قواعد
    `@media` في جداول الأنماط خصائص `min-width` و`max-width`
    و`min-height` و`max-height` (بوحدة `px`؛ بينما تُصدر `em` و`rem`
    التشخيص `AE1055`)، و`orientation`، و`prefers-color-scheme` (تُقيَّم
    خاصيتا الويب فقط `hover` و`pointer` إلى `false` على الجوال،
    `AE1054`). استخدم `useMedia(query)` للعرض الشرطي فقط—إذ يؤدي
    استخدامها داخل `style` أو `className` إلى إصدار `AE1086` (استخدم
    قواعد `@media` بدلاً منها).

## الخطوات التالية

*   راجع المكونات الخاصة بـ Aether والأيقونات والوسائط والرسومات في
    [المكونات والتخطيط](components).
*   اطّلع على قواعد CSS والحركات الانتقالية وملفات `.web.css` في
    [السمات والأنماط](theming).
*   استكشف نطاقات الحالة وارتباطات CEL في
    [الحالة والتخزين والنماذج](state).
