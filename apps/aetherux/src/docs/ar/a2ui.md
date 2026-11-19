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
title: "A2UI والبث المباشر للوكلاء"
sidebar_title: "A2UI"
description: "ترجم وابثّ أسطح وكلاء A2UI (.a2ui و.a2ui.json و.a2ui.jsonl) إلى واجهات مستخدم أصلية عبر Android وiOS والويب وFlutter."
tags: [a2ui, streaming, agents, mcp, generative-ui]
layout: "default"
---

يترجم Aether أصليًا معيار **[A2UI](https://a2ui.org)** (بصيغتَي JSON وJSONL
للإصدارين **v1.0** و**v0.9**، بالإضافة إلى صيغة **A2UI Express** المدمجة
`.a2ui`) إلى أشجار تخطيط حتمية لواجهة المستخدم وتحديثات تزايدية لواجهة
المستخدم—بحيث تتمكن وكلاء الذكاء الاصطناعي في الخلفية من بث النماذج والبطاقات
والقوائم والنوافذ الحوارية التفاعلية على **Android وiOS والويب وFlutter** دون
الحاجة إلى تضمين حزمة SDK منفصلة لعميل A2UI.

## الاختيار بين A2UI Express وA2UI JSON والصيغ الكاملة

يقارن الجدول التالي تنسيقات واجهات المستخدم الموجهة للوكلاء في Aether:

| التنسيق                 | استهلاك الرموز          | متى يُستخدم              |
| :---------------------- | :---------------------- | :----------------------- |
| **A2UI Express          | **رموز أقل بنسبة 51%**  | بث البطاقات والنماذج     |
: (`.a2ui`)**             : و**أسطر أقل بنسبة 77%** : والنوافذ الحوارية منخفضة :
:                         : مقارنةً بـ A2UI JSON    : زمن الاستجابة من نموذج   :
:                         :                         : لغوي كبير عندما تكون     :
:                         :                         : تكلفة رموز المخرجات وزمن :
:                         :                         : الوصول إلى الإطار الأول  :
:                         :                         : هما الأهم. يتحول دون أي  :
:                         :                         : فقدان من وإلى A2UI v1.0  :
:                         :                         : JSON.                    :
| **A2UI JSON / JSONL     | مظروف النقل القياسي لـ  | التشغيل البيني المباشر   |
: (`.a2ui.json`           : A2UI v1.0               : مع وكلاء [A2UI           :
: و`.a2ui.jsonl`)**       :                         : v1.0](https\://a2ui.org) :
:                         :                         : وخوادم الأدوات ونواقل    :
:                         :                         : الرسائل القائمة.         :
| **Compose أو SwiftUI أو | رموز أقل بنسبة ~36%     | تأليف الشاشات التي تحتاج |
: JSX أو Flutter**        : مقارنةً بواجهات         : إلى تنسيق مخصص، أو       :
:                         : المستخدم المنسّقة       : تعبيرات `map`/`filter`،  :
:                         : يدويًا                  : أو نقاط توقف متجاوبة، أو :
:                         :                         : رسوم `<Canvas>` ثنائية   :
:                         :                         : الأبعاد، أو منطق مخصص من :
:                         :                         : جانب العميل. راجع [توليد :
:                         :                         : الكود بالذكاء            :
:                         :                         : الاصطناعي](ai_codegen).  :

## تقليص رموز مخرجات الوكيل بنسبة 51% باستخدام A2UI Express

يبسّط تنسيق A2UI JSON القياسي كل عنصر واجهة إلى قائمة تجاور من المعرّفات وكائنات
التغليف المتداخلة وارتباطات التحقق المطوّلة. ويعبّر **A2UI Express** (`.a2ui`)
عن دلالات A2UI v1.0 نفسها تمامًا باستخدام تمهيد `~data` اختياري وشجرة `~view`
متداخلة:

\=== "A2UI Express (.a2ui)"

```text
~data
/guestName: ""
/email: ""
/partySize: 2

~view
Card() {
  Column() {
    Text("Reserve a Table", h2)
    TextField("Guest Name", $/guestName, checks=[
      check(required($/guestName), "Name is required")
    ])
    TextField("Email", $/email, checks=[
      check(required($/email), "Email is required"),
      check(email($/email), "Enter a valid email")
    ])
    Slider("Party Size", 1, 12, $/partySize)
    Button("Confirm Reservation", variant="primary",
      checks=[check(required($/guestName), ""), check(email($/email), "")],
      action=event("book_table", {
        guestName: $/guestName,
        email: $/email,
        partySize: $/partySize
      })
    )
  }
}
```

\=== "Equivalent A2UI v1.0 JSON (.a2ui.json)"

```json
{
  "version": "v1.0",
  "messages": [
    {
      "createSurface": {
        "surfaceId": "main",
        "root": "card_1",
        "dataModel": {
          "guestName": "",
          "email": "",
          "partySize": 2
        },
        "components": [
          { "id": "card_1", "type": "Card", "child": "col_1" },
          {
            "id": "col_1",
            "type": "Column",
            "children": ["title_1", "name_1", "email_1", "party_1", "btn_1"]
          },
          { "id": "title_1", "type": "Text", "text": "## Reserve a Table" },
          {
            "id": "name_1",
            "type": "TextField",
            "label": "Guest Name",
            "value": { "@path": "/guestName" },
            "checks": [
              {
                "condition": { "call": "required", "args": { "value": { "@path": "/guestName" } } },
                "message": "Name is required"
              }
            ]
          },
          {
            "id": "email_1",
            "type": "TextField",
            "label": "Email",
            "value": { "@path": "/email" },
            "checks": [
              {
                "condition": { "call": "required", "args": { "value": { "@path": "/email" } } },
                "message": "Email is required"
              },
              {
                "condition": { "call": "email", "args": { "value": { "@path": "/email" } } },
                "message": "Enter a valid email"
              }
            ]
          },
          {
            "id": "party_1",
            "type": "Slider",
            "label": "Party Size",
            "min": 1,
            "max": 12,
            "value": { "@path": "/partySize" }
          },
          {
            "id": "btn_1",
            "type": "Button",
            "label": "Confirm Reservation",
            "variant": "primary",
            "action": {
              "event": {
                "name": "book_table",
                "context": {
                  "guestName": { "@path": "/guestName" },
                  "email": { "@path": "/email" },
                  "partySize": { "@path": "/partySize" }
                }
              }
            }
          }
        ]
      }
    }
  ]
}
```

يوفّر Aether تحويلاً ثنائي الاتجاه دون أي فقدان بين `.a2ui` وA2UI v1.0 JSON،
بحيث يمكنك توجيه النموذج اللغوي الكبير بصيغة A2UI Express المدمجة مع تبادل تنسيق
A2UI v1.0 JSON القياسي عبر الشبكة عند الحاجة.

## بث أجزاء الوكيل المباشرة

عندما يبثّ نموذج لغوي كبير استجابة A2UI عبر الأحداث المرسلة من الخادم (SSE) أو
WebSockets، يترجم Aether كل جزء وارد تزايديًا ويحسب فروق السطح المحدَّث مقابل
الإطار السابق:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as الوكيل / بث LLM
    participant Srv as مترجم البث في Aether
    participant UI as AetherHost
    LLM->>Srv: بث جزء .a2ui أو JSONL
    Srv->>Srv: ترجمة الجزء + حساب فروق التخطيط
    Srv-->>UI: تحديثات تزايدية للواجهة والحالة (sandbox.a2ui.*)
    UI->>Srv: نقر المستخدم على Button (SERVER_ACTION /api/a2ui)
    Srv->>LLM: مظروف إجراء العميل في A2UI v1.0
```

*   **عزل الحالة داخل بيئة معزولة**: ترتبط بيانات السطح ضمن المسار
    `sandbox.a2ui.<surfaceId>`، الذي يُسمح لمسارات الوكلاء غير الموثوقة بالكتابة
    فيه بأمان، ويمسحه Aether تلقائيًا عند التنقل.
*   **تحديثات أصلية تزايدية**: لا ينتقل عبر الشبكة سوى العقد وقيم الحالة التي
    تغيرت، مما يحافظ على سلاسة الرسوم المتحركة والتركيز وموضع التمرير عبر
    **Android وiOS والويب وFlutter**.

## إتاحة أدوات واجهة المستخدم (`useTool`) وتضمين `<McpApp>`

يربط Aether واجهات المستخدم الموجهة للوكلاء في كلا الاتجاهين—فيمكن للوكلاء عرض
واجهات المستخدم عبر A2UI، ويمكن لشاشات Aether إتاحة أدوات أو استضافة تطبيقات MCP
مضمّنة:

*   **إتاحة إجراءات الشاشة للوكلاء (`useTool`)**: صرِّح عن
    `useTool("apply_coupon", { description: "...", parameters: { ... }, execute:
    (args) => ... })` (أو اربط `form: "<form_id>"`) حتى تتمكن وكلاء المتصفح
    ونظام التشغيل من استدعاء إجراءات الشاشة عبر **Android** (`AgentTools`
    وAppFunctions الاختيارية)، و**iOS** (`Intents` وApp Intents)، و**الويب**
    (WebMCP)، و**Flutter** (`AgentToolBridge`). وعلى المسارات غير الموثوقة،
    تتطلب الأدوات المميَّزة بالخيار `consequential: true` نموذج `<form>` مرتبطًا
    دون `autoSubmit` (`AE1099`) حتى يؤكد المستخدم البشري الإجراء.
*   **تضمين تطبيقات MCP (`<McpApp>`)**: اعرض موارد تطبيقات MCP التفاعلية من نوع
    `ui://` مباشرةً باستخدام `<McpApp uri="ui://server/resource" input={{...}}
    onToolCall={(e) => ...} />` محاطًا بـ `<Suspense>` و`<ErrorBoundary>`. ويتيح
    نشر `export const mcpApp = { uri: "ui://..." }` على مسار Aether عرضه أصليًا
    داخل بيئة عزل مخصصة للضيف على **Android وiOS والويب وFlutter**.

## تجميع مسارات A2UI الثابتة في `src/`

يمكنك أيضًا وضع ملفات `.a2ui` أو `.a2ui.json` أو `.a2ui.jsonl` مباشرةً داخل
`src/` إلى جانب مسارات `.kt` و`.swift` و`.tsx` و`.dart` و`.md`:

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── dining/
        └── reserve.a2ui
```

شغِّل `bin/aether dev` أو `bin/aether build`—يكتشف Aether كل مسار A2UI ويترجمه
تلقائيًا، ويتضمن كل مشروع مُنشأ الملف `.agents/skills/aether_a2ui/SKILL.md` حتى
تتعرف وكلاء البرمجة على قواعد A2UI Express الدقيقة فور البدء.
