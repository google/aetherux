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
title: "التوافق مع React وCompose"
layout: "default"
---

يترجم Aether الكود المصدري لواجهة المستخدم التصريحية إلى تخطيطات متعددة المنصات
دون الحاجة إلى محرك JavaScript من جانب العميل للمكونات والحالة القياسية. يمكنك
تكوين ملفات تعريف المترجم لفرض صرامة التشخيص، وتعطيل البرمجة النصية لإنتاج
تطبيقات خفيفة، واستخدام أنماط Compose وSwiftUI وHTML/React وFlutter/Dart
القياسية التي تُخفَّض مباشرةً إلى التمثيل الوسيط لـ Aether.

للحصول على معلومات حول كتابة أوراق الأنماط ورموز التصميم، راجع [رموز التصميم والسمات](theming).

## ملفات تعريف المترجم

يوفر Aether ثلاثة ملفات تعريف للمترجم للموازنة بين النمذجة الأولية المحلية السريعة والتحقق الصارم في مسارات التكامل المستمر (CI) للإنتاج.

كوِّن ملف تعريف المترجم في `aether_app_config.json` ضمن المفتاح `compiler`، أو مرِّر الخيار `--profile` إلى `bin/aether build`:

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  }
}
```

يوضّح الجدول التالي كل ملف تعريف للمترجم:

| ملف التعريف | السلوك | حالة الاستخدام الموصى بها |
| :--- | :--- | :--- |
| **`permissive`** | يوقف الترجمة فقط عند الأخطاء الفادحة (`FATAL`). أخطاء التشخيص القياسية (مثل `AE2101` و`AE2102`) والتحذيرات لا توقف عملية البناء. | النمذجة الأولية السريعة، وإعادة الهيكلة الاستكشافية، والتجارب المحلية. |
| **`parity`** *(افتراضي)* | يوقف الترجمة في حال حدوث أي خطأ فادح أو خطأ ترجمة قياسي (`total_errors > 0`). التحذيرات لا توقف عملية البناء. | التطوير المحلي القياسي واختبار الميزات. |
| **`strict`** | يوقف الترجمة في حال حدوث أي خطأ أو تحذير (`total_errors > 0 || total_warnings > 0`). | إصدارات الإطلاق للإنتاج وبوابات الجودة في CI. |

## البرمجة النصية والتطبيقات الخفيفة

بشكل افتراضي، يفعّل Aether البرمجة النصية للعميل، مما يضمّن محرك Boa JavaScript على منصات الجوال لتنفيذ الإغلاقات (Closures) الأمرية والنصوص البرمجية المرافقة. إذا كان تطبيقك يستخدم فقط واجهة مستخدم تصريحية وإجراءات حالة مدمجة، فيمكنك تعطيل البرمجة النصية لإنشاء حزم عميل خفيفة.

كوِّن إعداد `scripting` في `aether_app_config.json`:

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled"
}
```

يمكنك أيضًا تجاوز إعداد البرمجة النصية من سطر الأوامر:

```bash
bin/aether build --scripting disabled
```

على نظام Android، يقوم الأمر `bin/aether build --platform=android` بعد ذلك ببناء وتجهيز المكتبة الأساسية الخفيفة، التي تستبعد محرك Boa.

### تقليم الإجراءات

عند تعطيل البرمجة النصية، يحلل المترجم جميع معالجات الأحداث والإيماءات:

* **الإجراءات التصريحية**: المعالجات التي تُخفَّض إلى أوامر AST تصريحية (مثل `SetState` أو `ToggleState` أو `Navigate` أو `Back` أو `OpenUrl` أو `Parallel`) تستمر في التنفيذ بشكل أصلي على Android وiOS والويب.
* **الإجراءات غير التصريحية**: المعالجات التي تحتوي على إغلاقات JavaScript أمرية لا يمكن خفضها إلى أوامر AST تصريحية يتم تقليمها من خريطة `node.actions` المترجمة. يمنع التقليم مستمعي اللمس على الجوال وأدوات التعرف على الإيماءات وتأثيرات التموج الحركية من الارتباط بالعقد غير الوظيفية.

عندما يقلّم المترجم إجراءً، فإنه يُصدر التشخيص `AE2101` (`Severity: Error`).

### استبعاد وحدة النصوص البرمجية

عند تعطيل البرمجة النصية، يستبعد المترجم كود البايت المترجم `script_module` والسلاسل المصدرية من حزمة العميل، مما يقلل من حجم الحزمة واستهلاك الذاكرة.

عندما يستبعد المترجم وحدة نصوص برمجية، فإنه يُصدر التشخيص `AE2102` (`Severity: Error`).

### تقليل حجم العميل

يؤدي تعطيل البرمجة النصية عبر تطبيقك إلى تقليل حجم الملف الثنائي للعميل بطريقتين:

1. **الاستبعاد وقت الترجمة**: يتم تعطيل تنفيذ البرمجة النصية أثناء الترجمة، مما ينتج عنه بناء خفيف بدون العبء الإضافي لمحرك النصوص البرمجية.
2. **أهداف أصلية خفيفة**: ترتبط بيئات تشغيل الجوال بالمكتبة الأساسية الخفيفة على Android وiOS، مما يوفر عدة ميغابايتات من حجم الحزمة.

## تشخيصات المترجم للتطبيقات الخفيفة

يسرد الجدول التالي التشخيصات الصادرة عند البناء مع تعطيل البرمجة النصية:

| الرمز | الخطورة | الوصف | الحل |
| :--- | :--- | :--- | :--- |
| **`AE2101`** | `Error` | تم استبعاد الإجراء لأن المعالج لا يمكن خفضه إلى أوامر AST تصريحية والبرمجة النصية معطلة. | أعد كتابة معالج الحدث باستخدام إجراءات تصريحية (مثل `onTap={() => setCount(c => c + 1)}` أو `onClick={() => Aether.navigate("/home")}`)، أو اضبط `"scripting": "enabled"` في `aether_app_config.json`. |
| **`AE2102`** | `Error` | تم استبعاد الدالة المساعدة من وحدة النصوص البرمجية للشاشة لأن البرمجة النصية معطلة. | استبدل الدالة المساعدة بأوامر وتعبيرات تصريحية، أو اضبط `"scripting": "enabled"` في `aether_app_config.json`. |

في الوضع `permissive`، تنجح الترجمة على الرغم من أخطاء `AE2101` أو `AE2102`. وفي ملفي التعريف `parity` و`strict`، توقف هذه الأخطاء عملية الترجمة لمنع الفقدان غير المقصود للميزات.

لا تؤثر موثوقية المسار في ما إذا كان يتم إصدار وحدة نصوص برمجية: فعند تفعيل البرمجة النصية، يرسل المسار غير الموثوق خارج `sandbox.trusted_routes` نفس وحدة النصوص البرمجية التي يرسلها المسار الموثوق. وتحدد بيئة تشغيل العميل مكان تنفيذ ذلك النص البرمجي—بصلاحيات المضيف للمسار الموثوق، أو داخل بيئة العزل (محرك Boa على الجوال، أو إطار iframe ذي أصل `null` على الويب) للمسار غير الموثوق. وبالنسبة إلى المسارات غير الموثوقة، يفرض المترجم أيضًا حدًا أقصى يبلغ ثمانية أوامر لكل مشغّل حدث (`AE1040`).

## الأسماء البديلة لعناصر HTML

عندما تكتب عناصر HTML قياسية في JSX، يخفّضها المترجم إلى عناصر أساسية متعددة المنصات مع الحفاظ على وسوم HTML الدلالية الخاصة بها من أجل SSR للويب وإمكانية الوصول:

| عنصر HTML | سلوك المترجم | النهج الموصى به |
| :--- | :--- | :--- |
| `<div>`, `<section>`, `<main>`, `<article>`, `<header>`, `<footer>`, `<nav>`, `<aside>`, `<form>` | يُخفَّض إلى `<Box>` (يضبط `role="form"` على `<form>` وينشر إجراءات الإرسال إلى العناصر الفرعية `<button type="submit">`). | استخدم `<Box>` أو `<Stack>` أو حاويات HTML الدلالية مباشرةً. |
| `<span>`, `<label>`, `<p>` | يُخفَّض إلى `<Text>` مع الحفاظ على دلالات العنصر السطري `<span>` مقابل عنصر الكتلة `<p>`. | استخدم `<Text>` أو `<span>` أو `<p>` مباشرةً. |
| `<h1>` إلى `<h6>` | يُخفَّض إلى `<Text>` مع ضبط `a11yHeadingLevel` على القيم من `1` إلى `6`. | استخدم `<h1>`–`<h6>` أو `<Text a11yHeadingLevel={1}>`. |
| `<button>`, `<input type="button">`, `<input type="submit">` | يُخفَّض إلى `<Button>` (يرث إجراء `<form onSubmit>` المحيط إذا كان `type="submit"`). | استخدم `<Button>` أو `<button>` مباشرةً. |
| `<a href="...">`, `<Link href="...">`, `<Link to="...">` | يُخفَّض إلى عقدة رابط تفاعلي مع `Navigate` للمسارات الداخلية أو `OpenUrl` لعناوين URL الخارجية. | استخدم `<Link href="...">` أو `<a href="...">`. |
| `<img>`, `<input type="image">` | يُخفَّض إلى `<Image>` (يحافظ على `src` و`srcSet` و`alt` و`loading` و`decoding` و`fetchPriority` و`crossOrigin` و`referrerPolicy`). | استخدم `<Image src="..." />` أو `<img>`. راجع [الصور والفيديو والصوت](media). |
| `<video>` | يُخفَّض إلى `<Video>` (يحافظ على `src` و`poster` و`controls` و`autoPlay` و`loop` و`muted` و`playsInline` و`preload` و`crossOrigin`). | استخدم `<Video src="..." />` أو `<video>`. راجع [الصور والفيديو والصوت](media). |
| `<audio>` | يُخفَّض إلى `<Audio>` (يحافظ على `src` و`controls` و`autoPlay` و`loop` و`muted` و`preload` و`crossOrigin`). | استخدم `<Audio src="..." />` أو `<audio>`. راجع [الصور والفيديو والصوت](media). |
| `<iframe>` | يُخفَّض إلى عرض ويب معزول `<HTML>` (يحافظ على `srcDoc` أو `src` و`sandbox` و`title`). | استخدم `<HTML sourceHTML="..." />` أو `<iframe>`. راجع [عناصر HTML المعزولة وعروض الويب](webviews). |
| `<canvas>` | يُخفَّض إلى سطح `<Canvas>` ثنائي الأبعاد عند توفير `onDraw` / `draw`، أو منفذ عرض لوحة رسم أصلية. | استخدم `<svg>` أو `<canvas onDraw={...} />`. راجع [رسومات SVG وCanvas](graphics). |
| `<input>`, `<input type="text">`, `<textarea>` | يُخفَّض إلى `<Input>` / `<TextArea>`. | استخدم `<Input>` أو `<input>` مباشرةً. |
| `<input type="checkbox">` | يُخفَّض إلى `<Checkbox>`. | استخدم `<Checkbox>` أو `<input type="checkbox">`. |
| `<input type="radio">` | يُخفَّض إلى `<RadioButton>`. | استخدم `<RadioButton>` أو `<input type="radio">`. |
| `<select>` | يُخفَّض إلى `<Picker>`. | استخدم `<Picker>` أو `<select>`. |
| `<input type="date">` | يُخفَّض إلى `<DatePicker>`. | استخدم `<DatePicker>` أو `<input type="date">`. |
| `<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>`, `<caption>`, `<colgroup>`, `<col>` | يُخفَّض إلى حاويات وخلايا جدول منظَّمة مع `a11yRole` (`row` و`columnheader` و`rowheader` و`cell` و`caption`) وبيانات وصفية لـ `colSpan` / `rowSpan`. | استخدم `<Table>` أو `<TableRow>` أو `<TableHeader>` أو `<TableCell>` أو عناصر HTML `<table>` القياسية. |

## الأسماء البديلة لسمات HTML والويب

يطبع المترجم سمات الويب الشائعة وخصائص ARIA إلى خصائص عقد متعددة المنصات:

| سمة الويب | سلوك المترجم | النهج الموصى به |
| :--- | :--- | :--- |
| `onClick={...}` | يُخفَّض إلى مشغّل اللمس/النقر الأساسي (`onPress` / `onTap`). | استخدم `onClick={...}` أو `onPress={...}` أو `onTap={...}`. |
| `class="..."` | يُطبَّع إلى `className`. | استخدم `className="..."`. |
| `colSpan={...}` / `colspan="..."` | يضبط امتداد أعمدة الخلية (`Modifier.colSpan(n)` في Kotlin). | استخدم `colSpan` أو `Modifier.colSpan(n)`. |
| `rowSpan={...}` / `rowspan="..."` | يضبط امتداد صفوف الخلية (`Modifier.rowSpan(n)` في Kotlin). | استخدم `rowSpan` أو `Modifier.rowSpan(n)`. |
| `scope="col\|row"` | يضبط `scope` ويعيّن `a11yRole="columnheader"` أو `"rowheader"`. | استخدم `scope="col"` أو `Modifier.tableScope("col")`. |
| `aria-label="..."`, `alt="..."` | يُخفَّض إلى `a11yLabel`. | استخدم `a11yLabel="..."` أو `alt="..."`. |
| `role="..."` | يُخفَّض إلى `a11yRole`. | استخدم `a11yRole="..."` أو `role="..."`. |
| `aria-hidden={true}` | يُخفَّض إلى `a11yHidden`. | استخدم `a11yHidden={true}`. |
| `aria-description="..."`, `aria-describedby="..."` | يُخفَّض إلى `a11yHint`. | استخدم `a11yHint="..."`. |
| `aria-level="..."` | يُخفَّض إلى `a11yHeadingLevel`. | استخدم `a11yHeadingLevel={...}`. |
| `style={{ flexDirection: "row" }}` | يُخفَّض إلى تخطيط مكدس أفقي (`direction="horizontal"`). | استخدم `<Stack direction="horizontal">` أو `<HStack>`. |
| `style={{ cornerRadius: ... }}` | يُطبَّع إلى `borderRadius`. | استخدم `borderRadius`. |
| `lang="..."` / `lang={...}` | يضبط `language_tag` للعقدة (عندما يكون قيمة حرفية) أو ربط الحالة `lang`، ويضبط `locale` الافتراضي لاستدعاءات المنسقات (`formatNumber` و`formatDateTime` و`formatRelativeTime` و`formatList` و`Intl.*`) في الشجرة الفرعية. | يتجاوز الخيار `locale` الصريح في استدعاء المنسق نطاق `lang` الموروث؛ وتمرير خيارات وقت التشغيل داخل نطاق `lang` يُصدر التحذير `AE2504`. |

## الخطافات (Hooks) المدعومة

يخفّض مترجم JSX خطافات React وAether القياسية وقت الترجمة:

| الخطاف (Hook) | سلوك المترجم | النهج الموصى به |
| :--- | :--- | :--- |
| `useRouter` | يُرجع `{ push, replace, back, prefetch }`. | استخدم `router.push()` أو `Aether.navigate()`. |
| `useNavigate` | يُرجع دالة قابلة للاستدعاء `navigate(to, { replace })` مع دعم `-1` للرجوع. | استخدم `useNavigate()` أو `Aether.navigate()`. |
| `useEffect`, `useLayoutEffect` | يُخفَّض `useEffect(fn, [])` إلى إجراءات `onAppear` و`onDisappear` على العقدة المالكة (`AE1027`)، ويعمل بعد التركيب على كل منصة؛ وتصبح دالة التنظيف المُرجعة معالج `onDisappear`. مصفوفات الاعتماديات غير الفارغة تُصدر `AE1002`. وأي استدعاء خطاف كان سيبقى في وحدة النصوص البرمجية يُصدر `AE2107` ويتم استبعاده. | فضّل مشغّلات دورة الحياة التصريحية (`onAppear` و`onDisappear` و`onChange`) أو `useQuery` / `useEntitySet`. |
| `useMemo` | يفك تغليف `useMemo(() => expr, deps)` (بما في ذلك كتل الكود التي تحتوي على إعلانات `const`) وقت الترجمة إلى ربط CEL تفاعلي. | استخدم التعبيرات القياسية أو `useMemo`. |
| `useCallback` | يفك تغليف `useCallback(fn, deps)` وقت الترجمة حتى تُخفَّض معالجات الأحداث (`onClick={handleSave}`) مباشرةً إلى أوامر AST تصريحية. | مرِّر دوال رد النداء (Callbacks) أو معالجات `useCallback` مباشرةً. |
| `useRef` | يُربط بمفاتيح هوية العناصر (`id`). | استخدم خصائص `id` للمكونات أو متغيرات الحالة. |
| `useId` | ينشئ معرّف سلسلة نصية حتميًا وقت الترجمة. | استخدم معرّفات نصية دلالية (مثل `id="pricing"`) أو `useId()`. |

## أنماط المكونات وتدفق التحكم المدعومة

يخفّض المترجم إعلانات مكونات React وحراس تدفق التحكم وأنماط تمرير الخصائص وقت الترجمة:

| النمط                   | سلوك المترجم            | ملاحظات                  |
| :---------------------- | :---------------------- | :----------------------- |
| `function Comp(props)   | تُضمَّن مباشرةً في      | يدعم القيم الافتراضية    |
: {}` و`const Comp =      : مواقع الاستدعاء عبر     : للمعاملات وتفكيك البنية  :
: (props) => ...`         : حدود الوحدات والملفات   : المتداخل واستدعاءات دوال :
:                         : (`export const`         : عرض JSX المساعدة في موضع :
:                         : و`export default`)، أو  : الأبناء                  :
:                         : متداخلة داخل جسم مكون   : (`{renderChip(x)}`).     :
:                         : آخر مع التقاط النطاق    : تُصدر روابط المكونات     :
:                         : المعجمي وحالة مستقلة    : القابلة للتغيير `let` /  :
:                         : لكل نسخة.               : `var` الخطأ `AE1047`.    :
| `React.memo(Comp)`      | يُفك تغليفها بشفافية    | يربط المعامل الثاني      |
: و`forwardRef((props,    : وقت الترجمة.            : `ref` في `forwardRef`    :
: ref) => ...)`           :                         : سمة `ref={...}` الخاصة   :
:                         :                         : بالمستدعي.               :
| حراس الإرجاع المبكر     | يركّب حراس              | الشروط المنطقية أو       |
: `if` / `else` (`if      : `render_condition`      : الحرفية المعروفة سكونيًا :
: (loading) return        : حصرية متبادلة عبر       : تقلّم الفروع الميتة وقت  :
: <Spinner />;`)          : الفروع المُرجعة.        : الترجمة.                 :
| `switch (disc) { case   | يركّب حراس مساواة وحراس | يدعم السقوط المتتالي     |
: ...\: return <View />;  : احتياطية لكل حالة تُرجع : لعدة حالات (Fallthrough) :
: }`                      : قيمة.                   : إلى تعليمة `return`      :
:                         :                         : مشتركة.                  :
| تفكيك بقية الخصائص      | يوسّع خرائط الخصائص     | السمات الصريحة المكتوبة  |
: (`const { a, ...rest    : المعروفة سكونيًا        : بعد `{...rest}` تتجاوز   :
: } = props`) ونشر JSX    : والممرَّرة على كل من    : المفاتيح المنشورة        :
: (`<Box {...rest} />`)   : المكونات المخصّصة       : السابقة؛ وتُدمج كائنات   :
:                         : وعناصر المضيف الأصلية.  : `style` بترتيب الكود     :
:                         :                         : المصدري.                 :
| مكون ممرَّر كخاصية      | يضمّن المكون المشار     | العامل الثلاثي بين       |
: (`<Icon />` حيث `Icon`  : إليه مباشرةً، سواء تم   : مكونين يعرض كليهما خلف   :
: هو خاصية أو متغير محلي) : تمريره أو إعادة توجيهه  : حراس `render_condition`؛ :
:                         : أو تعيينه كقيمة         : والقيمة التي ليست مكونًا :
:                         : افتراضية.               : تُصدر `AE1047`.          :
| خرائط ومصفوفات بحث JSX  | يخفّض جداول             | يدعم المفاتيح الحرفية    |
: الثابتة (`{VIEWS[tab]   : الكائنات/المصفوفات      : النصية والرقمية وإسقاطات :
: ?? <Fallback />}`)      : `const` لعناصر JSX إلى  : عناصر المصفوفات          :
:                         : فروع `render_condition` : (`STEPS[i].panel`)       :
:                         : حصرية متبادلة.          : والبدائل الاحتياطية      :
:                         :                         : الاختيارية `??` / `||`   :
:                         :                         : لعناصر JSX.              :

استدعِ الخطافات (Hooks) دائمًا في أعلى جسم المكوّن قبل أي تعليمة `return` مبكرة. يؤدي استدعاء خطاف بعد شرط حراسة للإرجاع المبكر إلى إصدار التحذير `AE1071`، ويؤدي التصريح عن خطاف داخل فرع إرجاع شرطي إلى إصدار الخطأ `AE1071`.

```jsx
import { memo, forwardRef } from "react";

// React.memo and forwardRef wrappers are unwrapped transparently at compile time
export const ActionButton = memo(
  forwardRef(({ label, variant = "primary", ...rest }, ref) => {
    return <Button ref={ref} variant={variant} {...rest} title={label} />;
  })
);
```

## تعبيرات المجموعات والسلاسل النصية المدعومة

يخفّض Aether تعبيرات شمول المصفوفات وتكرار الكائنات الساكنة ودوال السلاسل النصية والمصفوفات إلى استدعاءات CEL AST أصلية يتم تقييمها بشكل متطابق على الويب وAndroid وiOS:

| التعبير                   | الصيغة المترجمة      | السلوك                    |
| :------------------------ | :------------------- | :------------------------ |
| `arr.map(fn)`,            | شمول CEL             | يدعم معاملات `(item,      |
: `arr.filter(fn)`,         : (Comprehension)      : index, array)` / `(acc,   :
: `arr.reduce(fn, init?)`   :                      : item, index, array)`،     :
:                           :                      : وتفكيك المعاملات كمعرّف   :
:                           :                      : أو كائن (`({ id, name =   :
:                           :                      : "N/A" })`) أو مصفوفة      :
:                           :                      : (`([k, v])`)، وأجسام      :
:                           :                      : الكتل النقية              :
:                           :                      : (`const`/`let`            :
:                           :                      : و`if`/`switch` والحلقات   :
:                           :                      : المحدودة و`return`)؛ وعند :
:                           :                      : إغفال `init` يبدأ الطيّ   :
:                           :                      : من العنصر الأول (`null`   :
:                           :                      : عند الفراغ).              :
| `arr.find(fn)`,           | شمول CEL             | تُرجع `find` / `findLast` |
: `arr.findLast(fn)`,       :                      : العنصر المطابق أو `null`؛ :
: `arr.findIndex(fn)`,      :                      : وتُرجع `findIndex` /      :
: `arr.findLastIndex(fn)`,  :                      : `findLastIndex` الفهرس    :
: `arr.some(fn)`,           :                      : المطابق أو `-1`؛ وتُرجع   :
: `arr.every(fn)`           :                      : `some` و`every` قيمًا     :
:                           :                      : منطقية مع تقييم الدائرة   :
:                           :                      : القصيرة.                  :
| `arr.flatMap(fn)`         | شمول CEL فوق         | يسطّح مستوى واحدًا؛       |
:                           : `concat`             : وتُدمج نتائج القوائم مع   :
:                           :                      : الحفاظ على القيم المفردة. :
| `[...a, x, ...b]`, `{     | `[].concat(a, [x],   | ينشر القوائم في قيمة      |
: ...obj, [k]\: v }`        : b)`، دمج خريطة CEL   : حرفية لقائمة ويخفّض       :
:                           :                      : عمليات نشر الكائنات       :
:                           :                      : الساكنة والديناميكية      :
:                           :                      : (والمفاتيح المحسوبة)      :
:                           :                      : مباشرةً إلى تعبيرات خريطة :
:                           :                      : CEL أصلية.                :
| `clsx(...)`,              | قائمة فئات ساكنة أو  | يطوي الوسائط الساكنة وقت  |
: `classnames(...)`         : سلسلة/ثلاثي CEL      : الترجمة ويخفّض السلاسل    :
:                           :                      : الديناميكية وحراس `&&`    :
:                           :                      : والمصفوفات وكائنات `{     :
:                           :                      : class\: cond }`.          :
| `helper(x)` (دالة مساعدة  | CEL مضمَّن أو خانة   | تُضمَّن روابط `const`     |
: على مستوى الوحدة)         : حالة مشتقة           : وحراس `if (...) return`   :
:                           :                      : والاستدعاءات المساعدة     :
:                           :                      : المتعدية في CEL؛ وتُشتق   :
:                           :                      : الدوال المساعدة الأمرية   :
:                           :                      : وقت التشغيل.              :
| `Object.keys(obj)`,       | قائمة مطوية وقت      | يطوي القيم الحرفية        |
: `Object.values(obj)`,     : الترجمة أو عقد JSX   : للكائنات الساكنة وثوابت   :
: `Object.entries(obj)`     : مفكوكة               : الوحدات وخرائط الخصائص    :
:                           :                      : الممرَّرة في كل من        :
:                           :                      : تعبيرات القيم والعناصر    :
:                           :                      : الفرعية `.map(...)` في    :
:                           :                      : JSX.                      :
| `arr.join(sep?)`,         | `join(arr, sep)`,    | تضبط `join` الفاصل        |
: `str.split(sep)`          : `split(str, sep)`    : افتراضيًا على `","` وتعرض :
:                           :                      : عناصر `null` على شكل      :
:                           :                      : `""`.                     :
| `str.padStart(len,        | `padStart`,          | ينفذ حشو وحدات ترميز      |
: fill?)`, `str.padEnd(len, : `padEnd`, `repeat`   : UTF-16 والتكرار بما يطابق :
: fill?)`,                  :                      : معيار ECMA-262.           :
: `str.repeat(count)`       :                      :                           :
| `strOrArr.at(i)`,         | `at(receiver, i)`,   | تدعم `at` الفهارس السالبة |
: `str.charAt(i)`           : `charAt(str, i)`     : من النهاية؛ وتُرجع        :
:                           :                      : `charAt` القيمة `""`      :
:                           :                      : عندما تكون خارج الحدود.   :
| `strOrArr.indexOf(needle, | `indexOf`, `concat`  | ينفذ البحث عن سلسلة فرعية |
: from?)`,                  :                      : أو فهرس عنصر صارم (`-1`   :
: `strOrArr.concat(...)`    :                      : عند عدم الوجود) ودمج      :
:                           :                      : السلاسل النصية أو         :
:                           :                      : المصفوفات.                :
| `parseInt(s, radix?)`,    | `parseInt`,          | يحلّل الأعداد الصحيحة     |
: `Number.parseInt(...)`,   : `parseFloat`، مسندات : (الأساسات `2`–`36` أو     :
: `parseFloat(s)`,          : CEL الرقمية          : الاكتشاف التلقائي للست    :
: `isNaN(x)`, `isFinite(x)` :                      : عشري `0x`) والأعداد       :
: `Number.isFinite(x)`,     :                      : العشرية، ويقيّم المسندات  :
: `Number.isInteger(x)`,    :                      : الرقمية لمعيار ECMA-262   :
: `Number.isSafeInteger(x)` :                      : (`isNaN` و`isFinite`      :
:                           :                      : و`Number.isInteger`       :
:                           :                      : و`Number.isSafeInteger`). :

## واجهات برمجة تطبيقات التنسيق المدعومة

يترجم Aether تعبيرات تنسيق الأرقام والتاريخ/الوقت إلى استدعاءات CEL تصريحية
(`formatNumber` و`formatDateTime` و`formatRelativeTime` و`formatList` و`toFixed`
و`toExponential` و`toPrecision`) يتم تقييمها بواسطة محرك اللغة والمنطقة الأصلي
لمنصة المضيف (`Intl` على الويب، و`android.icu` على Android، ومنسقات Foundation
على iOS):

| واجهة برمجة التطبيقات المصدرية (JSX أو Kotlin أو Dart)       | CEL AST المترجم            | السلوك والخيارات                       |
| :----------------------------------------------------------- | :------------------------- | :------------------------------------- |
| `formatNumber(n, presetOrOptions?)`                          | `formatNumber(n,           | ينسّق رقمًا أو سلسلة رقمية باللغة      |
:                                                              : presetOrOptions)`          : النشطة (`sys.deviceLocale`، مع الرجوع  :
:                                                              :                            : إلى `sys.locale`، أو خيار `locale`     :
:                                                              :                            : صريح). يدعم الإعدادات المسبقة النصية   :
:                                                              :                            : (`"decimal"` و`"integer"` و`"percent"` :
:                                                              :                            : و`"compact"`                           :
:                                                              :                            : و`"currency\:<ISO-4217>"`) أو خريطة    :
:                                                              :                            : خيارات `Intl.NumberFormat` (`style`    :
:                                                              :                            : و`currency` و`currencyDisplay` و`unit` :
:                                                              :                            : و`unitDisplay` و`notation`             :
:                                                              :                            : و`compactDisplay` و`signDisplay`       :
:                                                              :                            : و`useGrouping` و`minimumIntegerDigits` :
:                                                              :                            : و`minimumFractionDigits`               :
:                                                              :                            : و`maximumFractionDigits`               :
:                                                              :                            : و`minimumSignificantDigits`            :
:                                                              :                            : و`maximumSignificantDigits`            :
:                                                              :                            : و`locale`).                            :
| `n.toLocaleString(locale?, opts?)` (مستقبِل غير `Date`)      | `formatNumber(n, opts ∪    | يُخفَّض إلى `formatNumber`، مع الحفاظ  |
:                                                              : {locale})`                 : على أي وسيط `locale` بمعيار BCP 47 أو  :
:                                                              :                            : خريطة `opts`.                          :
| `new Intl.NumberFormat(locale?, opts?).format(n)`            | `formatNumber(n, opts ∪    | يخفّض إنشاء مثيل `Intl.NumberFormat`   |
:                                                              : {locale})`                 : المباشر و`.format(n)` إلى              :
:                                                              :                            : `formatNumber`.                        :
| `n.toFixed(digits?)` / `toFixed(n, digits?)`                 | `toFixed(n, digits)`       | تنسيق فاصلة ثابتة مستقل عن اللغة وفقًا |
:                                                              :                            : لـ `Number.prototype.toFixed` في       :
:                                                              :                            : ECMA-262 (فاصل عشري `"."`، بدون        :
:                                                              :                            : تجميع). يؤدي دمج `toFixed` في نص واجهة :
:                                                              :                            : المستخدم (مثل `'$' + x.toFixed(2)`)    :
:                                                              :                            : إلى تفعيل قاعدة التدقيق                :
:                                                              :                            : `aether-ux/prefer-format-number`.      :
| `n.toExponential(digits?)`, `n.toPrecision(precision?)`      | `toExponential(n,          | تنسيق أسي وتنسيق أرقام معنوية مستقلان  |
:                                                              : digits)`, `toPrecision(n,  : عن اللغة وفقًا لـ                      :
:                                                              : precision)`                : `Number.prototype.toExponential`       :
:                                                              :                            : و`Number.prototype.toPrecision` في     :
:                                                              :                            : ECMA-262.                              :
| `formatDateTime(ts, presetOrOptions?)`                       | `formatDateTime(ts,        | ينسّق طابعًا زمنيًا بالمللي ثانية أو   |
:                                                              : presetOrOptions)`          : سلسلة ISO-8601 باللغة النشطة. يدعم     :
:                                                              :                            : الإعدادات المسبقة النصية (`"date"`     :
:                                                              :                            : و`"short"` و`"medium"` و`"long"`       :
:                                                              :                            : و`"full"` و`"time"` و`"datetime"`      :
:                                                              :                            : و`"relative"` و`"iso"`) أو خريطة       :
:                                                              :                            : خيارات `Intl.DateTimeFormat`           :
:                                                              :                            : (`dateStyle` و`timeStyle` و`year`      :
:                                                              :                            : و`month` و`day` و`weekday` و`hour`     :
:                                                              :                            : و`minute` و`second` و`hour12`          :
:                                                              :                            : و`timeZone` و`locale`).                :
| `new Date(ts).toLocaleString(locale?, opts?)`,               | `formatDateTime(ts, opts ∪ | يخفّض دوال تنسيق اللغة للكائن `Date`   |
: `.toLocaleDateString(...)`, `.toLocaleTimeString(...)`       : {locale})`                 : إلى `formatDateTime`.                  :
| `new Intl.DateTimeFormat(locale?, opts?).format(ts)`         | `formatDateTime(ts, opts ∪ | يخفّض إنشاء مثيل `Intl.DateTimeFormat` |
:                                                              : {locale})`                 : المباشر و`.format(ts)` إلى             :
:                                                              :                            : `formatDateTime`.                      :
| `formatRelativeTime(value, unit, opts?)`                     | `formatRelativeTime(value, | ينسّق `value` من وحدات `unit` اعتبارًا |
:                                                              : unit, opts)`               : من الآن (`"in 2 days"`، `"3 hr.        :
:                                                              :                            : ago"`). قيمة `unit` هي `year` أو       :
:                                                              :                            : `quarter` أو `month` أو `week` أو      :
:                                                              :                            : `day` أو `hour` أو `minute` أو         :
:                                                              :                            : `second`؛ والخيارات هي `numeric`       :
:                                                              :                            : (`"always"` أو `"auto"`) و`style`      :
:                                                              :                            : (`long` و`short` و`narrow`) و`locale`. :
| `new Intl.RelativeTimeFormat(locale?, opts?).format(value,   | `formatRelativeTime(value, | يخفّض إنشاء مثيل                       |
: unit)`                                                       : unit, opts ∪ {locale})`    : `Intl.RelativeTimeFormat` المباشر إلى  :
:                                                              :                            : `formatRelativeTime`.                  :
| `formatList(items, opts?)`                                   | `formatList(items, opts)`  | يضم قائمة في نص مترجم (`"a, b, and     |
:                                                              :                            : c"`). الخيارات هي `type`               :
:                                                              :                            : (`conjunction` و`disjunction` و`unit`) :
:                                                              :                            : و`style` (`long` و`short` و`narrow`)   :
:                                                              :                            : و`locale`.                             :
| `new Intl.ListFormat(locale?, opts?).format(items)`          | `formatList(items, opts ∪  | يخفّض إنشاء مثيل `Intl.ListFormat`     |
:                                                              : {locale})`                 : المباشر إلى `formatList`.              :
| `NumberFormat.getNumberInstance(locale?)` /                  | `formatNumber(n, opts)`    | في Kotlin، يخفّض سلاسل                 |
: `getIntegerInstance` / `getPercentInstance` /                :                            : `java.text.NumberFormat`               :
: `getCurrencyInstance` / `CompactDecimalFormat.getInstance`   :                            : و`android.icu.text.NumberFormat` /     :
: (`.format(n)`)                                               :                            : `CompactDecimalFormat` (بما في ذلك     :
:                                                              :                            : `.apply { currency = ...;              :
:                                                              :                            : minimumFractionDigits = ... }`) إلى    :
:                                                              :                            : `formatNumber`.                        :
| `String.format(locale?, fmt, n)` / `"%.2f".format(n)` /      | `formatNumber(n, opts)` أو | في Kotlin، يخفّض `"%.Nf".format(n)`    |
: `"%,d".format(n)`                                            : `toFixed(n, d)`            : ذات المحدد الواحد                      :
:                                                              :                            : و`String.format(locale?, "%.Nf", n)`   :
:                                                              :                            : إلى `formatNumber` (أو `toFixed(n, N)` :
:                                                              :                            : عند استخدام `Locale.ROOT` بدون تجميع)؛ :
:                                                              :                            : وتُخفَّض `"%,d"` و`"%d"` إلى           :
:                                                              :                            : `formatNumber(n, "integer")`.          :
| `DateFormat.getDateInstance` / `getTimeInstance` /           | `formatDateTime(ts,        | في Kotlin، يخفّض مصانع `DateFormat`    |
: `getDateTimeInstance` (`.format(ts)`),                       : presetOrOptions)`          : و`DateUtils.getRelativeTimeSpanString` :
: `DateUtils.getRelativeTimeSpanString(ts)`                    :                            : إلى `formatDateTime`.                  :
| `DateUtils.getRelativeTimeSpanString(ts, now,                | `formatRelativeTime(...)`  | مع `now = System.currentTimeMillis()`، |
: minResolution)`                                              : / `formatDateTime(ts,      : يُخفَّض إلى الإعداد المسبق             :
:                                                              : 'relative')`               : `'relative'` ذي الوحدة التلقائية؛ وإلا :
:                                                              :                            : فإنه يختار الثواني أو الدقائق أو       :
:                                                              :                            : الساعات أو الأيام أو تاريخ `medium`    :
:                                                              :                            : بناءً على `minResolution`.             :
| `RelativeDateTimeFormatter.getInstance(locale?).format(...)` | `formatRelativeTime(±q,    | في Kotlin، يخفّض التنسيق النسبي في ICU |
:                                                              : unit, opts)`               : (تحدد `LAST`/`NEXT` إشارة الكمية،      :
:                                                              :                            : وتستخدم الوحدات المطلقة `numeric\:     :
:                                                              :                            : "auto"`).                              :
| `ListFormatter.getInstance(locale?, Type?,                   | `formatList(items, opts)`  | يربط `Type.AND`/`OR`/`UNITS` بالقيم    |
: Width?).format(items)`                                       :                            : `conjunction`/`disjunction`/`unit`     :
:                                                              :                            : ويربط `Width.WIDE`/`SHORT`/`NARROW`    :
:                                                              :                            : بالقيم `long`/`short`/`narrow`.        :

### إزالة الالتباس بين `Date` والرقم للدالة `.toLocaleString()`

نظرًا لأن `.toLocaleString()` في JavaScript موجودة في كل من `Number.prototype` و`Date.prototype`، يزيل مترجم JSX الالتباس بين المستقبِلات وقت الترجمة:

1. **مستقبِلات `Date`**: `new Date(x).toLocaleString(...)` و`.toLocaleDateString(...)` و`.toLocaleTimeString(...)` والمعرّفات ذات أسماء التاريخ/الوقت (`date` و`time` و`timestamp` و`createdAt` و`updatedAt`) أو القيم الحرفية للخيارات التي تحتوي على مفاتيح تاريخ/وقت (`dateStyle` و`timeStyle` و`year` و`month` و`day` و`weekday` و`hour` و`minute` و`second` و`timeZone`) تُخفَّض إلى `formatDateTime`.
2. **المستقبِلات الرقمية**: جميع المستقبِلات الأخرى (مثل `state.price.toLocaleString()` أو `count.toLocaleString('de-DE')` أو `(total * 1.08).toLocaleString('en-US', { style: 'currency', currency: 'USD' })`) تُخفَّض إلى `formatNumber`.

## واجهات برمجة تطبيقات التدويل (i18n) المدعومة

يترجم Aether مكتبة `react-i18next` وواجهات برمجة تطبيقات موارد Compose إلى نفس الربط `formatMessage(key, params)`، الذي يتم حله مقابل كتالوج رسائل الشاشة في `sys.locale`. راجع [التدويل](i18n) للحصول على تفاصيل حول الكتالوجات والتفاوض على اللغة وتخطيط RTL:

| واجهة برمجة التطبيقات المصدرية | الصيغة المترجمة | ملاحظات |
| :--- | :--- | :--- |
| `useTranslation(ns?, { keyPrefix? })` | يربط `t` و`i18n` للمكون | يُرفض `lng` لأن الشاشة تحمل لغة نشطة واحدة. |
| `t(key, opts?)`, `i18n.t(...)`, `Aether.i18n.t(...)` | `formatMessage(key, params)` | يدعم `count` و`ordinal` و`context` و`defaultValue` و`ns` و`ns:key` والمحددات (`t($ => $.a.b)`) وقوالب البادئة الساكنة. |
| `i18n.language`, `i18n.resolvedLanguage` | `sys.locale` | يقرأ علامة اللغة النشطة بمعيار BCP 47. |
| `i18n.dir()` / `i18n.dir("ar")` | `sys.dir` / `"rtl"` مطوية | تمرير وسيط علامة ديناميكي يُصدر `AE1058`. |
| `i18n.changeLanguage(tag?)` | إجراء `SET_LOCALE` | يحفظ اختيار اللغة ويعيد العرض؛ والعلامة الحرفية المشوهة تُصدر `AE2105`. |
| `stringResource(Res.string.id, args...)` | `formatMessage(key, params)` | ترتبط الوسائط الموضعية بالعناصر النائبة بالترتيب؛ ويرتبط `"name" to v` بالاسم. |
| `pluralStringResource(Res.plurals.id, count, args...)` | `formatMessage(key, { count, ... })` | يحل فئات الجمع وفق معيار CLDR. |
| `AppCompatDelegate.setApplicationLocales(...)` | إجراء `SET_LOCALE` | تمرير قائمة لغات فارغة يعيد الضبط إلى لغة الجهاز. |
| `<Trans i18nKey values? components? count? context? ns? defaults? />` | `Text` مع `formatMessage` و`formatMessageRuns` | وسوم الكتالوج (`<b>` و`<strong>` و`<i>` و`<em>` و`<code>` و`<br/>` و`<link>` و`<0>`) تنسّق المقاطع النصية عبر خريطة `components`. |
| `<Translation>`, `returnObjects`, `i18n.on`, `withTranslation`, `<I18nextProvider>` | مرفوض مع تشخيص | يحدد تشخيص المترجم واجهة برمجة التطبيقات البديلة المدعومة. |

## رسوم CSS المتحركة والإطارات المفتاحية متعددة المنصات

يحوّل Aether قواعد `@keyframes` القياسية في CSS وفئات أدوات الرسوم المتحركة إلى مسارات رسوم متحركة أصلية متعددة المنصات:

| النمط | سلوك الترجمة | هدف الجوال الأصلي |
| :--- | :--- | :--- |
| `@keyframes <name> { 0% { ... } 100% { ... } }` | يُحلَّل إلى نقاط توقف `AnimationTrack` محددة النوع (الشفافية، والمقياس، والدوران، والإزاحة، ولون الخلفية). | يُحتفظ به في ورقة أنماط الويب ويُترجم إلى تكوينات الرسوم المتحركة الأصلية. |
| `.animate-pulse` | رسم متحرك لنبض لا نهائي (`opacity: 1 -> 0.5 -> 1`). | `rememberInfiniteTransition` الأصلي (Compose) و`withAnimation` (SwiftUI). |
| `.animate-spin` | دوران لا نهائي بزاوية 360 درجة (`transform: rotate(0deg) -> rotate(360deg)`). | دوران `graphicsLayer` الأصلي (Compose) و`rotationEffect` (SwiftUI). |
| `.animate-ping` | تأثير توسع المقياس والتلاشي (`scale: 1 -> 2`، `opacity: 1 -> 0`). | رسم متحرك أصلي متعدد المسارات للمقياس وقناة ألفا. |
| `.animate-bounce` | ارتداد عمودي مستمر (`transform: translateY(-25%)`). | تسلسل إطارات مفتاحية أصلي للإزاحة على المحور Y. |
| `animation: "pulse 2s ease-in-out infinite"` | صيغة مختصرة تُحلَّل إلى مواصفات إطارات مفتاحية متعددة المسارات. | بيئة تشغيل الرسوم المتحركة التصريحية الأصلية في Compose وSwiftUI. |

## محددات CSS غير المدعومة على الجوال الأصلي

نظرًا لأن Jetpack Compose وSwiftUI يبنيان أشجار التخطيط من خصائص المكونات بدلاً من شجرة DOM عامة، لا يمكن حل مجمّعات CSS المعقدة عبر أشجار عناصر الواجهة الأصلية ويتم إسقاطها أثناء الترجمة للجوال:

| نمط المحدد غير المدعوم | مثال                   | البديل الموصى به           |
| :--------------------- | :--------------------- | :------------------------- |
| **مجمّعات العناصر      | `.card > .title`       | طبِّق `.card-title`        |
: الفرعية المباشرة**     :                        : مباشرةً أو استخدم فئة      :
:                        :                        : مركبة (`.card.title`).     :
| **مجمّعات العناصر      | `div .title`           | طبِّق فئة أداة مسطحة       |
: السليلة**              :                        : مباشرةً على العنصر         :
:                        :                        : المستهدف.                  :
| **مجمّعات العناصر      | `input + label`, `h1 ~ | استخدم روابط حالة المكون   |
: الشقيقة**              : p`                     : أو معدّلات الفئات          :
:                        :                        : المباشرة.                  :
| **العناصر الزائفة**    | `.badge::before`,      | اعرض مكونات فرعية صريحة    |
:                        : `.badge\:\:after`      : (`<Text>` أو `<Box>` أو    :
:                        :                        : `<Image>`).                :
| **الفئات الزائفة       | `:nth-child()`,        | طبِّق أنماطًا شرطية في JSX |
: الهيكلية**             : `\:first-child`,       : أو Kotlin أو Dart بناءً    :
:                        : `\:has()`              : على فهرس العنصر.           :

## التصميم المتجاوب: `@media` و`<picture>` و`useMedia`

يحل Aether استعلامات الوسائط وقت البناء بحيث تظل ورقة أنماط واحدة متجاوبة عبر الويب وAndroid وiOS:

* **قواعد `@media`**: تُترجم استعلامات الوسائط في CSS متعدد المنصات إلى حالات أنماط شرطية على كل عقدة. ويتلقى عملاء الويب قواعد CSS `@media` القياسية، بينما يقيّم عملاء Android وiOS حالات الأنماط مقابل حجم النافذة الفعلي والاتجاه ونظام الألوان. الميزات المدعومة عبر المنصات هي `min-width` و`max-width` و`min-height` و`max-height` (بوحدة `px`) و`orientation` و`prefers-color-scheme`.
* **`<picture>`**: يعرض العنصر `<picture>` الذي يحتوي على عناصر فرعية `<source media srcSet sizes type>` عنصر `<picture>` أصليًا على الويب ويُترجم إلى ربط صورة متجاوبة على Android وiOS. ويتم تخطي تنسيقات الصور التي لا تدعمها برامج فك التشفير الأصلية للجوال (مثل AVIF أو JPEG XL) على الجوال لصالح العنصر الاحتياطي `<img>`. يجب أن تكون سمات المصدر سلاسل نصية ساكنة (`AE1085`).
* **`useMedia(query)`**: يُرجع قيمة منطقية تفاعلية للعرض الشرطي (مثل تبديل شريط جانبي لسطح المكتب بشريط سفلي للجوال). لا تستخدم `useMedia` داخل `style=` أو `className=` أو خصائص الأنماط (`AE1086`)؛ واكتب قاعدة `@media` في ورقة الأنماط بدلاً من ذلك.

تُقيَّم ميزات الوسائط الخاصة بالويب (مثل `hover` أو `pointer`) إلى `false` على Android وiOS (`AE1054`). وتُصدر نقاط التوقف بالوحدات النسبية للخط (مثل `em` أو `rem`) خطأً (`AE1055`)؛ استخدم `px` بدلاً من ذلك.

## أنماط خاصة بالويب فقط باستخدام `.web.css`

إذا كان تطبيقك يتطلب قواعد CSS خاصة بالويب لا تنطبق على الجوال (مثل CSS Grid أو المحددات المعقدة أو العناصر الزائفة)، فضع تلك القواعد في ملف مرافق بامتداد `.web.css`.

بالنسبة إلى أي ورقة أنماط معلنة في `aether_app_config.json` (مثل `styles/theme.css`)، يضمّن Aether تلقائيًا الملف المرافق `styles/theme.web.css` عند البناء للويب:

```text
src/
└── styles/
    ├── theme.css        # Multi-platform styles (Web, Android, iOS)
    └── theme.web.css    # Web-only rules (CSS Grid, ::after, print styles)
```

تُجمَّع القواعد الموجودة في ملفات `.web.css` لعملاء الويب ويتم تجاهلها أثناء الترجمة للجوال.

## فحص الأنماط المسقطة باستخدام `styles.dropped.css`

عندما يصادف مترجم CSS محددات لا يمكن خفضها إلى أشجار تخطيط الجوال، فإنه يُصدر تشخيصات المترجم ويكتب القواعد المسقطة في `dist/_aether/styles/styles.dropped.css`:

```css
/* Aether CSS Transcoder: Dropped Selectors Report
 * The selectors below were found in shared *.css files but cannot be
 * mapped to native mobile layout engines (SwiftUI / Jetpack Compose).
 * - To make these styles cross-platform, use flat utility classes.
 * - For web-only styles, move them to a companion *.web.css file.
 */

/* Dropped: .card > h3 (Child combinator)
   Suggestion: Direct tree combinators are not supported on native mobile runtimes. Apply class '.card-title' directly or use compound class (such as '.card.title'). */
.card > h3 {
  font-size: 20px;
  font-weight: 600;
}

/* Dropped: .badge::after (Pseudo-element)
   Suggestion: Pseudo-elements cannot be mapped to native mobile view trees. Render an explicit child <Text>, <Box>, or <Icon> component instead, or move web-only decorative rules to a companion *.web.css file. */
.badge::after {
  content: "NEW";
  margin-left: 4px;
}
```

## مقارنة جنبًا إلى جنب

يقارن المثال التالي بطاقة منتج مكتوبة بعناصر Aether الأساسية مقابل ترميز HTML القياسي. كلاهما يُترجم إلى نفس شجرة التخطيط متعددة المنصات:

=== "عناصر Aether الأساسية"

```jsx
import { Box, Stack, Text, Image, Button, useState } from 'aetherux';

export function ProductCard({ item }) {
  const [likes, setLikes] = useState(0);

  return (
    <Box
      style={{
        padding: 16,
        backgroundColor: "var(--color-surface)",
        borderRadius: 12,
      }}
    >
      <Stack direction="vertical" spacing={12}>
        <Image
          src={item.imageUrl}
          alt={item.title}
          style={{ width: "100%", height: 200, borderRadius: 8 }}
        />
        <Text style={{ fontSize: 18, fontWeight: "bold" }}>
          {item.title}
        </Text>
        <Text style={{ color: "var(--color-text-muted)" }}>
          Likes: {likes}
        </Text>
        <Button title="Like" onClick={() => setLikes(l => l + 1)} />
      </Stack>
    </Box>
  );
}
```

=== "ترميز HTML القياسي"

```jsx
import { useState } from 'aetherux';

export function ProductCard({ item }) {
  const [likes, setLikes] = useState(0);

  return (
    <div
      style={{
        padding: 16,
        backgroundColor: "var(--color-surface)",
        borderRadius: 12,
      }}
    >
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: 12,
        }}
      >
        <img
          src={item.imageUrl}
          alt={item.title}
          style={{ width: "100%", height: 200, borderRadius: 8, objectFit: "cover" }}
        />
        <h3 style={{ fontSize: 18, fontWeight: "bold", margin: 0 }}>
          {item.title}
        </h3>
        <p style={{ color: "var(--color-text-muted)", margin: 0 }}>
          {`Likes: ${likes}`}
        </p>
        <button onClick={() => setLikes(likes + 1)}>Like</button>
      </div>
    </div>
  );
}
```
