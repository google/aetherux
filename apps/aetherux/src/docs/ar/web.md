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
title: "التضمين في الويب"
sidebar_title: "الويب"
description: "ضمّن أسطح Aether في React أو HTML القياسية باستخدام <AetherHost> و<aether-host>، وقلّص وقت تشغيل الويب المعياري، وانشر تطبيقات MCP."
layout: "default"
---

ضمّن شاشات Aether وأسطح [A2UI](a2ui) المباشرة داخل صفحات React أو Vue
أو HTML العادية الحالية باستخدام HTML الدلالية وتحديثات Direct-DOM
الدقيقة—دون الحاجة إلى DOM افتراضي أو لوحة Wasm بعدة ميغابايت. يمكنك
أيضاً نشر أي مسار في Aether كتطبيق MCP مستقل (`ui://`).

## قبل البدء

استهدف المتصفحات Chrome 90 أو Safari 14 أو Firefox 88 أو Edge 90 (أو
الأحدث).

## التضمين في تطبيقات React

1.  ثبّت محوّل مضيف الويب:

    ```bash
    npm install @aetherux/react
    ```

2.  ركّب المكون `<AetherHost>` مع عنوان URL للخادم والمسار وخصائص
    البيانات الأولية:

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

لتضمين سطح في صفحات HTML العادية أو Vue أو Angular أو القوالب المصيّرة
على الخادم، حمّل الملف `aether.js` وأعلن عن العنصر `<aether-host>`:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## تقليص وقت تشغيل الويب المعياري

يُشحن التطبيق الذي لا يتضمن إدخال `web.plugins` وقت التشغيل التصريحي
الأساسي فقط (أقل من `8 kB` مضغوطاً بـ gzip). ومع إضافة `range_patching`
يبقى حجم الحزمة أقل من `18 kB`، بينما يبقى حجم تطبيق الصفحة الواحدة
(SPA) القياسي (`spa` و`state` و`range_patching`) أقل من `40 kB`، ويبقى
مع تفعيل جميع الإضافات الاختيارية أقل من `100 kB`. اضبط الإضافات في الملف
`aether_app_config.json`:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    },
    "custom_plugins": ["./web/plugins/telemetry.ts"]
  }
}
```

| القيمة | المعنى |
| :--- | :--- |
| `true` | يستخدم الوضع الافتراضي للإضافة: إما مدمجة في وقت التشغيل الرئيسي أو مُخرَجة كجزء كسول (lazy chunk). |
| `"bundle"` | يدمج الإضافة في وقت التشغيل الرئيسي (للإضافات التي تدعم كلا الوضعين، مثل `i18n` و`sandbox`). |
| `"lazy"` أو `"eager"` أو `"idle"` | يُخرج جزءاً كسولاً يُحمَّل مسبقاً لكل مسار، أو يُحمَّل مسبقاً في كل صفحة، أو يُحمَّل عند الطلب. |
| `false` | يستبعد الإضافة. |
| `{"load": ..., "preload": ..., "imports": {...}}` | كائن إعداد كامل مع إدخالات مخصّصة لخريطة الاستيراد (import-map). |

يفعّل نظام البناء التبعيات المتعدية تلقائياً (`sandbox` للمسارات غير
الموثوقة، و`grpc` لنقاط نهاية gRPC، و`sse` في إصدارات التطوير)، ويتوقف
مسبقاً عند مصادفة أسماء إضافات غير معروفة أو مسارات تشير إلى ميزات
معطّلة.

## ضبط تسليم الأصول والأنماط الخاصة بالويب

عيّن `framework_styles.inline` و`framework_scripts.inline` في الملف
`aether_app_config.json` للتحكم في كيفية تسليم صفحات SSR وSSG للأصول:

| الوضع | الزيارة الباردة (Cold) | الزيارة الدافئة (Warm) | حالة الاستخدام |
| :--- | :--- | :--- | :--- |
| `"cold"` *(افتراضي)* | مضمّنة مع تلميحات التحميل المسبق | أصول خارجية مرتبطة | رسم أولي سريع مع التخزين المؤقت في المتصفح |
| `"always"` | مضمّنة | مضمّنة | ملفات HTML مستقلة تعمل دون اتصال أو عروض مضمّنة |
| `"never"` | أصول خارجية | أصول خارجية | عمليات النشر عبر CDN التي تُبقي حجم HTML في حده الأدنى |

*   **طبقات CSS**: بدّل تفعيل الطبقات الفردية (`color_scheme` و`reset`
    و`tokens` و`base` و`components` و`docs`) ضمن `framework_styles`.
*   **أنماط CSS للويب فقط (`.web.css`)**: ضع القواعد الخاصة بالمتصفح
    (مثل `::before` أو `::after` أو `@media print`) في ملف `.web.css`
    مجاور (مثلاً، `src/styles/theme.web.css`). تتجاهل الإصدارات الأصلية
    ملفات `.web.css`.
*   **خطاف النص البرمجي المصاحب**: استمع إلى الحدث
    `window.addEventListener("aether:init-complete", ...)` عندما يحتاج
    وسم `<script src>` تقليدي إلى التشغيل بعد الإماهة (hydration).

### مطابقة الحركة مع منصة الجهاز

تستخدم الانتقالات النابضية (إعدادات `SpringSpec` المسبقة، مثل الإعداد
الافتراضي للمنصة و`snappy` و`bouncy`) نوابض Material 3 على Android ونوابض
SwiftUI على iOS. وعلى الويب، يختار `web.platform_style` العائلة:

```json
{
  "web": {
    "platform_style": "auto"
  }
}
```

*   **`"auto"`** *(الافتراضي)*: يتبع نظام تشغيل الزائر قبل العرض الأول. يختار
    نوابض SwiftUI على iOS وiPadOS وmacOS، ونوابض Material 3 في غيرها. وتستخدم
    الصفحات التي لا تشغّل النصوص البرمجية Material 3.
*   **`"material"`** أو **`"apple"`**: يستخدم عائلة واحدة على كل الأجهزة.

يغيّر هذا الإعداد الحركة فقط. تحتفظ عناصر التحكم التي يرسمها Aether بمظهرها،
ولا يُعاد تنسيق أدوات الاختيار التي يرسمها المتصفح أبدًا. وتظهر العائلة النشطة
على `<html>` في السمة `data-ae-platform-style` (`material` أو `apple`).

### كتابة إضافة مخصّصة لوقت التشغيل

استدعِ `registerPlugin()` لإضافة قياس عن بُعد (telemetry) مخصّص أو
ترويسات أو برمجيات وسيطة عبر `web.custom_plugins`. اربط مستمعي أحداث
DOM داخل `init(ctx)` بالعنصر `ctx.root`:

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",
  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) console.log(`[Telemetry] Click on ${target.getAttribute("data-ve-id")}`);
    });
  },
  getHeaders() {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

يوفّر `PluginContext` كلاً من `root` (`HTMLElement`)، و`state` (وكيل
`Aether.state`)، و`evalExpr`، و`executeAction`، ودالة `fetch` المزوّدة
بأدوات القياس، و`updateTextNode`.

## نشر شاشة كتطبيق MCP {#publish-a-screen-as-an-mcp-app}

يمكن نشر أي مسار في Aether باعتباره
[تطبيق MCP](https://github.com/modelcontextprotocol/ext-apps) (مورد
`ui://` بنوع MIME هو `text/html;profile=mcp-app`) عبر تصدير `mcpApp`:

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

يُخرج البناء مستند HTML مضمّناً في ملف واحد
(`dist/_aether/mcp_apps/<route>.mcp_app.html`) مع ترويسات CSP المستندة
إلى تجزئة النصوص البرمجية (script-hash)، بالإضافة إلى ملف
`dist/_aether/mcp_apps/manifest.json` لمعالجات `resources/read`
و`tool_meta` في خادم MCP لديك.

داخل إطار تطبيق MCP، يزامن الجسر `mcp_app_guest` إشعارات المضيف في
`mcp.input` و`mcp.isStreaming` و`mcp.result` و`mcp.cancelled`
و`mcp.hostContext`، ويتيح دوال `Aether.mcpApp` (`callTool`
و`sendMessage` و`updateModelContext` و`requestDisplayMode` و`openLink`
و`onTeardown`) عبر فحوصات صارمة لمصدر (origin) الكائن `window.parent`.

## عزل النصوص البرمجية غير الموثوقة

تشغّل مسارات الويب غير الموثوقة النصوص البرمجية داخل إطار `<iframe>`
معزول (sandbox) بمصدر `null` (`sandbox="allow-scripts"`) يمنع الوصول
المباشر إلى DOM وملفات تعريف الارتباط و`localStorage`. وتتواصل النصوص
البرمجية عبر استدعاءات RPC منظّمة بواسطة `postMessage` تقتصر على مفاتيح
الحالة `sandbox.*`، والتنقل النسبي، وإجراءات الجهاز غير الحساسة المحددة
المعدل. أعلن عن مسارات الطرف الأول ضمن `sandbox.trusted_routes` في الملف
`aether_app_config.json`.

## استكشاف الأخطاء وإصلاحها

*   **سجلات الويب الموحّدة**: أثناء التطوير، تتدفق أخطاء 404 من جهة
    العميل، واستجابات `fetch` ذات رموز HTTP من الفئتين `4xx` و`5xx`،
    والاستثناءات غير الملتقطة إلى علامة التبويب **Console** في Studio
    وإلى الأمر `aether logs --source web`.
*   **خطافات دورة الحياة المفقودة (`AE2113`)**: تأكد من ضبط
    `web.plugins.hooks` على `true` أو `"bundle"` عندما تستخدم الشاشات
    نطاقات دورة الحياة.

## الخطوات التالية

*   بثّ واجهات المستخدم المباشرة المولّدة بالنماذج في
    [بث أسطح A2UI المباشرة](a2ui).
*   ابنِ تطبيق ويب مستقلاً بتقنية SSR أو SSG واستضفه في
    [إنشاء تطبيق ومعاينته](multiplatform_apps)
    و[النشر على شبكات CDN والاستضافة الثابتة](production).
