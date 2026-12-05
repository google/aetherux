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
title: "بث أسطح A2UI المباشرة"
sidebar_title: "بث أسطح A2UI المباشرة"
description: "صرّف وبثّ أسطح A2UI Express (.a2ui) وأسطح A2UI v1.0 بصيغتي JSON وJSONL من وكيل مباشرةً داخل تطبيقات أصلية على Android وiOS والويب وFlutter وReact Native."
tags: [a2ui, genui, streaming, agents, mcp, usetool]
layout: "default"
---

بثّ استجابات A2UI المولّدة من النموذج مباشرةً إلى عروض أصلية في Jetpack
Compose وSwiftUI وHTML وFlutter وReact Native باستخدام `AetherHost`.
يصرّف Aether كلاً من تنسيق A2UI v1.0 JSON القياسي وتنسيق A2UI Express
المضغوط (`.a2ui`) على الخادم، ولا يحدّث عبر الشبكة سوى العُقد المتغيّرة
داخل بيئة معزولة.

![بطاقة حجز المطعم نفسها من ملف booking.a2ui.json معروضة بشكل أصلي جنباً إلى جنب عبر Android Jetpack Compose وiOS SwiftUI وواجهة HTML الدلالية للويب](/images/docs/native_embed_platforms.png)

## قبل البدء

*   ضمّن `AetherHost` (أو `<aether-host>` على الويب) في تطبيقك المضيف.
    راجع [تضمين واجهة مستخدم مولّدة بالذكاء الاصطناعي](quickstart).
*   أدرج نقطة نهاية خادمك ضمن `sandbox.allowed_rpc` في ملف
    `aether_app_config.json` (على سبيل المثال، `"/api/a2ui"`) لتمكين
    أزرار الوكيل غير الموثوقة من إرسال إجراءات الخادم بأمان.

## اختر تنسيق واجهة المستخدم الوكيلة

يصرّف Aether ثلاثة تنسيقات للتأليف إلى بروتوكول النقل الأصلي نفسه:

| التنسيق | استهلاك الرموز (Tokens) | متى يُستخدم |
| :--- | :--- | :--- |
| **A2UI Express (`.a2ui`)** | رموز أقل بنسبة 51% وأسطر أقل بنسبة 77% مقارنةً بـ A2UI JSON | لبث البطاقات والنماذج والنوافذ الحوارية منخفضة الكمون من نموذج لغة كبير حيث تُعدّ تكلفة رموز الإخراج وزمن ظهور الإطار الأول عاملَين حاسمَين. يتحوّل ذهاباً وإياباً دون أي فقدان للبيانات مع A2UI v1.0 JSON. |
| **A2UI JSON وJSONL (`.a2ui.json`، `.a2ui.jsonl`)** | مظروف النقل القياسي لبروتوكول A2UI v1.0 | للتشغيل البيني المباشر مع وكلاء [A2UI v1.0](https://a2ui.org) الحاليين وخوادم الأدوات وقنوات الرسائل. |
| **Compose أو SwiftUI أو JSX أو Flutter** | رموز أقل بنحو 36% مقارنةً بالواجهات المنسّقة تقليدياً | لتأليف الشاشات التي تحتاج إلى تنسيقات مخصّصة، أو تعبيرات توليد القوائم، أو نقاط التوقف المتجاوبة، أو الرسم ثنائي الأبعاد على لوحة Canvas، أو حالة عميل مخصّصة. |

## قلّل رموز مخرجات الوكيل باستخدام A2UI Express

يبسّط تنسيق A2UI JSON القياسي كل عنصر واجهة إلى قائمة تجاور من المعرّفات
وكائنات التغليف المتداخلة وروابط التحقق المطوّلة. في المقابل، يحافظ
تنسيق A2UI Express (`.a2ui`) على نموذج البيانات التفاعلي نفسه (`~data`)
وشجرة المكونات (`~view`) بصياغة مدمجة وملائمة للبث.

=== "A2UI Express (.a2ui)"

```html
<a2ui surface="booking">
~data
restaurant = "Osteria Mozza"
party_size = "2"
date = "2026-07-14"
~view
<Card>
  <Column gap="md">
    <Text variant="h2">Reserve a table at {restaurant}</Text>
    <TextField label="Party size" bind="party_size" />
    <DateTimeInput label="Date" bind="date" />
    <Button variant="primary" onClick="submit_booking">
      Confirm for {party_size} guests
    </Button>
  </Column>
</Card>
</a2ui>
```

=== "A2UI v1.0 JSON (.a2ui.json)"

```json
[
  {
    "version": "v1.0",
    "createSurface": {
      "surfaceId": "booking",
      "catalogId": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"
    }
  },
  {
    "version": "v1.0",
    "updateDataModel": {
      "surfaceId": "booking",
      "path": "/",
      "value": {
        "restaurant": "Osteria Mozza",
        "party_size": "2",
        "date": "2026-07-14"
      }
    }
  },
  {
    "version": "v1.0",
    "updateComponents": {
      "surfaceId": "booking",
      "components": [
        { "id": "root", "component": "Card", "child": "col" },
        {
          "id": "col",
          "component": "Column",
          "children": ["heading", "guests", "date", "confirm"]
        },
        {
          "id": "heading",
          "component": "Text",
          "variant": "h2",
          "text": { "@call": "formatString", "args": { "value": "Reserve a table at ${/restaurant}" } }
        },
        { "id": "guests", "component": "TextField", "label": "Party size", "value": { "@path": "/party_size" } },
        { "id": "date", "component": "DateTimeInput", "label": "Date", "value": { "@path": "/date" } },
        {
          "id": "confirm",
          "component": "Button",
          "variant": "primary",
          "child": "confirm_label",
          "action": { "event": { "name": "submit_booking" } }
        },
        {
          "id": "confirm_label",
          "component": "Text",
          "text": { "@call": "formatString", "args": { "value": "Confirm for ${/party_size} guests" } }
        }
      ]
    }
  }
]
```

يحوّل Aether بين `.a2ui` وA2UI v1.0 JSON دون أي فقدان للبيانات، مما يتيح
لك توجيه النموذج باستخدام صيغة A2UI Express المدمجة مع تبادل رسائل
A2UI v1.0 JSON القياسية عبر الشبكة.

## بثّ الأجزاء التزايدية إلى `AetherHost`

عندما يبثّ وكيل في الخادم أجزاء `.a2ui` أو `.a2ui.jsonl` عبر الأحداث
المرسلة من الخادم (SSE) أو عبر WebSockets، يصرّف Aether كل جزء تزايدياً
ويرسل فقط العُقد المتغيّرة وفروق الحالة إلى مكوّن `AetherHost` المركّب:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as بث الوكيل
    participant Srv as مصرّف البث في Aether
    participant UI as AetherHost
    LLM->>Srv: بث جزء .a2ui أو JSONL
    Srv->>Srv: تصريف الجزء وحساب فروق التخطيط
    Srv-->>UI: تحديثات تزايدية للواجهة والحالة (sandbox.a2ui.*)
    UI->>Srv: نقر المستخدم على Button (SERVER_ACTION /api/a2ui)
    Srv->>LLM: مظروف إجراء العميل بتنسيق A2UI v1.0
```

على الخادم، مرّر الأجزاء الواردة من النموذج إلى
`aether_a2ui_compiler::session::Session` وسلسِل فروق `LayoutResponse`
التزايدية (أو `ActionResponse`) لإعادتها إلى العملاء المتصلين:

```rust
use aether_a2ui_compiler::session::Session;
use aether_a2ui_compiler::ACTION_URL;
use aether_common::DiagnosticSink;
use aether_server_lib::protobuf::Serialize as _;

let mut session = Session::new("/booking").with_action_url(ACTION_URL);
let mut sink = DiagnosticSink::new();
for chunk in llm_token_stream {
    if let Some(update) = session.push(&chunk, &mut sink) {
        let bytes = update.incremental_response().serialize()?;
        tx.send(bytes.to_vec()).await?;
    }
}
```

تفرض الأسطح المتدفقة ضمانَين وقت التشغيل عبر جميع المنصات:

*   **عزل الحالة داخل البيئة المعزولة**: ترتبط بيانات السطح تحت النطاق
    `sandbox.a2ui.<surfaceId>`، وهو نطاق تستطيع مسارات الوكيل غير الموثوقة
    الكتابة فيه بأمان ويمسحه Aether تلقائياً عند التنقّل.
*   **الترقيع الأصلي التزايدي**: لا تنتقل عبر الشبكة سوى العُقد وقيم
    الحالة المتغيّرة، مما يحافظ على الحركات الانتقالية وتركيز الإدخال
    وموضع التمرير على Android وiOS والويب وFlutter.

## أتح أدوات الشاشة وضمّن تطبيقات MCP

يدعم Aether التفاعل الوكيل في كلا الاتجاهين:

*   **إتاحة إجراءات الشاشة باستخدام `useTool`**: صرّح عن الأداة عبر
    `useTool("apply_coupon", { description, parameters, execute })` (أو
    اربطها بنموذج عبر `form: "<form_id>"`) لتمكين وكلاء المتصفح ونظام
    التشغيل من استدعاء إجراءات الشاشة عبر Android (`AgentTools` وميزة
    AppFunctions الاختيارية) وiOS (`Intents` وApp Intents) والويب
    (WebMCP) وFlutter (`AgentToolBridge`). وفي المسارات غير الموثوقة،
    تتطلّب الأدوات المميّزة بالخيار `consequential: true` نموذجاً مرتبطاً
    `<form>` دون تفعيل `autoSubmit` (`AE1099`) حتى يؤكّد المستخدم البشري
    الإجراء.
*   **تضمين تطبيقات MCP باستخدام `<McpApp>`**: اعرض موارد تطبيقات MCP
    التفاعلية ذات البادئة `ui://` مباشرةً داخل `<Suspense>`
    و`<ErrorBoundary>` باستخدام
    `<McpApp uri="ui://server/resource" input={{...}} />` (مع المعالج
    الاختياري `onToolCall`). ويؤدي تصدير
    `export const mcpApp = { uri: "ui://..." }` إلى نشر مسار Aether
    باعتباره مورد تطبيق MCP معزولاً عبر Android وiOS والويب وFlutter.
    راجع [التضمين في الويب](web#publish-a-screen-as-an-mcp-app) للتعرّف
    على تنسيق البيان وواجهة برمجة تطبيقات جسر الضيف.

## الخطوات التالية

*   استكشف العرض التوضيحي القابل للتشغيل Restaurant Finder A2UI في
    [`apps/aether_a2ui/README.md`](https://github.com/google/aetherux/blob/main/apps/aether_a2ui/README.md).
*   ضمّن `AetherHost` في [Android](android) أو [iOS](ios) أو [الويب](web)
    أو [Flutter](flutter) أو [React Native](react_native).
*   احزم مسارات `.a2ui` الثابتة داخل تطبيق مستقل في
    [إنشاء تطبيق ومعاينته](multiplatform_apps).
