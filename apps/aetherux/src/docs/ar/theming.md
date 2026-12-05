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
title: "السمات والأنماط"
sidebar_title: "السمات والأنماط"
description: "رموز تصميم W3C (ملفا tokens.json وtokens.map.json)، وأوضاع الإضاءة الفاتحة والداكنة والتباين العالي، وطبقات theme.css، وقواعد CSS، والخطوط المخصصة، والأيقونات المتجهة."
layout: "default"
---

يصرّف Aether رموز تصميم W3C (`src/styles/tokens.json`) وملفات CSS العابرة
للمنصات (`src/styles/theme.css` و`global.css`) إلى نماذج سمات أصلية لكل من
Compose وSwiftUI وFlutter، جنباً إلى جنب مع خصائص CSS المخصصة على الويب.

## رموز تصميم W3C وأوضاع التباين

عرِّف رموز الهوية البصرية في `src/styles/tokens.json` باستخدام `$type`
و`$value` وكائن `modes` الاختياري (`dark` و`highContrast`
و`highContrastDark`):

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.v1.json",
  "color": {
    "primary": {
      "$type": "color",
      "$value": "#4F46E5",
      "modes": { "dark": "#818CF8" }
    },
    "surface": {
      "$type": "color",
      "$value": "#FFFFFF",
      "modes": { "dark": "#18181B" }
    },
    "border": {
      "$type": "color",
      "$value": "#CBD5E1",
      "modes": {
        "dark": "#3F3F46",
        "highContrast": "#000000",
        "highContrastDark": "#FFFFFF"
      }
    }
  }
}
```

*   **حسم التباين والسمة**: تبدّل تطبيقات العميل قيم الوضع الفاتح والداكن
    وعالي التباين (إعدادات التباين في Android 14، وميزة Increase Contrast
    في iOS، واستعلام `prefers-contrast: more` أو `?contrast=more` على
    الويب، وخاصية `MediaQueryData.highContrast` في Flutter) في تمريرة رسم
    واحدة. تجنّب التعبيرات الثلاثية المبنية على `sys.theme` داخل `style`
    أو `className` (`AE1084`) أو قيم الألوان الحرفية الثابتة في المواضع
    التي تناسبها الرموز التصميمية (`AE1030`)؛ تتحقق نتائج التدقيق `AE6203`
    و`AE6301` و`AE6302` من توافق التباين مع معيار WCAG AA وتطابق الألوان
    المرجعية.
*   **الأسماء المستعارة للرموز الخارجية (`tokens.map.json`)**: اربط مسارات
    Tokens Studio أو Style Dictionary بفتحات Aether القياسية
    (`color.primary`، `color.on-primary`، `color.surface`،
    `color.on-surface`، `color.on-surface-variant`، `color.border`،
    `radius.sm`، `radius.md`، `radius.full`، `space.2`، `space.4`،
    `text.base`، `text.sm`، `shadow.sm`، `shadow.md`) دون إعادة تسمية
    المفاتيح المصدَّرة (يرصد `AE5008` مراجع الرموز غير المعروفة):

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.map.v1.json",
  "mappings": {
    "Global.Brand.Primary500": "color.primary",
    "Semantic.Light.Surface.Default": "color.surface",
    "Radius.Medium": "radius.md"
  }
}
```

يولّد تشغيل الأمر `aether build` الملفات `AppTheme.kt` (لنظام Android)،
و`AppTheme.swift` (لنظام iOS)، و`dist/_aether/styles/tokens.css` (للويب)،
بالإضافة إلى حزم الرموز القابلة للتحديث عبر الهواء (OTA).

## طبقات أوراق الأنماط ورموز أدوار المتغيرات

يرتّب Aether أوراق الأنماط عبر ثلاث طبقات تتالي
(`@layer components, theme, app`):

| الملف | الطبقة | الغرض |
| :--- | :--- | :--- |
| `src/styles/tokens.json` | `tokens` | لوحة الألوان الدلالية، والمسافات، وأنصاف الأقطار، والطباعة، والظلال. |
| `src/styles/theme.css` (+ `theme.web.css`) | `theme` | أحجام المكونات، وصناديق الحقول، وأشكال الشارات والرقائق، والإعدادات الافتراضية للنصوص (احذف `theme.css` للإبقاء على المظهر الافتراضي لعناصر تحكم المنصة). |
| `src/styles/global.css` (+ `global.web.css`) | `app` | فئات الأدوات والمكونات الخاصة بالتطبيق؛ تتجاوز طبقة `theme` بغض النظر عن درجة التخصيص (specificity). |

أعِد تنسيق متغيرات المكونات عبر رموز الأدوار في `tokens.json` (مثل
`button.secondary.bg` و`button.secondary.fg`، أو `badge.<variant>.*`، أو
`chip.<variant>.*`) بحيث تلتقط منصات Android وiOS والويب وFlutter لوحة
الألوان نفسها. إن ضبط الألوان مباشرة على فئات `.ae-button-*` في CSS يعيد
تنسيق الويب فقط ويُصدر التحذير `AE5009`.

## قواعد CSS العابرة للمنصات والتشخيصات

تُصرَّف ملفات `.css` المشتركة إلى معدِّلات عرض وحركات أصلية:

*   **المدعوم في ملفات `.css` المشتركة**: الفئات المسطحة (`.card`)،
    والفئات المركبة (`.btn.primary`)، وحالات التفاعل (`:hover`، `:active`،
    `:focus`)، ومحددات وسوم HTML (`button`، `input`، `h1`-`h6`، `p`، `a`،
    `table`)، ومراجع الرموز (`var(--color-primary)`)، وحركات الإطارات
    المفتاحية (`@keyframes`، `.animate-pulse`، `.animate-spin`،
    `.animate-ping`، `.animate-bounce`).
*   **القواعد الخاصة بالويب فقط (`.web.css`)**: ضع المحددات التجميعية
    (`.card > h3`، `div .title`، `input + label`)، والعناصر الزائفة
    (`::before`، `::after`)، والفئات الزائفة الهيكلية (`:nth-child`،
    `:has`)، أو قوالب CSS Grid في ملف `.web.css` مجاور. يؤدي استخدامها في
    ملف `.css` مشترك إلى إصدار التشخيصات من `AE5000` إلى `AE5005` وكتابة
    القواعد المستبعدة في `dist/_aether/styles/styles.dropped.css`.
*   **تشخيصات ربط الأنماط**: يرصد الرمزان `AE1024` و`AE1048` خصائص الأنماط
    السطرية الخاصة بالويب فقط أو غير المحددة النوع التي تُستبعد على
    الجوّال؛ ويرصد `AE1067` و`AE1068` القيم غير المدعومة أو المقرَّبة (مثل
    `fit-content` أو `clamp()`)؛ ويرصد `AE1077` تمرير كائن
    `StyleSheet.create` إلى `className` بدلاً من `style`؛ كما يحذّر
    `AE5006` و`AE5007` عندما تكون تعبيرات `className` الديناميكية غير
    مقيّدة أو تتجاوز الحد الأقصى لتبديل الأنماط.

## الخطوط المخصصة وحزم الأيقونات المتجهة

*   **عائلات خطوط `@font-face` المخصصة**: صرِّح عن قواعد `@font-face` في
    ورقة أنماط عامة (مع تضمين مصدر `.ttf` أو `.otf` إلى جانب `.woff2`
    لعملاء التطبيقات الأصلية) وأشِر إلى العائلة في `tokens.json`
    (`font.sans` أو `font.mono`). يجهّز الأمر `aether build` ملفات الخطوط
    داخل `dist/_aether/bundles/aether_fonts/` لنظام Android
    (`assets/aether_fonts/`) ولتسجيل الحزمة في iOS (قابل للتخصيص عبر
    `AetherFonts.fontFileResolver`).
*   **أيقونة مشغّل التطبيق وملفات SVG المخصصة**: اضبط `"app_icon"` في
    `aether_app_config.json` لأيقونات المشغّل وأيقونات المواقع المفضلة
    (favicons)، واضبط الأيقونات المتجهة داخل الصفحة ضمن `"icons"`:

```json
{
  "app_icon": "src/assets/app_icon.svg",
  "icons": {
    "material": { "include": ["rocket_launch", "bolt"] },
    "custom": {
      "dir": "src/icons",
      "entries": {
        "brand_mark": { "src": "src/icons/brand_mark.svg", "tint": "original" }
      }
    }
  }
}
```

تُكيّف القيمة `"tint": "current"` (الافتراضية) ملفات SVG أحادية اللون مع
لون المقدمة، بينما تحافظ القيمة `"tint": "original"` على تعبئات العلامة
التجارية متعددة الألوان. راجع قسم
[المكونات والتخطيط](components#icons-material-symbols-and-custom-svgs)
للاطلاع على قواعد الأيقونات الخاصة بالرمزين `AE1102` و`AE1103`.

## الخطوات التالية

*   عرِّب التخطيطات واعكس المسافات للغات RTL في [التدويل ودعم RTL](i18n).
*   تحقق من استعلامات `@media` المدعومة في
    [فروق الصيغ والوضع الخفيف](compatibility).
