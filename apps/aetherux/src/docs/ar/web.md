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
title: "بيئة تشغيل الويب"
layout: "default"
---

يمكنك نشر Aether كتطبيق ويب مستقل مع العرض من جانب الخادم (SSR) وإنشاء المواقع الثابتة (SSG)، أو تضمين شاشات Aether داخل صفحات React أو Vue أو HTML القياسية الحالية.

## تطبيقات الويب المستقلة

في الوضع المستقل، يقدّم Aether صفحات HTML مترجمة مقترنة ببيئة تشغيل العميل (`aether.js`):

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <link rel="stylesheet" href="/_aether/styles/aether.css">
  <script type="module" src="/_aether/scripts/aether.js"></script>
</head>
<body>
  <div id="aether-root" ae-screen="/home"></div>
</body>
</html>
```

## التضمين في تطبيقات React

لتركيب شاشة Aether داخل تطبيق React قائم، ثبِّت محوّل مضيف الويب:

```bash
npm install @aetherux/react
```

اعرض المكوّن `<AetherHost>` مع المسار المستهدف وخصائص البيانات الأولية:

```jsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({ cartId, user }) {
  return (
    <AetherHost
      route="/checkout-flow"
      serverUrl="https://sdui.example.com"
      data={{ cartId, user }}
      onComplete={(result) => console.log("Order complete:", result)}
    />
  );
}
```

## التضمين كعنصر مخصّص

يمكنك أيضًا تضمين أي شاشة Aether في HTML القياسي أو أطر العمل الخارجية باستخدام العنصر المخصّص `<aether-screen>`:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-screen
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-screen>
```

## العرض المسبق الثابت وتحسين محركات البحث (SEO)

عند تشغيل `bin/aether build --mode production`، يعرض Aether مسبقًا ملفات HTML ثابتة لكل مسار في `dist/`، بحيث تتلقى برامج زحف محركات البحث كود HTML دلاليًا كاملاً دون تنفيذ JavaScript من جانب العميل.

## تسليم الأصول واستراتيجيات التضمين المباشر

يمكنك التحكم في كيفية تسليم أوراق أنماط إطار العمل والنصوص البرمجية لبيئة التشغيل أثناء SSR وSSG في `aether_app_config.json`:

```json
{
  "framework_styles": {
    "color_scheme": true,
    "reset": true,
    "tokens": true,
    "base": true,
    "components": true,
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

### استراتيجيات التضمين المباشر

يدعم كل من `framework_styles.inline` و`framework_scripts.inline` ثلاثة أوضاع للتسليم:

| الاستراتيجية | زيارة باردة (العرض الأول) | زيارة دافئة (العروض اللاحقة) | الأنسب لـ |
| :--- | :--- | :--- | :--- |
| **`"cold"`** *(افتراضي)* | مضمَّن مباشرةً في HTML الأولي مع روابط تحميل مسبق لتهيئة ذاكرة التخزين المؤقت لبروتوكول HTTP | مرتبط كأصول خارجية (`<link>` و`<script src>`) | تطبيقات الويب القياسية التي توازن بين سرعة العرض الأول والتخزين المؤقت في المتصفح |
| **`"always"`** | مضمَّن مباشرةً في HTML | مضمَّن مباشرةً في HTML | صفحات HTML المستقلة ذات الملف الواحد (المستندات غير المتصلة بالإنترنت أو المعاينات أو عروض الويب المضمَّنة) |
| **`"never"`** | مرتبط كأصول خارجية (`<link>` و`<script src>`) | مرتبط كأصول خارجية (`<link>` و`<script src>`) | عمليات النشر عبر CDN حيث يجب أن تظل حمولات HTML في حدها الأدنى |

#### `"cold"` (افتراضي)

* **تسليم CSS**: يضمّن ورقة الأنماط داخل `<style>` في `<head>` لتحقيق عرض أول فوري، ويُصدر `<link rel="preload" as="style">` للمسار `/_aether/styles/aether.<hash>.css` حتى يخزّن المتصفح الملف الخارجي مؤقتًا في الخلفية.
* **تسليم JavaScript**: يضمّن `aether.js` داخل وسم `<script type="module">` مضمَّن قبل النص البرمجي للمسار (`/_aether/scripts/routes/<route>.<hash>.js`)، ويُصدر `<link rel="modulepreload">` للمسار `/_aether/scripts/aether.<hash>.js` لتهيئة ذاكرة التخزين المؤقت لبروتوكول HTTP.
* **التنقل الدافئ**: في الزيارات اللاحقة، يتحول Aether إلى وسوم `<link rel="stylesheet">` و`<script type="module" src="/_aether/scripts/aether.<hash>.js">` الخارجية حتى يعيد المتصفح استخدام أصوله المخزَّنة مؤقتًا.

#### `"always"`

* يضمّن بيئة تشغيل إطار العمل وأوراق الأنماط مباشرةً في مستند HTML في كل طلب.
* لا يتطلب أي طلبات خارجية لملفات CSS أو JavaScript الخاصة بإطار العمل.

#### `"never"`

* لا يضمّن أوراق أنماط إطار العمل أو النصوص البرمجية لبيئة التشغيل مباشرةً على الإطلاق.
* يشير دائمًا إلى الأصول المجزأة حسب المحتوى ضمن `/_aether/styles/` و`/_aether/scripts/`.

### تكوين طبقات أوراق الأنماط

يتيح لك الكائن `framework_styles` تفعيل طبقات CSS المدمجة أو تعطيلها بشكل انتقائي:

```props
- name: color_scheme
  type: "boolean"
  default: "true"
  description: تُصدر إعلانات نظام ألوان النظام وقواعد الوسائط `prefers-color-scheme`.

- name: reset
  type: "boolean"
  default: "true"
  description: تُصدر قواعد إعادة تعيين أبعاد الصناديق (`box-sizing`) والخطوط ومنفذ العرض.

- name: tokens
  type: "boolean"
  default: "true"
  description: تُصدر خصائص CSS المخصّصة التي تم إنشاؤها من `src/styles/tokens.json`.

- name: base
  type: "boolean"
  default: "true"
  description: تُصدر أنماط الحاويات الأساسية وعناصر التخطيط الأساسية.

- name: components
  type: "boolean"
  default: "true"
  description: تُصدر أنماط المكونات المدمجة وعناصر النماذج الأساسية (`button` و`input` و`select` و`dialog` وغيرها).

- name: docs
  type: 'boolean | "auto"'
  default: '"auto"'
  description: تُصدر أنماط الخطوط والجداول والتنبيهات وتمييز بناء الجملة الخاصة بوثائق Markdown (تضمّنها القيمة `"auto"` فقط عند وجود مسارات Markdown؛ وتقبل أيضًا `true` أو `false`).
```

### النصوص البرمجية المرافقة

يتم تنفيذ النصوص البرمجية المرافقة الكلاسيكية `<script src>` المعلنة عبر `script_urls` أثناء تحليل HTML قبل تشغيل النصوص البرمجية للوحدات (Modules). إذا كان النص البرمجي المرافق يحتاج إلى التشغيل بعد انتهاء Aether من ترطيب الصفحة (Hydration)، فاستمع إلى الحدث `aether:init-complete`:

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## أنماط خاصة بالويب فقط باستخدام `.web.css`

ترث تطبيقات Aether أنماطًا متعددة المنصات مترجمة من `tokens.json` وملفات CSS العامة. عندما يتطلب هدف الويب قواعد CSS خاصة بالمتصفح لا تنطبق على بيئات تشغيل الجوال (مثل قوالب CSS Grid المعقدة، أو قواعد الطباعة `@media`، أو العناصر الزائفة `::before` و`::after`)، ضع تلك القواعد في ملف `.web.css` مرافق.

بالنسبة إلى أي ورقة أنماط معلنة في `aether_app_config.json` (على سبيل المثال، `styles/theme.css`)، يجمع Aether تلقائيًا ملف `styles/theme.web.css` المطابق عند البناء للويب:

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Web, Android, iOS)
    └── theme.web.css    # Web-only styles
```

تُدرج القواعد الموجودة في ملفات `.web.css` في إصدارات الويب ويتم تجاهلها أثناء الترجمة لنظامي Android وiOS.

## إضافات الويب المخصّصة

يمكنك توسيع بيئة تشغيل الويب باستخدام القياس عن بُعد المخصّص أو التسجيل أو ترويسات الطلبات أو البرمجيات الوسيطة للحالة عن طريق تسجيل الإضافات (Plugins).

### تكوين الإضافات المخصّصة

أدرج ملفات TypeScript أو JavaScript الخاصة بإضافتك ضمن `web.custom_plugins` في `aether_app_config.json`:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "route_cache": true,
      "forms": true
    },
    "custom_plugins": [
      "./web/plugins/telemetry.ts"
    ]
  }
}
```

يقوم المجمِّع بترجمة كل مدخل في `web.custom_plugins` إلى وحدة ES مستقلة
(`/_aether/scripts/plugins/<name>.js`
و`/_aether/scripts/plugins/<name>.<hash>.js` المجزأة حسب المحتوى) ويسجّل
`"aether/plugins/<name>"` تلقائيًا في وسوم `<script type="importmap">`
و`<link rel="modulepreload">` الخاصة بالصفحة (`load: "lazy", preload: "eager"`
افتراضيًا دون الحاجة إلى تكرار `<name>` ضمن `web.plugins`).

### كتابة إضافة مخصّصة

استدعِ `registerPlugin()` لتسجيل كائن إضافة يتلقى `PluginContext` عند التهيئة،
واربط مراقبي DOM بالعنصر `ctx.root`:

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",

  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) {
        const veId = target.getAttribute("data-ve-id");
        console.log(`[Telemetry] Click on ${veId}`);
      }
    });
  },

  // Inject custom headers into outgoing Aether fetch requests
  getHeaders(url: string) {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

### مرجع `PluginContext`

يوضّح الجدول التالي الخصائص والدوال المتاحة في `PluginContext`:

```props
- name: root
  type: "HTMLElement"
  description: عنصر DOM الجذري حيث يتم تركيب شاشة Aether.

- name: state
  type: "Record<string, any>"
  description: وكيل مخزن الحالة التفاعلية (`Aether.state`).

- name: evalExpr
  type: "(expr: Expr, ctx?: Record<string, any>) => any"
  description: يقيّم تعبير Aether مترجمًا مقابل الحالة المحلية أو حالة الشاشة.

- name: executeAction
  type: "(action: Action) => void"
  description: يرسل إجراء Aether تصريحيًا.

- name: fetch
  type: "(url: string, init?: RequestInit) => Promise<Response>"
  description: غلاف `fetch` مزوّد بأدوات قياس يطبّق ترويسات الإضافات المسجَّلة والبرمجيات الوسيطة.

- name: updateTextNode
  type: "(node: Node, val: unknown) => void"
  description: يحدّث قيمة عقدة نصية في DOM.
```

## الأمان وعزل JavaScript (Sandboxing)

يعزل Aether النصوص البرمجية غير الموثوقة عبر الويب وAndroid وiOS بشكل افتراضي:

* **الجوال (Android وiOS)**: يتم تنفيذ النصوص البرمجية الديناميكية على المسارات غير الموثوقة داخل مثيلات معزولة من محرك Boa مع حدود مقيدة للذاكرة والتكرار العودي، دون الوصول إلى نظام ملفات المضيف أو واجهات برمجة تطبيقات نظام التشغيل.
* **الويب**: تعمل النصوص البرمجية غير الموثوقة داخل إطار `<iframe>` معزول ذي أصل `null` (`sandbox="allow-scripts"`)، مما يمنع الوصول المباشر إلى DOM أو قراءة ملفات تعريف الارتباط أو الوصول إلى التخزين على أصل المضيف.
* **تعبيرات CEL التصريحية**: تُترجم الروابط التفاعلية القياسية والتعبيرات الحسابية والتنسيق الشرطي إلى أشجار بناء جملة مجردة (AST) للغة CEL يتم تقييمها مباشرةً دون تحميل بيئة عزل النصوص البرمجية.

### طبقات محاكاة إمكانات بيئة العزل

تتواصل النصوص البرمجية التي تعمل داخل بيئة العزل مع بيئة تشغيل المضيف عبر استدعاءات RPC منظَّمة باستخدام `postMessage` مع القيود التالية:

* **الحالة التفاعلية**: يتم التحقق من صحة تغييرات الحالة ودمجها كفروق (Deltas) بصيغة JSON في مخزن حالة المضيف.
* **التخزين والجلسة**: تتلقى النصوص البرمجية المعزولة وكلاء تخزين مؤقتين في الذاكرة ولا يمكنها قراءة `window.localStorage` أو ملفات تعريف ارتباط المضيف.
* **التنقل**: يمكن للنصوص البرمجية المعزولة تشغيل التنقل النسبي داخل التطبيق (`Aether.navigate("/route")`)، بينما يتم حظر عمليات إعادة التوجيه الخارجية وعناوين URL من نوع `javascript:`.
* **واجهات برمجة تطبيقات الجهاز**: تخضع الإجراءات غير الحساسة مثل الاهتزازات اللمسية والكتابة في الحافظة لتحديد المعدل والحد الأقصى للطول، بينما يتم حظر الإجراءات الحساسة مثل التقاط الكاميرا وقراءة الحافظة على المسارات غير الموثوقة.

### تكوين المسارات الموثوقة

أعلن عن المسارات الموثوقة لتطبيقك ضمن `sandbox.trusted_routes` في `aether_app_config.json` (مسارات Markdown بامتداد `.md` لا تُصدر أبدًا نصوصًا برمجية للمستخدم وهي موثوقة تلقائيًا):

```json
{
  "sandbox": {
    "trusted_routes": [
      "index.tsx",
      "studio/*"
    ]
  }
}
```

## الإبلاغ عن أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط بيئة تشغيل الويب الأخطاء من جانب العميل وتعيد توجيهها إلى خادم التطوير تلقائيًا:

* **الأصول المفقودة (404s)**: تبلغ عن عمليات تحميل الأصول الفاشلة (`<img>` و`<script>` و`<link>`).
* **أخطاء الشبكة**: تبلغ عن استجابات HTTP من الفئتين `4xx` و`5xx` الناتجة عن استدعاءات `fetch`.
* **الاستثناءات غير الملتقطة**: تلتقط أخطاء JavaScript غير المعالجة وحالات رفض الوعود (Promises) غير المعالجة.

تظهر الأحداث الملتقطة في علامة التبويب **Console** في Studio ويمكن الاستعلام عنها من الطرفية باستخدام `bin/aether logs`.
