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
title: "واجهة CLI وMakefile"
layout: "default"
---

يوفّر Aether طريقتين لتشغيل مسارات عمل البناء والتحقق والتطوير: أهداف `Makefile`
للمهام الشائعة، وواجهة سطر الأوامر `bin/aether` للتحكم الدقيق في الخيارات وحلقات
التحقق الخاصة بالوكلاء وأتمتة التكامل المستمر (CI). وبالإضافة إلى ذلك، يقيس
الأمر `bin/aether inspect` أي نموذج واجهة مستخدم مصدَّر بصيغة PNG من وحدات
البكسل وحدها، حتى خارج مساحة عمل Aether.

## مرجع الأوامر

يسرد الجدول التالي اختصارات `Makefile` الأساسية وأوامر `bin/aether` المقابلة لها:

| المهمة        | اختصار         | أمر `bin/aether`                         | الوصف                                 |
:               : Makefile       :                                          :                                       :
| :------------ | :------------- | :--------------------------------------- | :------------------------------------ |
| **المساعدة    | `make` أو      | `bin/aether --help`                      | يعرض كتالوج الأوامر مصنّفًا حسب       |
: التفاعلية**   : `make help`    :                                          : الفئة.                                :
| **التشخيصات** | `make doctor`  | `bin/aether doctor [--quiet\|--fix]`     | يتحقق من مترجمات النظام وبيئات        |
:               :                :                                          : التشغيل وحِزم SDK للجوال، ويطبع أوامر :
:               :                :                                          : التثبيت الخاصة بنظام التشغيل.         :
| **الإعداد     | `make setup`   | `bin/aether setup`                       | يشغّل `doctor`، ويثبّت الاعتماديات    |
: المحلي**      :                :                                          : المحلية (`npm install`)، ويهيّئ       :
:               :                :                                          : `./gradlew`.                          :
| **خادم MCP**  |                | `bin/aether mcp`                         | يبدأ خادم Model Context Protocol عبر  |
:               :                :                                          : stdio ويعرض 11 أداة للتحقق من واجهة   :
:               :                :                                          : المستخدم وبنائها. راجع [خادم MCP      :
:               :                :                                          : والتحقق عبر CLI](mcp).                :
| **فحص النماذج |                | `bin/aether inspect <mock.png> [--scale  | يقيس نموذج واجهة مستخدم مصدَّرًا      |
: المرئية**     :                : auto|<n>] [--emit md,json,overlay]`      : (صورة PNG من Figma أو Sketch أو       :
:               :                :                                          : Penpot) ويُبلِغ عن شجرة التخطيط       :
:               :                :                                          : والألوان والخطوط والأصول وتغيرات      :
:               :                :                                          : الحالة. راجع [فحص النماذج             :
:               :                :                                          : المرئية](#inspect-ui-mocks).          :
| **إصلاح نتائج |                | `bin/aether fix --input                  | يطبّق التعديلات الحتمية التي يصفها    |
: المترجم**     :                : <f.kt|swift|tsx|dart> [--dry-run]        : المترجم عبر مصادر Compose وSwiftUI    :
:               :                : [--json]`                                : وJSX وFlutter ويعيد الترجمة. راجع     :
:               :                :                                          : [إصلاح نتائج                          :
:               :                :                                          : المترجم](#fix-compiler-findings).     :
| **المطابقة مع |                | `bin/aether fit --input                  | يضبط القيم الحرفية الرقمية للأنماط    |
: نموذج مرئي**  :                : <f.kt|swift|tsx|dart> --golden           : عبر الانحدار الإحداثي حتى تطابق       :
:               :                : <mock.png>`                              : الشاشة المعروضة النموذج المستهدف أو   :
:               :                :                                          : تجتاز تدقيقات التخطيط. راجع [مطابقة   :
:               :                :                                          : الأنماط الرقمية مع نموذج              :
:               :                :                                          : مرئي](#fit-numeric-styles-to-a-mock). :
| **الترجمة     | `make build`   | `bin/aether build [--platform <p>]       | يترجم مسارات Compose وSwiftUI وJSX    |
: والتجميع**    :                : [--app <d>] [--profile <p>] [--scripting : وFlutter وMarkdown إلى حِزم واجهة     :
:               :                : <s>]`                                    : مستخدم أصلية وحِزم ويب.               :
| **خادم        | `make dev`     | `bin/aether dev                          | يبدأ خادم التطوير المحلي على          |
: التطوير**     :                : [start|stop|restart|status]`             : `http\://localhost\:8080` مع إعادة    :
:               :                :                                          : التحميل الفوري وAether Studio.        :
| **خادم        | `make server`  | `bin/aether server                       | يشغّل خادم البث عبر HTTP وSSE للإنتاج |
: الإنتاج**     :                : [start|stop|restart|status]`             : دون مراقبات التطوير.                  :
| **سجلات وقت   |                | `bin/aether logs [-e] [-f]               | يبثّ سجلات وقت تشغيل العميل وأخطاء    |
: التشغيل**     :                : [--format=terminal|json|ai]`             : الموارد 404 ويستعلم عنها عبر          :
:               :                :                                          : **Android وiOS والويب وFlutter**.     :
| **تشغيل       | `make          | `bin/aether run android`                 | يبني تطبيق Android Compose ويشغّله    |
: Android**     : run-android`   :                                          : على جهاز متصل أو محاكي.               :
| **تشغيل iOS** | `make run-ios` | `bin/aether run ios`                     | يبني تطبيق iOS SwiftUI ويشغّله في     |
:               :                :                                          : محاكي iOS.                            :
| **مزامنة      | `make sync`    | `bin/aether sync`                        | يزامن الكود والأصول بين جهاز التطوير  |
: الجهاز**      :                :                                          : وجهاز فعلي أو محاكي.                  :
| **حزمة        | `make          | `bin/aether build --platform=android`    | يترجم التخطيطات ويجمّع ملف APK        |
: Android**     : build-android` :                                          : للتصحيح على Android                   :
:               :                :                                          : (`\:app\:assembleDebug`).             :
| **حزمة iOS**  | `make          | `bin/aether build --platform=ios`        | يترجم التخطيطات ويجمّع حزمة iOS       |
:               : build-ios`     :                                          : SwiftUI باستخدام SwiftPM.             :
| **حزمة        |                | `bin/aether build --platform=flutter`    | يترجم التخطيطات ويجهّز حزمة Flutter   |
: Flutter**     :                :                                          : (`flutter/pubspec.yaml`).             :
| **مجموعة      | `make test`    | `bin/aether test [web\|rust\|all]`       | يشغّل اختبارات عميل الويب، واختبارات  |
: الاختبارات**  :                :                                          : وحدات Rust، واختبارات تكافؤ التخطيط.  :
| **جودة        | `make lint` أو | `bin/aether lint` أو `bin/aether format` | يشغّل ESLint وClippy وPrettier        |
: الكود**       : `make format`  :                                          : و`cargo fmt` عبر مساحة العمل.         :
| **الترجمات**  |                | `bin/aether i18n                         | يستخرج مفاتيح الرسائل إلى كتالوجات،   |
:               :                : [extract|lint|gen-res]`                  : ويتحقق من اللغات المحلية، ويولّد كائن :
:               :                :                                          : `Res` ذا نوع محدد في Kotlin. راجع     :
:               :                :                                          : [التدويل](i18n#command-line-tools).   :
| **إنشاء هيكل  |                | `bin/aether init <project-name>          | ينشئ هيكل مشروع من القالب الأساسي     |
: تطبيق**       :                : [--dialect=compose|swiftui|jsx|flutter]` : بصيغ Compose أو SwiftUI أو JSX أو     :
:               :                :                                          : Flutter.                              :
| **ترحيل       |                | `bin/aether migrate <src>                | يرحّل شاشات Compose أو SwiftUI أو     |
: الشاشات**     :                : --from=compose|swiftui|react|flutter`    : React أو Flutter القائمة إلى مسارات   :
:               :                :                                          : Aether.                               :
| **تنظيف       | `make clean`   | `bin/aether clean [--app <dir>]`         | يزيل الدليل `dist/`، وذاكرات التخزين  |
: المخرجات**    :                :                                          : المؤقت للبناء، والملفات المؤقتة.      :

## خيارات البناء

مرِّر الخيارات إلى `bin/aether build` لتخصيص المنصة المستهدفة، وملف تعريف
المترجم، وأدلة المخرجات:

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Build for a static host that serves the app from a folder (see Production and CDN)
bin/aether build --mode production --base-path=/apps/demo --url-style=html

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Compile and stage a Flutter package
bin/aether build --platform flutter

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## بدء تشغيل خادم MCP (`bin/aether mcp`)

يبدأ الأمر `bin/aether mcp` خادم Model Context Protocol عبر `stdio` في Aether
بحيث تتمكن وكلاء البرمجة من ترجمة مسارات Aether وأسطح [A2UI](a2ui) وعرضها
وتدقيقها وإصلاحها تلقائيًا وحساب فروق البكسل دون الحاجة إلى Xcode أو Gradle أو
Android Studio أو متصفح.

```bash
# Start Aether's stdio MCP server directly
bin/aether mcp

# Register Aether's MCP server in Gemini CLI
gemini mcp add aether /path/to/aether_ux/bin/aether mcp
```

للاطلاع على ملفات الإعداد، ومرجع الأدوات الكامل، ومسارات عمل التحقق، راجع
[خادم MCP والتحقق عبر CLI](mcp).

## فحص النماذج المرئية {#inspect-ui-mocks}

يقيس الأمر `bin/aether inspect` نموذج واجهة مستخدم مصدَّرًا (مثل صورة PNG
مصدَّرة من Figma أو Sketch أو Penpot، أو لقطة شاشة) من وحدات البكسل وحدها
ويُبلِغ عما يلزم لتنفيذه: شجرة التخطيط (المكدسات، والحشو، والفجوات، والمحاذاة،
والعناصر المتكررة)، وتعبئات الأسطح، والتدرجات اللونية، وأنصاف أقطار الزوايا،
والحدود، والظلال، وأحجام النصوص وأوزانها وارتفاعات أسطرها وألوانها، ومواضع
الأصول، ومطابقات رموز التصميم، والتغيرات بين حالات التفاعل أو الإطارات
المتجاوبة. ولا يقرأ هذا الأمر مستندات Figma مباشرةً؛ لذا صدِّر الإطارات والأصول
أولاً.

```bash
# Markdown calibration on stdout plus annotated overlays in ./home@3x.inspect/
# (scale auto-detected from @2x/@3x suffixes, PNG DPI, or device widths)
bin/aether inspect exports/home@3x.png

# Explicit scale, assets, states, responsive variants, and design tokens
bin/aether inspect home.png --scale 2 --asset exports/icons/ \
  --state pressed=home_pressed.png --frame tablet=home_tablet.png \
  --tokens src/styles/tokens.json

# Also write the full MockIR JSON
bin/aether inspect home.png --emit md,json,overlay --out-dir home.inspect
```

بشكل افتراضي، يُصدر `bin/aether inspect` جدول المعايرة بصيغة Markdown والتراكبات
المرئية المشروحة معًا. ويمنح إقران القياسات المهيكلة بالتراكبات المرئية المرقّمة
بالمعرّفات وكلاء البرمجة أبعادًا هندسية دقيقة مع توضيح العنصر الذي ينتمي إليه كل
قياس.

يصف الجدول التالي كل تنسيق للمخرجات:

| المخرج               | الوصف                                                |
| :------------------- | :--------------------------------------------------- |
| **`md`** *(افتراضي)* | مستند Markdown محدد بميزانية رموز (`--budget         |
:                      : <tokens>`)\: أبعاد الإطار، وشجرة التخطيط مع          :
:                      : المعرّفات، وأدوار لوحة الألوان، وأنماط الخطوط،       :
:                      : والأصول، والحالات، وملاحظات الاستجابة، وحالات        :
:                      : الالتباس التي ينبغي حسمها صراحةً.                    :
| **`json`**           | مستند `MockIR` الكامل (`aether.mock_ir.v1`، ومخططه   |
:                      : في                                                   :
:                      : `tools/mock_inspect/schema/mock_ir.v1.schema.json`). :
| **`overlay`**        | الملفات `<frame>.annotated.png` (صناديق مسمّاة       |
:                      : بالمعرّفات)، و`<frame>.annotated.layout.png` (تظليل  :
:                      : الحشو والفجوات)، و`ids.json`، واقتصاصات مكبّرة       :
:                      : للأيقونات، و`<state>.annotated.png` لكل حالة.        :
:                      : العلامات الأرجوانية هي شروح توضيحية وليست جزءًا من   :
:                      : التصميم. يُصدَر افتراضيًا إلى جانب `md`.             :

## إصلاح نتائج المترجم {#fix-compiler-findings}

يطبّق الأمر `bin/aether fix` تعديلات حتمية تحافظ على الدلالات وتصفها تشخيصات
المترجم، ثم يعيد الترجمة جولةً بعد جولة. ويدعم صيغ التأليف الأربع جميعها—Compose
(`.kt`)، وSwiftUI (`.swift`)، وJSX (`.tsx` و`.jsx`)، وFlutter (`.dart`)—ولا
يحتفظ بالجولة إلا عندما تُنتج إعادة الترجمة عددًا أقل فعليًا من الملاحظات دون
استحداث أي أخطاء.

يلخّص الجدول التالي الملاحظات التي يصلحها `bin/aether fix` تلقائيًا:

| الملاحظة     | الصيغ                 | ما يكتبه `fix`                 |
| :----------- | :-------------------- | :----------------------------- |
| **`AE1001`** | JSX                   | يضيف محارف الهروب إلى نصوص JSX |
:              :                       : التي يتعذر على المحلّل قراءتها :
:              :                       : كترميز\: تصبح `x < 5` هي `x    :
:              :                       : {"<"} 5`، وتصبح `a -> b` هي `a :
:              :                       : -{">"} b`، وتصبح صيغ TeX       :
:              :                       : الرياضية مثل `$\frac{a}{b}$`   :
:              :                       : هي `{"$\\frac{a}{b}$"}`.       :
| **`AE1101`** | JSX                   | يضيف محارف الهروب إلى صيغ TeX  |
:              :                       : الرياضية التي تُحلَّل بوصفها   :
:              :                       : أقواس JSX (`$x^{2}$`) حتى      :
:              :                       : تُعرض كنص رياضي حرفي بدلاً من  :
:              :                       : `x2`.                          :
| **`AE1047`** | JSX                   | يضيف الاستيراد المفقود عندما   |
:              :                       : تصدّر وحدة مستوردة واحدة       :
:              :                       : بالضبط المكوّن، أو يزيل        :
:              :                       : العناصر الأساسية المدمجة       :
:              :                       : (`Chip` و`Icon`) من استيرادات  :
:              :                       : الوحدات التي لا تصدّرها.       :
| **`AE1066`** | JSX                   | يزيل السمات الزائدة على غرار   |
:              :                       : `size="default"` حتى يستخدم    :
:              :                       : العنصر الأساسي قيمته           :
:              :                       : الافتراضية بسلاسة.             :
| **`AE1093`** | Compose وSwiftUI وJSX | يستبدل متغيرات إطارات          |
:              : وFlutter              : الأيقونات أو تعبئتها الخاصة    :
:              :                       : بمنصة بعينها (مثل              :
:              :                       : `arrow.up.circle.fill` أو      :
:              :                       : `Icons.Filled.DeleteOutlined`) :
:              :                       : بمكافئاتها في الكتالوج متعدد   :
:              :                       : المنصات (`arrow.up`            :
:              :                       : و`Icons.Filled.Delete`).       :
| **`AE2002`** | Compose               | يزيل استيرادات المنصة غير      |
:              :                       : المستخدمة (مثل `import         :
:              :                       : android.graphics.Paint`) غير   :
:              :                       : المشار إليها في متن المكوّن.   :

```bash
# Repair findings in place across any dialect (keeps <file>.bak)
bin/aether fix --input src/HomeScreen.kt
bin/aether fix --input src/HomeScreen.swift
bin/aether fix --input src/HomeScreen.tsx
bin/aether fix --input lib/home_screen.dart

# Preview edits without modifying the file, or emit JSON for coding agents
bin/aether fix --input src/HomeScreen.tsx --dry-run
bin/aether fix --input src/HomeScreen.tsx --json
```

ينتهي الأمر `bin/aether fix` برمز الخروج `0` عندما يُترجَم الملف بنجاح بعد
الإصلاح، وبالرمز `2` عندما تتبقى ملاحظات تتطلب تقديرًا بشريًا أو من الوكيل.

## مطابقة الأنماط الرقمية مع نموذج مرئي {#fit-numeric-styles-to-a-mock}

يضبط الأمر `bin/aether fit` القيم الرقمية الحرفية للأنماط في مكوّن بامتداد `.kt`
أو `.swift` أو `.tsx` أو `.dart`—أحجام الخطوط، وارتفاعات الأسطر، والحشو،
والتباعد، والأبعاد، وأنصاف أقطار الزوايا—باستخدام الانحدار الإحداثي مقابل محرك
العرض Skia بلا واجهة رسومية حتى يطابق المخرج المعروض صورة PNG مستهدفة واحدة أو
أكثر. ولا يغيّر أبدًا بنية المكوّن أو النصوص أو الألوان أو منطق الأعمال. شغِّل
`bin/aether fix` أولاً حتى يُترجَم المكوّن دون أخطاء، ثم شغِّل `bin/aether fit`:

```bash
# Tune numeric literals in a component against a single exported mock (keeps <file>.bak)
bin/aether fit --input src/HomeScreen.kt --golden exports/home@3x.png

# Fit across multiple interaction states and use calibration hints from aether inspect
bin/aether fit --input src/HomeScreen.tsx \
  --golden exports/home.png \
  --golden exports/home_expanded.png \
  --calibration home.inspect/CALIBRATION.md \
  --target 92

# Score layout audit violations (overflow, clipping, overlap, tap targets) without a mock
bin/aether fit --input lib/home_screen.dart --audit --viewport 390x844

# Re-fit automatically whenever you save the file
bin/aether fit --input src/HomeScreen.swift --golden exports/home.png --watch
```

يتوفّر كل من `bin/aether fix` و`bin/aether fit` أيضًا لوكلاء البرمجة عبر
`bin/aether mcp` في صورة الأداتين `aether_fix` و`aether_fit`.

## بث سجلات وقت التشغيل (`bin/aether logs`)

يلتقط Aether أخطاء وحدة التحكم من جانب العميل، وإخفاقات الموارد 404، والأعطال
الأصلية عبر **Android وiOS والويب وFlutter** (بالإضافة إلى بيئات تشغيل سطح
المكتب الاختيارية)، ويعيد توجيهها إلى خادم التطوير. استخدم `bin/aether logs`
لفحص سجلات وقت التشغيل من الطرفية:

```bash
# View recent client and server logs
bin/aether logs

# Filter to errors and fatal exceptions only
bin/aether logs -e

# Stream incoming logs in real time as you interact with the app
bin/aether logs -f

# Filter by platform or subsystem
bin/aether logs --source android
bin/aether logs -s WebRuntime
bin/aether logs -s Network

# Search messages and stack traces with a regular expression
bin/aether logs -g "TypeError"

# Clear the server log buffer
bin/aether logs --clear

# Format recent runtime errors as a prompt for an AI coding assistant
bin/aether logs --format=ai
```

### تنسيقات المخرجات

يدعم الخيار `--format` ثلاثة أوضاع للمخرجات:

* **`terminal`** *(افتراضي)*: مخرجات سجل ملونة مع طوابع زمنية، وشارات خطورة، ومواقع في الكود المصدري (`--> file:line:col`).
*   **`json`**: مصفوفة JSON مهيكلة للنصوص البرمجية ومسارات التكامل المستمر (CI).
* **`ai`**: مطالبة مهيكلة تجمّع دفعات الأخطاء، وتصفّي الأخطاء القديمة من عمليات إعادة التحميل السابقة، وتتضمن مراجع أسطر الكود المصدري لتصحيح الأخطاء بالذكاء الاصطناعي.

## ضبط إعدادات تطبيقك

اضبط إعدادات تطبيقك في `aether_app_config.json` في جذر المشروع:

```json
{
  "name": "Aether",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager",
  "prefetch": "hover",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  },
  "server": {
    "host": "0.0.0.0",
    "port": 8080
  },
  "i18n": {
    "default_locale": "en",
    "supported_locales": ["en", "es", "ar", "ja"]
  }
}
```

تعلن كتلة `i18n` الاختيارية عن اللغات المحلية المدعومة في تطبيقك ودليل الكتالوج؛
راجع [التدويل](i18n#configuration) للتعرف على كل حقل. واحتفظ بإعدادات مضيف
الخادم والمنفذ وTLS في كتلة `server` حتى تربطها أداة CLI بحِزم العميل تلقائيًا
أثناء البناء.

## ضبط ملفات تعريف المترجم والبرمجة النصية

اضبط عتبات تشخيص المترجم، ومكتبات المكونات المحيطة، والبرمجة النصية من جانب
العميل، وتسليم أصول الويب في `aether_app_config.json`:

```json
{
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

يصف الجدول التالي إعدادات المترجم والتسليم هذه:

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: يحدد عتبات التشخيص. يتوقف `permissive` عند الأخطاء الفادحة فقط، ويتوقف `parity` عند التشخيصات الفادحة والأخطاء، ويتوقف `strict` عند أي خطأ أو تحذير.

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: وحدات يمكن لكل مسار استخدام مكوناتها المصدَّرة كوسوم دون استيرادها، وتُكتب من جذر المصدر (`./components/ui` و`@/components/ui`). تتقدم تصريحات الملف واستيراداته الخاصة، ويتطلب الاسم الذي تصدّره مكتبتان استيرادًا صريحًا. تقرأ المترجمات و`bin/aether fix` وأدوات MCP هذا الإعداد ما لم تُمرَّر قائمة صريحة (`--component-library` و`componentLibraries`).

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: عند الضبط على `disabled`، يزيل المترجم الإجراءات غير التصريحية (`AE2101`)، ويستبعد وحدات البرامج النصية (`AE2102`)، ويربط أهداف العميل الخفيفة دون محرك JavaScript المدمج.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: "يتحكم في تسليم CSS عند العرض من جانب الخادم (SSR): مضمّن عند البدء البارد مع تحميل مسبق في ذاكرة التخزين المؤقت في الخلفية، أو مضمّن دائمًا في HTML، أو مرتبط خارجيًا دائمًا."

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: "يتحكم في تسليم بيئة تشغيل JavaScript عند العرض من جانب الخادم (SSR): مضمّن عند البدء البارد مع `modulepreload` في الخلفية، أو مضمّن دائمًا في HTML، أو مرتبط خارجيًا دائمًا."
```

للحصول على تفاصيل حول ملفات تعريف المترجم وأهداف الجوال الخفيفة، راجع
[توافق اللغات](compatibility#compiler-profiles-and-lean-apps). وللتعرف على
استراتيجيات تضمين أصول الويب، راجع [بيئة تشغيل الويب](web).

## متغيرات البيئة

تتعرف أداة CLI على متغير البيئة التالي:

| المتغير | الافتراضي | الغرض |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | مسار مساحة العمل | المسار المطلق إلى الدليل الجذري لتثبيت Aether. |
