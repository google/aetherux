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

يترجم Aether الشاشات إلى ترميز HTML دلالي دون شجرة DOM افتراضية (VDOM)، وأنماط
CSS محددة النطاق، وتحديثات نطاقات DOM دقيقة—دون إرسال لوحة رسم Wasm بحجم عدة
ميغابايت إلى المتصفح على الإطلاق. يمكنك تضمين شاشات Aether داخل تطبيقات React أو
Vue أو HTML القياسية القائمة، أو نشر شاشات فردية بوصفها تطبيقات MCP مستقلة
بذاتها (`ui://`)، أو نشر تطبيق ويب مستقل مع العرض من جانب الخادم (SSR) وإنشاء
المواقع الثابتة (SSG).

## التضمين في تطبيقات React

لتركيب شاشة Aether أو سطح [A2UI](a2ui) مباشر داخل تطبيق React قائم، ثبِّت محوّل
مضيف الويب:

```bash
npm install @aetherux/react
```

اعرض المكوّن `<AetherHost>` مع المسار المستهدف وخصائص البيانات الأولية:

<!-- snippet: host -->

```tsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({
  cartId,
  user,
}: {
  cartId: string;
  user: Record<string, unknown>;
}) {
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

يمكنك أيضًا تضمين أي شاشة Aether في صفحات HTML القياسية أو قوالب Vue أو Angular
أو القوالب المعروضة من جانب الخادم باستخدام العنصر المخصّص `<aether-host>`:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## نشر تطبيقات ويب مستقلة جديدة بالكامل (greenfield)

بالنسبة إلى تطبيقات الويب الجديدة بالكامل (greenfield)، يقدّم Aether صفحات HTML
دلالية مترجمة مقترنة ببيئة تشغيل العميل المعيارية (`aether.js`، بحجم يقارب 7.5
كيلوبايت بعد ضغط gzip للنواة):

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

### العرض المسبق لصفحات HTML الثابتة لتحسين محركات البحث (SEO)

عند تشغيل `bin/aether build --mode production`، يعرض Aether مسبقًا ملفات HTML
ثابتة لكل مسار داخل `dist/`، بحيث تتلقى برامج زحف محركات البحث ومعاينات الروابط
صفحات HTML دلالية كاملة وقابلة للوصول دون الحاجة إلى تنفيذ JavaScript من جانب
العميل.

## ضبط تسليم الأصول والتضمين المباشر

تحكَّم في كيفية تسليم أوراق أنماط إطار العمل والنصوص البرمجية لبيئة التشغيل
أثناء العرض من جانب الخادم (SSR) وإنشاء المواقع الثابتة (SSG) في
`aether_app_config.json`:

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

### اختيار استراتيجية التضمين المباشر

يدعم كل من `framework_styles.inline` و`framework_scripts.inline` ثلاثة أوضاع
للتسليم، يلخّصها الجدول التالي:

| الاستراتيجية   | الزيارة الباردة   | الزيارة الدافئة    | حالة الاستخدام     |
:                : (العرض الأول)     : (العروض اللاحقة)   : الموصى بها         :
| :------------- | :---------------- | :----------------- | :----------------- |
| **`"cold"`**   | مضمَّن مباشرةً في | مرتبط كأصول خارجية | تطبيقات الويب التي |
: *(افتراضي)*    : HTML الأولي مع    : (`<link>`          : توازن بين سرعة     :
:                : روابط تحميل مسبق  : و`<script src>`)   : العرض الأول        :
:                : لتهيئة ذاكرة      :                    : والتخزين المؤقت في :
:                : التخزين المؤقت    :                    : المتصفح            :
:                : لبروتوكول HTTP    :                    :                    :
| **`"always"`** | مضمَّن مباشرةً في | مضمَّن مباشرةً في  | صفحات HTML         |
:                : HTML              : HTML               : المستقلة ذات الملف :
:                :                   :                    : الواحد (الوثائق    :
:                :                   :                    : غير المتصلة        :
:                :                   :                    : بالإنترنت أو       :
:                :                   :                    : المعاينات أو عروض  :
:                :                   :                    : الويب المضمّنة)    :
| **`"never"`**  | مرتبط كأصول       | مرتبط كأصول خارجية | عمليات النشر عبر   |
:                : خارجية (`<link>`  : (`<link>`          : CDN حيث ينبغي      :
:                : و`<script src>`)  : و`<script src>`)   : إبقاء حمولات HTML  :
:                :                   :                    : في حدها الأدنى     :

*   **`"cold"` (افتراضي)**: يضمّن `<style>` داخل `<head>` و`aether.js` داخل
    `<script type="module">` عند البدء البارد، مع إصدار
    `<link rel="preload" as="style">` و`<link rel="modulepreload">` للملفات
    المجزأة حسب المحتوى حتى تعيد عمليات التنقل اللاحقة استخدام ذاكرة التخزين
    المؤقت للمتصفح.
*   **`"always"`**: يضمّن بيئة تشغيل إطار العمل وأوراق الأنماط مباشرةً في مستند
    HTML مع كل طلب دون أي جلب خارجي لأصول إطار العمل.
*   **`"never"`**: يشير دائمًا إلى الأصول الخارجية المجزأة حسب المحتوى ضمن
    `/_aether/styles/` و`/_aether/scripts/`.

### ضبط طبقات أوراق الأنماط

يتيح لك الكائن `framework_styles` تفعيل طبقات CSS المدمجة أو تعطيلها بشكل انتقائي:

```props
- name: color_scheme
  type: "boolean"
  default: "true"
  description: يُصدر تصريحات نظام ألوان النظام وقواعد الوسائط `prefers-color-scheme`.

- name: reset
  type: "boolean"
  default: "true"
  description: يُصدر قواعد إعادة تعيين أبعاد الصناديق (`box-sizing`) والخطوط ومنفذ العرض.

- name: tokens
  type: "boolean"
  default: "true"
  description: يُصدر خصائص CSS المخصّصة المولَّدة من `src/styles/tokens.json`.

- name: base
  type: "boolean"
  default: "true"
  description: يُصدر أنماط الحاويات الأساسية وعناصر التخطيط الأساسية.

- name: components
  type: "boolean"
  default: "true"
  description: يُصدر أنماط المكونات المدمجة وعناصر النماذج الأساسية (`button` و`input` و`select` و`dialog` وغيرها).

- name: docs
  type: 'boolean | "auto"'
  default: '"auto"'
  description: يُصدر أنماط الخطوط والجداول والتنبيهات وتمييز بناء الجملة الخاصة بوثائق Markdown (تضمّنها القيمة `"auto"` فقط عند وجود مسارات Markdown؛ وتقبل أيضًا `true` أو `false`).
```

### تنسيق النصوص البرمجية المرافقة

تُنفَّذ النصوص البرمجية المرافقة الكلاسيكية `<script src>` المصرَّح عنها عبر
`script_urls` أثناء تحليل HTML قبل تشغيل النصوص البرمجية للوحدات (Modules). وإذا
كان النص البرمجي المرافق يحتاج إلى التشغيل بعد انتهاء Aether من تهيئة الصفحة
(Hydration)، فاستمع إلى الحدث `aether:init-complete`:

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## إضافة أنماط خاصة بالويب فقط باستخدام `.web.css`

ترث تطبيقات Aether أنماطًا متعددة المنصات مترجمة من `tokens.json` وملفات CSS
العامة. وعندما يتطلب هدف الويب قواعد CSS خاصة بالمتصفح لا تنطبق على بيئات
التشغيل الأصلية (مثل قوالب CSS Grid المعقدة، أو قواعد الطباعة `@media`، أو
العناصر الزائفة `::before` و`::after`)، ضع تلك القواعد في ملف `.web.css` مرافق.

بالنسبة إلى أي ورقة أنماط مصرَّح عنها في `aether_app_config.json` (على سبيل
المثال، `styles/theme.css`)، يجمّع Aether تلقائيًا ملف `styles/theme.web.css`
المطابق عند البناء للويب:

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Android, iOS, Web, and Flutter)
    └── theme.web.css    # Web-only styles
```

تُدرَج القواعد الموجودة في ملفات `.web.css` في إصدارات الويب ويُتجاهَل أمرها
أثناء ترجمة العملاء الأصليين.

## تقليص بيئة تشغيل الويب المعيارية

يبني كل تطبيق بيئة تشغيل ويب مخصّصة من خريطة `web.plugins` في ملف
`aether_app_config.json` الخاص به. ولا يضمّن التطبيق الخالي من `web.plugins` سوى
نواة بيئة التشغيل (حوالي 7.5 كيلوبايت بعد ضغط gzip)؛ بينما تضيف كل إضافة تفعّلها
ما تستخدمه مساراتك فقط:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    }
  }
}
```

يسرد الجدول التالي القيم المدعومة لكل مدخل إضافة:

| القيمة                         | المعنى                                      |
| :----------------------------- | :------------------------------------------ |
| `true`                         | تستخدم الوضع الافتراضي للإضافة: مدمجة في    |
:                                : بيئة التشغيل الرئيسية، أو مصدَّرة كجزء كسول :
:                                : التحميل للإضافات التي تُحمَّل عند الطلب     :
:                                : (`canvas2d` و`media` وغيرهما).              :
| `"bundle"`                     | تدمج الإضافة في بيئة التشغيل الرئيسية       |
:                                : (للإضافات التي تدعم الوضعين معًا، مثل       :
:                                : `i18n` و`sandbox`).                         :
| `"lazy"`، `"eager"`، `"idle"`  | تُصدر جزءًا كسولاً يُحمَّل مسبقًا بواسطة    |
:                                : المسارات التي تستخدمه، أو يُحمَّل مسبقًا في :
:                                : كل صفحة، أو يُحمَّل عند الطلب دون تحميل     :
:                                : مسبق.                                       :
| `false`                        | تستبعد الإضافة.                             |
| `{"load": ..., "preload": ..., | كائن إعداد كامل مع مدخلات مخصّصة لخريطة     |
: "imports"\: {...}}`            : الاستيراد (`importmap`).                    :

يفعّل البناء الاعتماديات المطلوبة تلقائيًا ويسجّل السبب:

*   متطلبات الإضافات المتعدية (على سبيل المثال، تفعّل `actions` الإضافة
    `range_stream`).
*   الإضافة `sandbox` متى تضمّن التطبيق مسارًا خارج `sandbox.trusted_routes`
    (وتظل مفعّلة ما لم يكن الإعداد `"trusted_routes": ["*"]`).
*   الإضافة `grpc` لنقاط النهاية التي تحمل `"web": "grpc"`، والإضافة
    `notifications` عند تفعيل `notifications`.
*   الإضافة `sse` في إصدارات التطوير للتحديثات المباشرة في Aether Studio، حتى
    عندما تضبطها `web.plugins` على `false`. ولا تتضمن إصدارات الإنتاج `sse` إلا
    عند ضبطها صراحةً.

لا تتطلب مستندات Markdown المركَّبة (`markdown_mounts`) إضافة مخصّصة—إذ تُترجَم
إلى شاشات قياسية، ويتحقق البناء من الإضافات التي يستخدمها غلاف التوثيق (`state`
و`forms` و`range_patching` و`overlays`) لكل مسار. ويؤدي أي خطأ في الإعداد إلى
إيقاف البناء مبكرًا مع تقرير كامل بأسماء الإضافات غير المعروفة أو أوضاع التحميل
غير الصالحة أو المسارات التي تشير إلى ميزات معطّلة.

تعمل إصدارات الإنتاج (`bin/aether build --mode production`، أو بناء Bazel مع
`-c opt`) على تصغير حجم النصوص البرمجية، وإزالة عبارات `console.*` و`debugger`،
وإصدار ملفات مضغوطة بصيغة gzip ضمن `dist/_aether/scripts/` (`aether.<hash>.js`
و`plugins/<name>.<hash>.js` و`runtime.json`). ويقدّم Aether Studio بيئة التشغيل
المستقلة الخاصة به من المسار `/_aether/studio`، ويمكنك تضمين نسخة للقراءة فقط من
Studio للمضيفات الثابتة بضبط `"studio": {"static": true}`.

## كتابة إضافات ويب مخصّصة

وسِّع بيئة تشغيل الويب بآليات مخصّصة للقياس عن بُعد أو التسجيل أو ترويسات
الطلبات أو البرمجيات الوسيطة للحالة عن طريق تسجيل إضافات مخصّصة.

### ضبط الإضافات المخصّصة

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

يترجم المجمِّع كل مدخل في `web.custom_plugins` إلى وحدة ES مستقلة
(`/_aether/scripts/plugins/<name>.<hash>.js`) ويسجّل `"aether/plugins/<name>"`
في وسوم `<script type="importmap">` و`<link rel="modulepreload">` الخاصة بالصفحة
تلقائيًا. وتُعدّ أسماء الإضافات المدمجة في `client/web/runtime/plugins.json`
محجوزة.

### تأليف إضافة مخصّصة

استدعِ `registerPlugin()` لتسجيل كائن إضافة يتلقى `PluginContext` عند التهيئة.
اربط مراقبي DOM داخل `init(ctx)` بالعنصر `ctx.root` بدلاً من افتراض أن
`document.body` جاهز ومأهول وقت تقييم الوحدة:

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

يصف الجدول التالي الخصائص والدوال المتاحة في `PluginContext`:

```props
- name: root
  type: "HTMLElement"
  description: عنصر DOM الجذري حيث تُركَّب شاشة Aether.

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

## نشر شاشة بوصفها تطبيق MCP

يمكن نشر أي شاشة Aether بوصفها
[تطبيق MCP](https://github.com/modelcontextprotocol/ext-apps) (SEP-1865)—وهو
مورد `ui://` من النوع `text/html;profile=mcp-app` يعرضه مضيف الوكيل داخل إطار
معزول إلى جانب استدعاء الأداة. صدِّر البيانات الوصفية للمورد من شاشتك:

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

### مخرجات البناء

لكل مسار يُترجَم مع تصدير `mcpApp`، تكتب الأداة `tools/build_app.py` مخرجين:

*   **`dist/_aether/mcp_apps/<route>.mcp_app.html`**: مستند HTML واحد مستقل
    بذاته يحتوي على الترميز المعروض من جانب الخادم للمسار مع تضمين جميع أوراق
    الأنماط، والنصوص البرمجية لبيئة التشغيل، والإضافات المحمَّلة مسبقًا، وجسر
    `mcp_app_guest`، بالإضافة إلى سياسة أمان محتوى (CSP) صارمة عبر وسم `<meta>`
    تتضمن تجزئات النصوص البرمجية ونطاقات `mcpApp.csp`.
*   **`dist/_aether/mcp_apps/manifest.json`**: بيان يسرد كل مورد `ui://` وكتلة
    `tool_meta` لخادم MCP الذي ينشرها:

```json
[
  {
    "uri": "ui://flights/seat-map",
    "mimeType": "text/html;profile=mcp-app",
    "path": "flights/seat_map.mcp_app.html",
    "route": "/flights/seat_map",
    "_meta": {
      "ui": {
        "csp": {
          "connectDomains": ["https://api.flights.example"],
          "resourceDomains": [],
          "frameDomains": [],
          "baseUriDomains": []
        },
        "permissions": { "clipboardWrite": {} },
        "prefersBorder": false
      }
    },
    "tool_meta": {
      "ui": { "resourceUri": "ui://flights/seat-map", "visibility": ["model", "app"] }
    },
    "entrypoints": []
  }
]
```

أرجِع محتويات ملف HTML من `resources/read` مع إرفاق `_meta`، وضمِّن `tool_meta`
داخل `_meta` لكل أداة تعرض المورد. حافظ على المعالجات تصريحية (أو أدرج المسار في
`sandbox.trusted_routes`) واستخدم عناوين URL مطلقة للأصول مدرجة في
`csp.resourceDomains` حتى تعمل الحزمة بسلاسة داخل بيئة عزل المضيف.

### التواصل مع مضيف الوكيل

تنشط الإضافة `mcp_app_guest` فقط داخل إطار تطبيق MCP
(`window.__AE_MCP_APP__ === true` أو `?aether_mcp_app=1`)، وتُكمل مصافحة
`ui/initialize` (`2026-01-26`)، وتطبّق متغيرات سمة المضيف، وتزامن إشعارات المضيف
مع مفاتيح الحالة المحجوزة `mcp.*`:

مفتاح الحالة      | يُعيَّن بواسطة
:---------------- | :------------------------------------------------
`mcp.input`       | `tool-input-partial` و`tool-input` (وسائط الأداة)
`mcp.isStreaming` | `true` أثناء تدفق وسائط الأداة الجزئية
`mcp.result`      | `tool-result` (حمولة `CallToolResult`)
`mcp.cancelled`   | `tool-cancelled`
`mcp.hostContext` | `ui/initialize` و`host-context-changed`

عاود الاتصال بمضيف الوكيل باستخدام `Aether.mcpApp` (أو تصريحيًا باستخدام
`Aether.host('callTool', { name, arguments })`):

```typescript
await Aether.mcpApp.callTool("get_seats", { flightId: "UA123" });
await Aether.mcpApp.sendMessage("Book seat 12A");
await Aether.mcpApp.updateModelContext({ structuredContent: { seat: "12A" } });
await Aether.mcpApp.requestDisplayMode("fullscreen");
await Aether.mcpApp.openLink("https://flights.example/help");
Aether.mcpApp.onTeardown(async () => { /* save drafts */ });
```

يتحقق جسر الضيف بصرامة من أصل `window.parent` (فلا يرسل رسائل أبدًا إلى `"*"`)،
ويستنسخ الحمولات الواردة إلى كائنات JSON مجردة لمنع تلويث النموذج الأولي
(prototype pollution)، ويُبلِغ عن تغييرات الأبعاد عبر `ResizeObserver`، ويشغّل
دوال رد النداء `onTeardown` عند تلقي `ui/resource-teardown`.

## عزل نصوص JavaScript غير الموثوقة

يعزل Aether النصوص البرمجية غير الموثوقة عبر **Android وiOS والويب وFlutter**
افتراضيًا:

*   **العملاء الأصليون (Android وiOS وFlutter)**: تُنفَّذ النصوص البرمجية
    الديناميكية على المسارات غير الموثوقة داخل مثيلات معزولة من محرك Boa بحدود
    مقيدة للذاكرة والتكرار العودي، دون أي وصول إلى نظام ملفات المضيف أو واجهات
    برمجة تطبيقات نظام التشغيل.
* **الويب**: تعمل النصوص البرمجية غير الموثوقة داخل إطار `<iframe>` معزول ذي أصل `null` (`sandbox="allow-scripts"`)، مما يمنع الوصول المباشر إلى DOM أو قراءة ملفات تعريف الارتباط أو الوصول إلى التخزين على أصل المضيف.
*   **تعبيرات CEL التصريحية**: تُترجَم الارتباطات التفاعلية والتعبيرات الحسابية
    والتنسيق الشرطي إلى أشجار بناء جملة مجردة (AST) للغة CEL تُقيَّم مباشرةً دون
    تحميل بيئة عزل النصوص البرمجية.

### طبقات محاكاة قدرات بيئة العزل

تتواصل النصوص البرمجية التي تعمل داخل بيئة العزل مع بيئة تشغيل المضيف عبر
استدعاءات RPC منظَّمة باستخدام `postMessage` ضمن أربعة حدود:

*   **الحالة التفاعلية**: يُتحقَّق من صحة تغييرات الحالة وتُدمج كفروق JSON في
    مفاتيح `sandbox.*`.
* **التخزين والجلسة**: تتلقى النصوص البرمجية المعزولة وكلاء تخزين مؤقتين في الذاكرة ولا يمكنها قراءة `window.localStorage` أو ملفات تعريف ارتباط المضيف.
*   **التنقل**: يمكن للنصوص البرمجية المعزولة تشغيل التنقل النسبي داخل التطبيق
    (`Aether.navigate("/route")`)، بينما تُحظَر عمليات إعادة التوجيه الخارجية
    العشوائية وعناوين URL من نوع `javascript:`.
*   **واجهات برمجة تطبيقات الجهاز**: تخضع الإجراءات غير الحساسة مثل الاهتزازات
    اللمسية والكتابة في الحافظة لتحديد المعدل والحد الأقصى للطول، بينما تُحظَر
    الإجراءات الحساسة مثل التقاط الكاميرا وقراءة الحافظة على المسارات غير
    الموثوقة.

### ضبط المسارات الموثوقة

صرِّح عن مسارات الطرف الأول الموثوقة لتطبيقك ضمن `sandbox.trusted_routes` في
`aether_app_config.json` (لا تُصدر مسارات Markdown بامتداد `.md` نصوصًا برمجية
للمستخدم أبدًا وتُعدّ موثوقة تلقائيًا):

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

## فحص أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط بيئة تشغيل الويب الأخطاء من جانب العميل وتعيد توجيهها إلى خادم التطوير تلقائيًا:

*   **الأصول المفقودة (404s)**: تُبلِغ عن إخفاقات تحميل الأصول (`<img>`
    و`<script>` و`<link>`).
*   **أخطاء الشبكة**: تُبلِغ عن استجابات HTTP من الفئتين `4xx` و`5xx` الناتجة عن
    استدعاءات `fetch`.
* **الاستثناءات غير الملتقطة**: تلتقط أخطاء JavaScript غير المعالجة وحالات رفض الوعود (Promises) غير المعالجة.

تظهر الأحداث الملتقطة في علامة التبويب **Console** داخل Studio، ويمكن الاستعلام
عنها من الطرفية باستخدام `bin/aether logs`.
