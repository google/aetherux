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
title: "رموز التصميم والسمات"
layout: "default"
---

يستخدم Aether بنية رموز تصميم متوافقة مع معايير W3C لإدارة الألوان والخطوط والأشكال والمسافات والحركة عبر Android وiOS والويب. يترجم المترجم رموز التصميم الخاصة بك إلى نماذج سمات أصلية على الأجهزة الجوالة وخصائص CSS مخصصة على الويب، ويتيح لك ربط الرموز المصدَّرة من أدوات التصميم الخارجية دون تعديل الملفات يدويًا.

## بنية رموز التصميم

يفصل Aether تعريفات رموز علامتك التجارية عن التفاصيل الداخلية لإطار العمل باستخدام ملفين في دليل `src/styles/` الخاص بتطبيقك:

* `src/styles/tokens.json`: قاموس رموز التصميم الذي يحدد قيم التصميم الأولية وفق تنسيق مجموعة مجتمع رموز التصميم التابعة لـ W3C (DTCG).
* `src/styles/tokens.map.json`: ملف ربط الأسماء المستعارة الذي يصل مسارات رموز التصميم الخارجية بفتحات نظام Aether.

### تنسيق رموز التصميم وفق W3C

تستخدم تعريفات الرموز المخطط القياسي `$type` و`$value`. ويمكنك تحديد متغيرات الأوضاع، مثل لوحات ألوان الوضع الداكن، باستخدام الخاصية `modes`:

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.v1.json",
  "sys": {
    "color": {
      "primary": {
        "$type": "color",
        "$value": "#4F46E5",
        "$description": "High-emphasis brand action color",
        "modes": {
          "dark": "#818CF8"
        }
      },
      "surface": {
        "$type": "color",
        "$value": "#FFFFFF",
        "modes": {
          "dark": "#18181B"
        }
      },
      "on-surface": {
        "$type": "color",
        "$value": "#18181B",
        "modes": {
          "dark": "#F4F4F5"
        }
      }
    },
    "shape": {
      "corner-small": { "$type": "dimension", "$value": 6 },
      "corner-medium": { "$type": "dimension", "$value": 12 },
      "corner-full": { "$type": "dimension", "$value": 9999 }
    },
    "spacing": {
      "xs": { "$type": "dimension", "$value": 4 },
      "sm": { "$type": "dimension", "$value": 8 },
      "md": { "$type": "dimension", "$value": 16 }
    },
    "motion": {
      "duration-normal": { "$type": "duration", "$value": "0.2s" },
      "easing-standard": { "$type": "cubicBezier", "$value": [0.4, 0.0, 0.2, 1.0] }
    }
  }
}
```

### أوضاع التباين العالي

أضِف `highContrast` (واختياريًا `highContrastDark`) إلى كائن `modes` الخاص برمز اللون لتوفير قيم تباين عالٍ يسهل الوصول إليها. يطبّق Aether هذه التجاوزات تلقائيًا عندما يفعّل المستخدم زيادة التباين على جهازه (إعدادات التباين في Android 14+، أو زيادة التباين في iOS، أو `prefers-contrast: more` على الويب):

```json
"outline": {
  "$type": "color",
  "$value": "#CBD5E1",
  "modes": {
    "dark": "#3F3F46",
    "highContrast": "#000000",
    "highContrastDark": "#FFFFFF"
  }
}
```

تحلّل بيئة التشغيل قيم الرموز لكل مجموعة نشطة من السمات والتباين بالترتيب التالي:

| الوضع النشط | القيمة المحلَّلة |
| :--- | :--- |
| فاتح | `$value` |
| داكن | `modes.dark`، أو `$value` في حال الحذف |
| فاتح، تباين عالٍ | `modes.highContrast`، أو `$value` في حال الحذف |
| داكن، تباين عالٍ | `modes.highContrastDark`، أو `modes.highContrast` (في حال حذف `modes.dark`)، أو `modes.dark`، أو `$value` |

فضِّل استخدام رموز التصميم على التعبيرات الثلاثية لـ `sys.theme` في تعريفات الأنماط. تبدّل الرموز أوضاع السمة والتباين في تمريرة رسم واحدة، بينما تتطلب التعبيرات الثلاثية السطرية إعادة التقييم، وترسل كل فرع في حمولة التخطيط، ولا تتكيف تلقائيًا مع إعدادات التباين العالي. يُصدر المترجم التشخيص `AE1084` عندما يكتشف تعبيرات ثلاثية لـ `sys.theme` داخل سمات `style` أو `className`. وبالنسبة للمنطق غير المتعلق بالأنماط، يمكن للتعبيرات قراءة `sys.contrast` (`"more"` أو `"normal"`). وعلى الويب، يضبط Aether السمة `<html data-contrast="more|normal">` قبل الرسم الأول، ويمكنك تجاوزها أثناء الاختبار باستخدام معلمة الاستعلام `?contrast=more` أو `?contrast=normal`.

### فتحات رموز النظام

تشير مكونات Aether إلى فتحات رموز موحدة (`color.*` و`space.*` و`radius.*` و`text.*` و`shadow.*`) عبر المنصات. يوضّح الجدول التالي فتحات رموز النظام الأساسية وخصائص CSS المخصصة الناتجة عنها:

| مسار الرمز | الفئة | الوصف | متغير CSS على الويب |
| :--- | :--- | :--- | :--- |
| `color.primary` | اللون | لون الإجراء الأساسي للعلامة التجارية | `--color-primary` |
| `color.on-primary` | اللون | لون المحتوى المعروض فوق `color.primary` | `--color-on-primary` |
| `color.surface` | اللون | اللون الأساسي للحاويات والخلفيات | `--color-surface` |
| `color.on-surface` | اللون | اللون الأساسي للنصوص والأيقونات على الأسطح | `--color-on-surface` |
| `color.on-surface-variant` | اللون | لون النصوص الثانوية والأيقونات الخافتة | `--color-on-surface-variant` |
| `color.border` | اللون | الحدود الهيكلية والفواصل | `--color-border` |
| `radius.sm` | الشكل | نصف قطر صغير لحقول الإدخال والرقائق ومربعات الاختيار | `--radius-sm` |
| `radius.md` | الشكل | نصف قطر متوسط للبطاقات ومربعات الحوار | `--radius-md` |
| `radius.full` | الشكل | نصف قطر دائري الحواف للمفاتيح وعناصر التحكم المقسَّمة | `--radius-full` |
| `space.2` | المسافات | حشوة عناصر مدمجة (8px) | `--space-2` |
| `space.4` | المسافات | حشوة حاويات قياسية (16px) | `--space-4` |
| `text.base` | الطباعة | حجم الخط القياسي للنص الأساسي (16px) | `--text-base` |
| `text.sm` | الطباعة | حجم الخط المدمج للنص الأساسي (14px) | `--text-sm` |
| `shadow.sm` | الارتفاع | ظل ساقط خفيف للحاويات | `--shadow-sm` |
| `shadow.md` | الارتفاع | ظل ساقط متوسط للبطاقات والطبقات العائمة | `--shadow-md` |

## تهيئة ارتباطات الرموز

غالبًا ما تستخدم أنظمة التصميم وأدوات الطرف الثالث تسلسلات هرمية مخصصة للتسمية. بدلاً من إعادة تسمية الرموز في ملفات التصدير الخاصة بأداة التصميم، يمكنك ربط مسارات الرموز الخارجية بفتحات نظام Aether في `src/styles/tokens.map.json`.

### ربط رموز التصميم الخارجية

يربط ملف `tokens.map.json` التالي مفاتيح نظام التصميم المخصص بفتحات رموز نظام Aether:

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.map.v1.json",
  "mappings": {
    "Global.Brand.Primary500": "color.primary",
    "Global.Brand.White": "color.on-primary",
    "Semantic.Light.Surface.Default": "color.surface",
    "Semantic.Light.Text.Primary": "color.on-surface",
    "Radius.Small": "radius.sm",
    "Radius.Medium": "radius.md",
    "Layout.Spacing.16": "space.4"
  }
}
```

أثناء الترجمة، يقرأ Aether ملف `tokens.map.json` ويحلّل كل فتحة من ملف `tokens.json` الخاص بك. وأي فتحة تُحذف من `tokens.map.json` تعود إلى قيمتها الافتراضية المدمجة.

### استيراد الرموز من الأدوات الخارجية

اتّبع هذه الخطوات لاستيراد الرموز من Figma (Tokens Studio) أو Style Dictionary أو Material Theme Builder:

1. صدِّر رموز التصميم من أداة التصميم كملف JSON.
2. انسخ الملف المصدَّر إلى `src/styles/tokens.json` في مشروع Aether الخاص بك.
3. حدِّث `src/styles/tokens.map.json` لربط مسارات الرموز المصدَّرة بفتحات نظام Aether.
4. شغِّل `bin/aether build` لإنشاء ملفات السمات المحدَّثة لجميع المنصات المستهدفة.

## مخرجات السمات متعددة المنصات

عند تشغيل `bin/aether build`، يحلّل المترجم ارتباطات الرموز وينشئ مخرجات السمات الخاصة بكل منصة:

```
src/styles/tokens.json + tokens.map.json
                  │
                  ▼
         bin/aether build
                  │
 ┌────────────────┼────────────────┬────────────────┐
 ▼                ▼                ▼                ▼
Web            Android            iOS             SDUI
tokens.css    AppTheme.kt    AppTheme.swift    tokens.json
```

* **الويب (`tokens.css`)**: يُصدر خصائص CSS المخصصة مع تجاوزات الوضع الداكن ووضع التباين العالي في `dist/_aether/styles/tokens.css`.
* **Android (`AppTheme.kt`)**: يُصدر مخطط ألوان وتهيئة خطوط `MaterialTheme` لـ Jetpack Compose.
* **iOS (`AppTheme.swift`)**: يُصدر تعريفات `Color` والرموز في SwiftUI التي تحلّل متغيرات الوضع الفاتح والداكن والتباين العالي.
* **واجهة المستخدم المدفوعة بالخادم (`tokens.json`)**: يُصدر حزمة JSON مدمجة تستخدمها تطبيقات الأجهزة الجوالة لتحديثات السمات عبر الهواء (OTA).

## تطبيق رموز التصميم في التخطيطات

يمكنك الإشارة إلى رموز التصميم في الأنماط السطرية أو المعدِّلات في JSX وCompose
وDart:

\=== "Compose"

```kotlin
Column(
  modifier = Modifier
    .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
    .padding(16.dp),
  verticalArrangement = Arrangement.spacedBy(4.dp),
) {
  Text(
    "Adaptive theme card",
    color = MaterialTheme.colorScheme.onSurface,
    fontWeight = FontWeight.Bold,
    fontSize = 16.sp,
  )
  Text(
    "Styling updates automatically when switching light, dark, and high-contrast modes.",
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    fontSize = 14.sp,
  )
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 4) {
  Text("Adaptive theme card")
    .font(.system(size: 16, weight: .bold))
    .foregroundStyle(AetherTheme.colors.text)
  Text("Styling updates automatically when switching light, dark, and high-contrast modes.")
    .font(.system(size: 14))
    .foregroundStyle(AetherTheme.colors.textMuted)
}
.padding(16)
.background(AetherTheme.colors.surface)
.cornerRadius(12)
.border(AetherTheme.colors.border, width: 1)
```

=== "JSX"

```jsx
<VStack
  style={{
    backgroundColor: "var(--color-surface)",
    padding: "var(--space-4)",
    borderRadius: "var(--radius-md)",
    border: "1px solid var(--color-border)",
    gap: "var(--space-1)",
  }}
>
  <Text
    style={{
      color: "var(--color-on-surface)",
      fontWeight: "bold",
      fontSize: 16,
    }}
  >
    Adaptive theme card
  </Text>
  <Text
    style={{
      color: "var(--color-on-surface-variant)",
      fontSize: 14,
    }}
  >
    Styling updates automatically when switching light, dark, and high-contrast modes.
  </Text>
</VStack>
```

\=== "Flutter"

```dart
final colors = Theme.of(context).colorScheme;
Container(
  padding: const EdgeInsets.all(16),
  decoration: BoxDecoration(
    color: colors.surface,
    borderRadius: BorderRadius.circular(12),
    border: Border.all(color: colors.outline, width: 1),
  ),
  child: Column(
    spacing: 4,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        'Adaptive theme card',
        style: TextStyle(
          color: colors.onSurface,
          fontWeight: FontWeight.bold,
          fontSize: 16,
        ),
      ),
      Text(
        'Styling updates automatically when switching light, dark, and high-contrast modes.',
        style: TextStyle(
          color: colors.onSurfaceVariant,
          fontSize: 14,
        ),
      ),
    ],
  ),
)
```

## تأليف أوراق أنماط CSS متعددة المنصات

بالإضافة إلى الأنماط السطرية، يمكنك تأليف أوراق أنماط مشتركة باستخدام CSS القياسي. يترجم مترجم CSS في Aether هذه القواعد إلى نماذج تنسيق أصلية في Jetpack Compose وSwiftUI على الأجهزة الجوالة، وإلى CSS محدد النطاق على الويب.

يلخّص الجدول التالي محددات CSS المدعومة عبر جميع المنصات:

| نوع المحدد | مثال على الصياغة | سلوك الترجمة |
| :--- | :--- | :--- |
| **محددات الفئات** | `.card { padding: 16px; }` | تُربط مباشرةً بتنسيق العرض الأصلي للعناصر التي لها `className` مطابق. |
| **محددات الفئات المركبة** | `.btn.primary { background: #1a73e8; }` | تدمج الأنماط للعناصر التي تصرّح عن كلتا الفئتين (`className="btn primary"`). |
| **حالات التفاعل** | `.card:hover`، `.btn:active`، `input:focus` | تُترجم إلى معالجات أصلية لحالات اللمس والتركيز والمؤشر في SwiftUI وJetpack Compose. |
| **محددات وسوم HTML** | `button`، `input`، `select`، `h1`–`h6`، `p`، `a`، `table` | تستهدف عناصر مكونات Aether الأساسية وعناصر الطباعة المطابقة. |
| **الإطارات المفتاحية والرسوم المتحركة** | `@keyframes spin { ... }`، `.animate-spin` | تُترجم إلى `rememberInfiniteTransition` في Jetpack Compose والرسوم المتحركة التصريحية في SwiftUI. |
| **مراجع رموز التصميم** | `var(--color-primary)`، `var(--space-4)` | تتحلل ديناميكيًا إلى رموز التصميم النشطة عبر الأوضاع الفاتحة والداكنة وعالية التباين. |

للاطّلاع على تفاصيل حول قيود محددات CSS على الأجهزة الجوالة وملفات تعريف المترجم، راجِع [التوافق مع React وCompose](compatibility).

## تطبيق سمة على تطبيقك باستخدام `theme.css`

تمنحك أوراق أنماط Aether البنية ورموز التصميم: التخطيط والطبقات المتراكبة
وإمكانية الوصول وأدوار الرموز التي تلوّن كل صيغة من صيغ المكونات. أمّا مظهر
عناصر التحكم فيأتي من سمة تطبيقك، `src/styles/theme.css`:

| الملف                    | الطبقة   | المحتوى                                |
| :----------------------- | :------- | :------------------------------------- |
| `src/styles/tokens.json` | `tokens` | رموز التصميم الخاصة بك (الألوان        |
:                          :          : والتباعد ونصف الأقطار والخطوط)         :
| `src/styles/theme.css`   | `theme`  | مظهر مكوناتك: أحجام الأزرار ومربعات    |
: (+ `theme.web.css`)      :          : الحقول وأشكال الشارات والرقائق والنصوص :
| `src/styles/global.css`  | `app`    | الفئات والشاشات الخاصة بتطبيقك         |
: (+ `global.web.css`)     :          :                                        :

يعثر المُجمِّع على `theme.css` اصطلاحيًا بجوار `global.css`، ويترجمه إلى طبقة
`theme` على Android وiOS وFlutter والويب (`@layer components, theme, app`).
تتجاوز قاعدة السمة بنية إطار العمل، وتتجاوز أي قاعدة في `global.css` السمة بصرف
النظر عن خصوصيتها. ينسخ الأمر `bin/aether init` سمة Aether الافتراضية
(`core/styles/aether-theme.css`) إلى التطبيقات الجديدة، ويمكنك تعديلها أو
استبدالها أو حذفها. ومن دون `theme.css` تحتفظ عناصر التحكم بمظهر منصتها
(Material 3 على Android وSwiftUI على iOS ومظهر المتصفح على الويب).

يتبع إطار موقع التوثيق المكتوب بـ markdown التقسيم نفسه: بنيته (الأشرطة والأعمدة
الجانبية والتمرير ونقاط التوقف) في `components`، ومظهره في `theme` بعد قواعد
سمتك، فلا تغيّر أحجام الأزرار والحقول في سمتك أحجام عناصر التحكم الخاصة بالإطار.
غيّر نمط الإطار من `global.css`.

### تغيير نمط الصيغ عبر الرموز

صيغة المكوّن دور رمزي وليست مظهرًا: يقرأ `.ae-button-primary` الرموز
`--button-primary-bg` و`--button-primary-fg` و`--button-primary-border`، التي
ترجع إلى الألوان الدلالية (`--color-primary` و`--color-on-primary`). وترجع
الأزرار التدميرية إلى `--color-error` و`--color-on-error`، وتقرأ الشارات
`--badge-<variant>-*` وتقرأ الرقائق `--chip-<variant>-*`. ترسم Android وiOS
وFlutter الصيغ نفسها من الرموز الدلالية نفسها، لذا يمكنك تغيير هوية العلامة
التجارية على كل المنصات بتعديلها في `tokens.json`:

```json
{
  "color": {
    "primary": { "$type": "color", "$value": "#7C3AED", "modes": { "dark": "#A78BFA" } },
    "error": { "$type": "color", "$value": "#E11D48", "modes": { "dark": "#FB7185" } }
  }
}
```

لمنح صيغة واحدة لونها الخاص من دون تغيير اللوحة الدلالية، عرِّف رموز دورها في
`tokens.json`. تقرؤها كل المنصات: الويب عبر سلسلة القيم الاحتياطية
`var(--button-secondary-bg, ...)`، وAndroid وiOS وFlutter عند رسم الصيغة.

```json
{
  "button": {
    "secondary": {
      "bg": { "$type": "color", "$value": "#EDE9FE", "modes": { "dark": "#2E1065" } },
      "fg": { "$type": "color", "$value": "#5B21B6", "modes": { "dark": "#DDD6FE" } }
    }
  }
}
```

لا تلوّن فئة صيغة في `theme.css` أو `global.css`
(`.ae-button-secondary { background-color: ... }`): فالويب وحده يقرأ تلك
القاعدة.
ينبّه المترجم إلى ذلك (`AE5009`) ويذكر رمز الدور الذي ينبغي تعريفه بدلًا منها.
