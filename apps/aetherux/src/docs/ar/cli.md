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

يوفر Aether طريقتين لتشغيل مسارات عمل البناء والتطوير: أهداف `Makefile` للمهام الشائعة، وواجهة سطر الأوامر `bin/aether` للتحكم الدقيق في الخيارات وأتمتة التكامل المستمر (CI).

## مرجع الأوامر

يسرد الجدول التالي اختصارات `Makefile` الأساسية وأوامر `bin/aether` المقابلة لها:

| المهمة        | اختصار         | أمر `bin/aether`              | الوصف                               |
:               : Makefile       :                               :                                     :
| :------------ | :------------- | :---------------------------- | :---------------------------------- |
| **المساعدة    | `make` أو      | `bin/aether --help`           | يعرض كتالوج الأوامر مصنّفًا حسب     |
: التفاعلية**   : `make help`    :                               : الفئة.                              :
| **التشخيصات** | `make doctor`  | `bin/aether doctor            | يتحقق من مترجمات النظام وبيئات      |
:               :                : [--quiet|--fix]`              : التشغيل وحِزم SDK للجوال، ويطبع     :
:               :                :                               : أوامر التثبيت الخاصة بنظام التشغيل. :
| **الإعداد     | `make setup`   | `bin/aether setup`            | يشغّل `doctor`، ويثبّت الاعتماديات  |
: المحلي**      :                :                               : المحلية (`npm install`)، ويهيّئ     :
:               :                :                               : `./gradlew`.                        :
| **الترجمة     | `make build`   | `bin/aether build [--platform | يترجم مسارات Compose وSwiftUI وJSX  |
: والتجميع**    :                : <p>] [--app <d>] [--profile   : وFlutter وMarkdown إلى حِزم واجهة   :
:               :                : <p>] [--scripting <s>]`       : مستخدم أصلية وحِزم ويب.             :
| **خادم        | `make dev`     | `bin/aether dev               | يبدأ خادم التطوير المحلي على        |
: التطوير**     :                : [start|stop|restart|status]`  : `http\://localhost\:8080` مع إعادة  :
:               :                :                               : التحميل الفوري وAether Studio.      :
| **خادم        | `make server`  | `bin/aether server            | يشغّل خادم البث عبر HTTP وSSE       |
: الإنتاج**     :                : [start|stop|restart|status]`  : للإنتاج دون مراقبات التطوير.        :
| **سجلات وقت   |                | `bin/aether logs [-e] [-f]    | يبثّ ويستعلم عن سجلات وقت تشغيل     |
: التشغيل**     :                : [--format=terminal|json|ai]`  : العميل وأخطاء الموارد 404 عبر الويب :
:               :                :                               : وAndroid وiOS.                      :
| **تشغيل       | `make          | `bin/aether run android`      | يبني ويشغّل تطبيق Android Compose   |
: Android**     : run-android`   :                               : على جهاز متصل أو محاكي.             :
| **تشغيل iOS** | `make run-ios` | `bin/aether run ios`          | يبني ويشغّل تطبيق iOS SwiftUI في    |
:               :                :                               : محاكي iOS.                          :
| **مزامنة      | `make sync`    | `bin/aether sync`             | يزامن الكود والأصول بين جهاز        |
: الجهاز**      :                :                               : التطوير وجهاز حقيقي أو محاكي.       :
| **حزمة        | `make          | `bin/aether build             | يترجم التخطيطات ويجمّع ملف APK      |
: Android**     : build-android` : --platform=android`           : للتصحيح على Android                 :
:               :                :                               : (`\:app\:assembleDebug`).           :
| **حزمة iOS**  | `make          | `bin/aether build             | يترجم التخطيطات ويجمّع حزمة iOS     |
:               : build-ios`     : --platform=ios`               : SwiftUI باستخدام SwiftPM.           :
| **مجموعة      | `make test`    | `bin/aether test              | يشغّل اختبارات عميل الويب،          |
: الاختبارات**  :                : [web|rust|all]`               : واختبارات وحدات Rust، واختبارات     :
:               :                :                               : تكافؤ التخطيط.                      :
| **جودة        | `make lint` أو | `bin/aether lint` أو          | يشغّل ESLint وClippy وPrettier      |
: الكود**       : `make format`  : `bin/aether format`           : و`cargo fmt` عبر مساحة العمل.       :
| **الترجمات**  |                | `bin/aether i18n              | يستخرج مفاتيح الرسائل إلى كتالوجات، |
:               :                : [extract|lint|gen-res]`       : ويتحقق من اللغات، ويولّد كائن `Res` :
:               :                :                               : ذا نوع محدد في Kotlin. راجع         :
:               :                :                               : [التدويل](i18n#command-line-tools). :
| **إنشاء هيكل  |                | `bin/aether init              | ينشئ هيكل مشروع جديد من القالب      |
: تطبيق**       :                : <project-name> [--dialect=com : القياسي (`compose` افتراضيًا، أو    :
:               :                : pose|swiftui|jsx|flutter]`    : `swiftui` / `jsx` / `flutter`).     :
| **ترحيل       |                | `bin/aether migrate <src>     | يرحّل شاشات Compose أو SwiftUI أو   |
: الشاشات**     :                : --from=compose|swiftui|react| : React أو Flutter الحالية إلى مسارات :
:               :                : flutter`                      : Aether.                             :
| **تنظيف       | `make clean`   | `bin/aether clean [--app      | يزيل الدليل `dist/`، وذاكرات        |
: المخرجات**    :                : <dir>]`                       : التخزين المؤقت للبناء، والملفات     :
:               :                :                               : المؤقتة.                            :

## خيارات البناء

مرّر الخيارات إلى `bin/aether build` لتخصيص المنصة المستهدفة، وملف تعريف المترجم، وأدلة المخرجات:

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## تسجيل وقت التشغيل (`bin/aether logs`)

يلتقط Aether أخطاء وحدة التحكم من جانب العميل، وإخفاقات الموارد 404، والأعطال الأصلية عبر الويب وAndroid وiOS، ويعيد توجيهها إلى خادم التطوير. استخدم `bin/aether logs` لفحص سجلات وقت التشغيل من الطرفية:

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
* **`json`**: مصفوفة JSON مهيكلة للبرامج النصية ومسارات CI.
* **`ai`**: مطالبة مهيكلة تجمّع دفعات الأخطاء، وتصفّي الأخطاء القديمة من عمليات إعادة التحميل السابقة، وتتضمن مراجع أسطر الكود المصدري لتصحيح الأخطاء بالذكاء الاصطناعي.

## الإصلاح والمطابقة

يعدّل أمران المكوّن نيابةً عنك، ولا يحتاج أيٌّ منهما إلى جولة تأليف أخرى.

يطبّق `bin/aether fix` التعديلات التي تحملها نتائج المترجم نفسها، ثم يعيد
الترجمة جولةً بعد جولة. لا تحمل النتيجة تعديلًا إلا إذا كان تطبيقه لا يمكن أن
يغيّر ما قصدته، ولا تُعتمد الجولة التي تجعل الترجمة أسوأ:

| النتيجة  | ما يكتبه `fix`                                                    |
| :------- | :---------------------------------------------------------------- |
| `AE1001` | نص JSX لا يستطيع المحلّل قراءته، يُحفظ نصًّا: يصبح `x < 5` هو `x  |
:          : {"<"} 5`، ويصبح `a -> b` هو `a -{">"} b`، وتصبح صيغ TeX مثل       :
:          : `$\frac{a}{b}$` هي `{"$\\frac{a}{b}$"}`.                          :
| `AE1101` | صيغ TeX التي تُحلَّل لكنها تُعرض خطأً (`$x^{2}$` تُعرض `x2`)،     |
:          : تُحفظ نصًّا بالطريقة نفسها.                                       :
| `AE1047` | الاستيراد المفقود لمكوّن يستخدمه الملف، عندما تصدّره وحدة مستوردة |
:          : واحدة فقط؛ أو حذف مكوّن مدمج (`Chip` و`Icon`) من استيراد وحدة لا  :
:          : تصدّره.                                                           :
| `AE1066` | حذف `size="default"` وما شابهه: من دون السمة يستخدم العنصر        |
:          : الأساسي قيمته الافتراضية.                                         :

```bash
bin/aether fix --input src/Home.tsx            # يكتب النتيجة ويحتفظ بـ src/Home.tsx.bak
bin/aether fix --input src/Home.tsx --dry-run  # يعرض التقرير دون كتابة
bin/aether fix --input src/Home.tsx --json     # تقرير قابل للقراءة آليًّا للوكلاء
```

ينتهي بالرمز `0` عندما يُترجم الملف بعد ذلك، وبالرمز `2` عندما تبقى نتائج تحتاج
إلى شخص. يعدّل `fix` مصادر `.tsx` و`.jsx`؛ ولا يدعم Kotlin وDart بعد.

يضبط `bin/aether fit` القيم الرقمية للأنماط في مكوّن `.tsx` أو `.kt` أو `.dart`
(أحجام الخطوط وارتفاعات الأسطر والتباعد والأحجام وأنصاف أقطار الزوايا) حتى يطابق
عرضه صورة PNG واحدة أو أكثر للتصميم. ولا يغيّر البنية أو النص أو الألوان أو
المنطق أبدًا. شغّل `fix` أولًا ليُترجم المكوّن، ثم `fit`.

يوفّر خادم MCP (`bin/aether mcp`) كليهما في صورة الأداتين `aether_fix`
و`aether_fit`.

## إعدادات التطبيق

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
    "supported_locales": ["en", "es", "ar"]
  }
}
```

يعلن قسم `i18n` الاختياري عن اللغات المدعومة في تطبيقك ودليل الكتالوج. راجع [التدويل](i18n#configuration) للحصول على تفاصيل حول كل حقل.

احتفظ بإعدادات مضيف الخادم والمنفذ وTLS في قسم `server` داخل `aether_app_config.json`. تربط أداة CLI هذه الإعدادات تلقائيًا بحِزم العميل أثناء عملية البناء.

## ملفات تعريف المترجم والبرمجة النصية

اضبط عتبات تشخيص المترجم، والبرمجة النصية من جانب العميل، وتسليم أصول الويب في `aether_app_config.json`:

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
  description: وحدات يمكن لأي مسار استخدام مكوّناتها المُصدَّرة وسومًا دون استيرادها، وتُكتب من جذر المصدر (`./components/ui` و`@/components/ui`). تتقدّم تعريفات الملف واستيراداته الخاصة، ويحتاج الاسم الذي تصدّره مكتبتان إلى استيراد. تقرأ المترجمات و`bin/aether fix` وأدوات MCP هذه القيمة ما لم تُعطَ قائمتها الخاصة (`--component-library` و`componentLibraries`).

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: عند الضبط على `disabled`، يزيل المترجم الإجراءات غير التصريحية (`AE2101`)، ويستبعد وحدات البرامج النصية (`AE2102`)، ويربط أهداف العميل الخفيفة بدون محرك JavaScript المدمج.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: "يتحكم في تسليم CSS عند العرض من جانب الخادم (SSR): مضمّن عند البدء البارد مع تحميل مسبق في ذاكرة التخزين المؤقت في الخلفية، أو مضمّن دائمًا في HTML، أو مرتبط خارجيًا دائمًا."

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: "يتحكم في تسليم بيئة تشغيل JavaScript عند العرض من جانب الخادم (SSR): مضمّن عند البدء البارد مع `modulepreload` في الخلفية، أو مضمّن دائمًا في HTML، أو مرتبط خارجيًا دائمًا."
```

للحصول على تفاصيل حول ملفات تعريف المترجم وأهداف الجوال الخفيفة، راجع [التوافق مع React وCompose](compatibility#compiler-profiles-and-lean-apps). وللتعرف على استراتيجيات تضمين أصول الويب، راجع [بيئة تشغيل الويب](web).

## متغيرات البيئة

تتعرف واجهة سطر الأوامر (CLI) على متغير البيئة التالي:

| المتغير | الافتراضي | الغرض |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | مسار مساحة العمل | المسار المطلق إلى الدليل الجذري لتثبيت Aether. |
