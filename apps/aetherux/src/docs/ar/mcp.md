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
title: "خادم MCP والتحقق عبر CLI"
sidebar_title: "خادم MCP والتحقق عبر CLI"
description: "اربط خادم Model Context Protocol (MCP) وأداة CLI في Aether للتحقق من أسطح واجهة المستخدم وإصلاحها تلقائيًا وتدقيق تخطيطها ومطابقتها على مستوى البكسل ومحاكاتها."
tags: [mcp, cli, ai, codegen, inspect, fix, fit]
layout: "default"
---

يتضمن Aether خادم Model Context Protocol (MCP) مدمجًا (`bin/aether mcp`) وأوامر
CLI مرافقة تمنح وكلاء البرمجة مترجمًا مرئيًا حتميًا، ومدققًا للتخطيط، ومحركًا
للمطابقة على مستوى البكسل لأنظمة **Android وiOS والويب وFlutter**.

وبدلاً من انتظار Gradle أو معاينات Xcode أو متصفح بلا واجهة رسومية مع كل تعديل،
يمكن لوكيل البرمجة لديك التحقق من مسارات Aether وأسطح [A2UI](a2ui) وإصلاحها
تلقائيًا ومطابقتها على مستوى البكسل ومحاكاتها مباشرةً:

*   **تأليف الأسطح المضمّنة أو التطبيقات الجديدة بالكامل (greenfield)**: تحقّق
    من مسارات `.kt` و`.swift` و`.tsx` و`.dart` و`.md` و`.a2ui` مقابل قواعد
    التخطيط `AE4001`–`AE4008`، وأصلِح تشخيصات Aether دون استهلاك أي رموز LLM
    (`aether_fix`)، وطابِق القيم الحرفية الرقمية للأنماط مع نماذج PNG
    (`aether_fit`)، وحاكِ تفاعلات المستخدم متعددة الخطوات (`aether_sim`).
*   **معايرة النماذج المرئية من البكسلات وحدها (`aether_inspect` /
    `bin/aether inspect`)**: قِس أي صورة PNG مصدَّرة من Figma أو Sketch أو
    Penpot من وحدات البكسل وحدها لتحويلها إلى جدول معايرة بصيغة Markdown محدد
    بميزانية رموز، وملف تخطيط مهيكل بصيغة JSON، وتراكبات مرقّمة بالمعرّفات—حتى
    لنماذج التصميم الواقعة خارج مساحة عمل Aether.

## ضبط `aether mcp` في وكيل البرمجة لديك

سجِّل `aether mcp` بوصفه خادم MCP يعمل عبر `stdio` في إعدادات وكيل البرمجة لديك
(على سبيل المثال، `.mcp.json` أو `~/.gemini/settings.json`). وإذا كنت تعمل داخل
نسخة مستنسخة من المستودع، وجِّه الحقل `command` إلى `./bin/aether` بدلاً من
`aether`:

```json
{
  "mcpServers": {
    "aether": {
      "command": "aether",
      "args": ["mcp"]
    }
  }
}
```

بمجرد الاتصال، يعرض خادم MCP أيضًا مرجع التأليف في Aether (`llms.txt`) ومهارات
الصيغ (`aether_compose_genui`، و`aether_swiftui_genui`، و`aether_jsx_genui`،
و`aether_flutter_genui`، و`aether_a2ui`، ومهارات تحويل التصميم إلى كود) بوصفها
موارد MCP.

## مسار عمل التحقق ذو الحلقة المغلقة للوكيل

عند توليد سطح Aether أو تعديله—سواء كان مضمّنًا داخل تطبيق مضيف قائم أو جزءًا من
تطبيق متعدد المنصات جديد بالكامل (greenfield)—يشغّل الوكيل حلقة تحقق سريعة بلا
واجهة رسومية قبل عرض النتيجة:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    A["نموذج تصميم PNG<br/>أو مطالبة نصية"] --> B["aether_inspect<br/>(جدول المعايرة)"]
    B --> C["يكتب الوكيل مسار Aether<br/>.kt أو .swift أو .tsx أو .dart"]
    C --> D["aether_fix + aether_fit<br/>(0 رموز LLM)"]
    D --> E["aether_render + aether_sim<br/>(فحص مرئي وفحص للحالة)"]
    E --> F["التجميع للمضيف المضمّن<br/>أو التطبيق الجديد بالكامل"]
```

تستخدم شاشات Compose وSwiftUI وFlutter استيرادات المنصات القياسية، بينما تستخدم
شاشات JSX الخطافات والعناصر الأساسية المحيطة دون عبارات استيراد:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun PlanSummaryCard() {
  var annual by remember { mutableStateOf(true) }
  Card(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Row(
      modifier = Modifier.padding(16.dp),
      horizontalArrangement = Arrangement.spacedBy(12.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Column(modifier = Modifier.weight(1f)) {
        Text("Pro Workspace", style = MaterialTheme.typography.titleMedium)
        Text(if (annual) "$12 / month (billed annually)" else "$15 / month")
      }
      Switch(checked = annual, onCheckedChange = { annual = it })
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct PlanSummaryCard: View {
  @State private var annual = true

  var body: some View {
    HStack(spacing: 12) {
      VStack(alignment: .leading, spacing: 4) {
        Text("Pro Workspace")
          .font(.headline)
        Text(annual ? "$12 / month (billed annually)" : "$15 / month")
          .font(.subheadline)
          .foregroundStyle(.secondary)
      }
      Spacer()
      Toggle("", isOn: $annual)
        .labelsHidden()
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function PlanSummaryCard() {
  const [annual, setAnnual] = useState(true);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 12, padding: 16 }}>
      <div style={{ flex: 1 }}>
        <h3 style={{ margin: 0 }}>Pro Workspace</h3>
        <p style={{ margin: '4px 0 0' }}>
          {annual ? '$12 / month (billed annually)' : '$15 / month'}
        </p>
      </div>
      <input
        type="checkbox"
        checked={annual}
        onChange={(e) => setAnnual(e.target.checked)}
        aria-label="Annual billing"
      />
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class PlanSummaryCard extends StatefulWidget {
  const PlanSummaryCard({super.key});

  @override
  State<PlanSummaryCard> createState() => _PlanSummaryCardState();
}

class _PlanSummaryCardState extends State<PlanSummaryCard> {
  bool annual = true;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Row(
          spacing: 12,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Pro Workspace', style: theme.textTheme.titleMedium),
                  Text(annual ? '\$12 / month (billed annually)' : '\$15 / month'),
                ],
              ),
            ),
            Switch(
              value: annual,
              onChanged: (value) => setState(() => annual = value),
            ),
          ],
        ),
      ),
    );
  }
}
```

## مرجع أدوات MCP

استدعِ أدوات التحقق في الحلقة الداخلية بالترتيب الوارد في الجدول التالي قبل
استدعاء أدوات البناء أو الخادم على مستوى المشروع:

| الأداة                | الغرض                                                |
| :-------------------- | :--------------------------------------------------- |
| **`aether_validate`** | تشغّل تشخيصات بناء الجملة والدلالات وبيئة العزل      |
:                       : الثابتة (`AE1xxx`–`AE2xxx`) على ملفات `.kt` أو       :
:                       : `.swift` أو `.tsx` أو `.dart` أو `.md` أو `.a2ui`    :
:                       : المصدرية وتعاين الإصلاحات القابلة للتطبيق آليًا.     :
| **`aether_fix`**      | تطبّق إصلاحات مترجم Aether الحتمية (متغيرات كتالوج   |
:                       : الأيقونات `AE1093`، واستيرادات المنصة غير المستخدمة  :
:                       : `AE2002`، ومحارف الهروب في نصوص JSX `AE1001`، وصيغ   :
:                       : TeX الرياضية `AE1101`، والاستيرادات المفقودة         :
:                       : `AE1047`، والسمات `attr="default"` `AE1066`) دون     :
:                       : استهلاك أي رموز LLM.                                 :
| **`aether_inspect`**  | تستخرج جدول معايرة للتخطيط والألوان بصيغة Markdown   |
:                       : من أي نموذج تصميم PNG مستهدف، أو تعرض مصدر Aether    :
:                       : لديك بلا واجهة رسومية للتحقق من تدقيقات التخطيط      :
:                       : `AE4001`–`AE4008` وحساب مؤشر التشابه البنيوي (SSIM)  :
:                       : مقابل النموذج.                                       :
| **`aether_fit`**      | تضبط القيم الحرفية الرقمية للأنماط (`fontSize`       |
:                       : و`padding` و`gap` و`borderRadius` و`width`           :
:                       : و`height`) عبر الانحدار الإحداثي لتعظيم مؤشر SSIM    :
:                       : المرئي مقابل نموذج PNG دون استهلاك أي رموز LLM.      :
| **`aether_render`**   | تعرض منفذ عرض واحدًا أو لوحة معاينة متجاوبة بأبعاد   |
:                       : اثنين في اثنين (`320x568` و`390x844` و`768x1024`     :
:                       : و`1280x800`) بالإضافة إلى تراكبات فروق مرجعية        :
:                       : اختيارية جنبًا إلى جنب.                              :
| **`aether_sim`**      | تنفّذ سلسلة مبرمجة من إجراءات المستخدم (`click`      |
:                       : و`input` و`submit` و`navigate`) وتُرجع شريط لقطات    :
:                       : أفقيًا بصيغة PNG إلى جانب فروق الحالة لكل خطوة.      :
| **`aether_compile`**  | تُرجع شجرة تخطيط واجهة المستخدم المترجمة بصيغة JSON، |
:                       : وخريطة الحالة الأولية، وجدول التعبيرات المخفَّضة     :
:                       : للفحص.                                               :
| **`aether_i18n`**     | تستخرج مفاتيح الترجمة، وتتحقق من فئات صيغ الجمع في   |
:                       : ICU، وتراجع اكتمال كتالوجات اللغات عبر               :
:                       : `locales/*.json`.                                    :
| **`aether_logs`**     | تُرجع أحدث أخطاء الترجمة ووقت التشغيل المنسّقة       |
:                       : للذكاء الاصطناعي والخالية من التكرار من خادم التطوير :
:                       : النشط.                                               :
| **`aether_build`**    | تترجم دليل تطبيق Aether بالكامل إلى حِزم إنتاج أو    |
:                       : تطوير عبر **Android وiOS والويب وFlutter**.          :
| **`aether_server`**   | تبدأ تشغيل خادم تطوير Aether وبيئة عمل Studio في     |
:                       : الخلفية أو توقفهما أو تستعلم عن حالتهما.             :

## تشغيل الحلقة نفسها من أداة CLI

لكل عملية MCP في الحلقة الداخلية أمر مباشر مقابل في `bin/aether` للنصوص البرمجية
المحلية ومسارات التكامل المستمر (CI):

```bash
# 1. Calibrate layout bounds, typography, and hex colors from any Figma export
bin/aether inspect designs/checkout_mock.png

# 2. Apply deterministic zero-token AST fixes to a generated Aether screen
bin/aether fix --input src/CheckoutScreen.kt

# 3. Pixel-fit numeric spacing, font sizes, and corner radii to the mock
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png

# 4. Run headless layout audits (AE4001-AE4008) and verify SSIM in CI
bin/aether render --source src/CheckoutScreen.kt --golden designs/checkout_mock.png --audit
```

## الخطوات التالية

*   **[توليد واجهات المستخدم بالذكاء الاصطناعي](ai_codegen)**: تعمَّق في قواعد
    تحويل المطالبات إلى واجهات مستخدم، ورموز التدقيق المرئي `AE4001`–`AE4008`،
    ومجموعة التقييم المعيارية المكونة من 50 مهمة في `evals/`.
*   **[A2UI والبث المباشر للوكلاء](a2ui)**: ابثّ استجابات **A2UI** من وكلاء
    الخلفية إلى التطبيقات الأصلية، أو اعرض إجراءات الشاشة التفاعلية باستخدام
    `useTool` و`<McpApp>`.
*   **[حِزم SDK للعملاء](android)**: ضمِّن مضيف `AetherHost` في تطبيقات
    **Android وiOS والويب وFlutter** القائمة.
