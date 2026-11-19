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
title: "توليد الكود بالذكاء الاصطناعي وتحويل التصميم إلى كود"
sidebar_title: "توليد الكود"
layout: "default"
---

صُمِّم Aether لهندسة واجهات المستخدم المدعومة بالذكاء الاصطناعي وواجهات المستخدم
التوليدية المباشرة عبر **Android وiOS والويب وFlutter**.

ونظرًا لأن Aether يترجم صيغ **Compose** (`.kt`)، و**SwiftUI** (`.swift`)،
و**JSX** من دون عبارات استيراد (`.tsx`)، و**Flutter** (`.dart`)، و**A2UI**
(`.a2ui` و`.a2ui.json`) بسرعة، يمكن لوكلاء البرمجة التحقق من أسطح واجهة المستخدم
وإصلاحها تلقائيًا ومطابقتها على مستوى البكسل ومحاكاتها—سواء كنت تضمّن أسطحًا
مباشرة داخل تطبيق قائم أو تبني تطبيقًا متعدد المنصات جديدًا بالكامل
(greenfield).

## اختيار مسار عمل التوليد

يقارن الجدول التالي مسارات العمل الثلاثة لواجهات المستخدم المعتمدة على الذكاء
الاصطناعي في Aether:

| مسار العمل      | المدخلات          | صيغة التأليف      | متى يُستخدم        |
| :-------------- | :---------------- | :---------------- | :----------------- |
| **من المطالبة   | مطالبة نصية أو    | Compose (`.kt`)   | توليد النماذج      |
: إلى الواجهة     : مواصفات وظيفية    : أو SwiftUI        : التفاعلية ولوحات   :
: (GenUI          :                   : (`.swift`) أو JSX : المعلومات          :
: الدلالي)**      :                   : (`.tsx`) أو       : والبطاقات          :
:                 :                   : Flutter (`.dart`) : والتدفقات بعدد     :
:                 :                   :                   : رموز مخرجات أقل    :
:                 :                   :                   : بنسبة ~36% وتكيّف  :
:                 :                   :                   : تلقائي مع السمتين  :
:                 :                   :                   : الفاتحة والداكنة.  :
| **تحويل التصميم | لقطة شاشة أو      | Compose (`.kt`)   | مطابقة الأبعاد     |
: إلى كود (من     : نموذج PNG أو      : أو SwiftUI        : الدقيقة والخطوط    :
: النموذج إلى     : تصدير Figma       : (`.swift`) أو JSX : ولوحات الألوان     :
: الواجهة)**      :                   : (`.tsx`) أو       : وتسلسلات التباعد   :
:                 :                   : Flutter (`.dart`) : عبر **Android وiOS :
:                 :                   :                   : والويب وFlutter**  :
:                 :                   :                   : عبر [`bin/aether   :
:                 :                   :                   : mcp`](mcp).        :
| **البث المباشر  | مخرجات أدوات      | A2UI (`.a2ui`     | بث بطاقات ونماذج   |
: لـ A2UI**       : الوكيل أو استجابة : و`.a2ui.json`     : ونوافذ واجهة       :
:                 : LLM متدفقة        : و`.a2ui.jsonl`)   : مستخدم تصريحية     :
:                 :                   :                   : مباشرةً من وكيل    :
:                 :                   :                   : خلفية إلى          :
:                 :                   :                   : `AetherHost` :
:                 :                   :                   : أو `<AetherHost>`. :
:                 :                   :                   : راجع [A2UI والبث   :
:                 :                   :                   : المباشر            :
:                 :                   :                   : للوكلاء](a2ui).    :

## مهارات الوكيل المثبّتة مسبقًا وملف `llms.txt`

يتضمن كل مشروع يتم إنشاؤه باستخدام `bin/aether init <app_name>` (وكل جلسة متصلة
بـ [`bin/aether mcp`](mcp)) ما يلي:

*   **`AGENTS.md`**: إرشادات مساحة العمل لوكلاء البرمجة.
*   **`.agents/skills/`**: مهارات مخصصة للمهام ومتوافقة مع الصيغة المعتمدة لديك:
    *   `aether_compose_genui` و`aether_swiftui_genui` و`aether_jsx_genui`
        و`aether_flutter_genui`: قواعد التأليف الدلالي من المطالبة إلى الواجهة.
    *   `aether_compose_design_to_code` و`aether_swiftui_design_to_code`
        و`aether_jsx_design_to_code` و`aether_flutter_design_to_code`: معايرة
        النماذج المرئية، وتدقيق التخطيط، ومطابقة الأنماط الرقمية ذات الحلقة
        المغلقة.
    *   `aether_compose_migrate` و`aether_swiftui_migrate`
        و`aether_flutter_migrate`: الترحيل الموجَّه بين أطر العمل الأصلية
        ومسارات Aether.
    *   `aether_a2ui`: قواعد بناء جملة البث في **A2UI**.
*   **`llms.txt`**: مرجع مدمج في ملف واحد في جذر المستودع (`llms.txt`) وفي
    `/docs/llms.txt` للصقه في أي مطالبة لنموذج لغوي كبير.

## من المطالبة إلى الواجهة: التأليف الدلالي

عند توليد واجهة مستخدم من مطالبة وظيفية دون نموذج تصميم بالبكسل، وجِّه النموذج
إلى بناء الشاشات من مكونات دلالية—باستخدام استيرادات المنصات القياسية في Compose
(`androidx.compose.*`) وSwiftUI (`SwiftUI`) وFlutter
(`package:flutter/material.dart`)، والخطافات والوسوم المحيطة دون عبارات استيراد
في JSX—بدلاً من أنماط CSS المضمّنة المطوّلة:

*   **رموز مخرجات أقل بنسبة ~36%** و**أسطر كود أقل بنسبة ~46%** مقارنةً
    بالتخطيطات المنسّقة يدويًا.
*   **تكيّف تلقائي مع الوضعين الفاتح والداكن** عبر **Android وiOS والويب
    وFlutter**.
*   **عرض أصلي مباشر** عبر عناصر واجهة المستخدم الأساسية للمنصة دون شجرة DOM
    افتراضية (VDOM).

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ExpenseClaimScreen() {
  var title by remember { mutableStateOf("") }
  var amount by remember { mutableStateOf("") }
  var category by remember { mutableStateOf("Travel") }

  Card(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Column(
      modifier = Modifier.padding(16.dp),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
      Text(
        "Submit Expense Claim",
        fontSize = 20.sp,
        fontWeight = FontWeight.Bold,
      )
      OutlinedTextField(
        value = title,
        onValueChange = { title = it },
        label = { Text("Description") },
        placeholder = { Text("Client dinner or flight") },
      )
      OutlinedTextField(
        value = amount,
        onValueChange = { amount = it },
        label = { Text("Amount (USD)") },
      )
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("Travel", "Meals", "Lodging").forEach { item ->
          FilterChip(
            selected = category == item,
            onClick = { category = item },
            label = { Text(item) },
          )
        }
      }
      Button(
        enabled = title.isNotEmpty() && amount.isNotEmpty(),
        onClick = { title = ""; amount = "" },
      ) {
        Text("Submit Claim")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct ExpenseClaimScreen: View {
  @State private var title = ""
  @State private var amount = ""
  @State private var category = "Travel"

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Submit Expense Claim")
        .font(.title2.bold())
      TextField("Client dinner or flight", text: $title)
      TextField("Amount (USD)", text: $amount)
      Picker("Category", selection: $category) {
        Text("Travel").tag("Travel")
        Text("Meals").tag("Meals")
        Text("Lodging").tag("Lodging")
      }
      .pickerStyle(.segmented)
      Button("Submit Claim") {
        title = ""
        amount = ""
      }
      .buttonStyle(.borderedProminent)
      .disabled(title.isEmpty || amount.isEmpty)
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function ExpenseClaimScreen() {
  const [title, setTitle] = useState('');
  const [amount, setAmount] = useState('');
  const [category, setCategory] = useState('Travel');

  return (
    <fieldset>
      <legend>Expense Details</legend>
      <h2>Submit Expense Claim</h2>
      <label>
        Description
        <input
          placeholder="Client dinner or flight"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          required
        />
      </label>
      <label>
        Amount (USD)
        <input
          type="number"
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          required
        />
      </label>
      <label>
        Category
        <select value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="Travel">Travel</option>
          <option value="Meals">Meals</option>
          <option value="Lodging">Lodging</option>
        </select>
      </label>
      <button
        disabled={!title || !amount}
        onClick={() => {
          setTitle('');
          setAmount('');
        }}
      >
        Submit Claim
      </button>
    </fieldset>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';

  @override
  Widget build(BuildContext context) {
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          spacing: 12,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text(
              'Submit Expense Claim',
              style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold),
            ),
            TextField(
              decoration: const InputDecoration(
                labelText: 'Description',
                hintText: 'Client dinner or flight',
              ),
              onChanged: (v) => setState(() => title = v),
            ),
            TextField(
              keyboardType: TextInputType.number,
              decoration: const InputDecoration(labelText: 'Amount (USD)'),
              onChanged: (v) => setState(() => amount = v),
            ),
            SegmentedButton<String>(
              segments: const [
                ButtonSegment(value: 'Travel', label: Text('Travel')),
                ButtonSegment(value: 'Meals', label: Text('Meals')),
                ButtonSegment(value: 'Lodging', label: Text('Lodging')),
              ],
              selected: {category},
              onSelectionChanged: (s) => setState(() => category = s.first),
            ),
            ElevatedButton(
              onPressed: (title.isEmpty || amount.isEmpty)
                  ? null
                  : () => setState(() {
                        title = '';
                        amount = '';
                      }),
              child: const Text('Submit Claim'),
            ),
          ],
        ),
      ),
    );
  }
}
```

## تحويل التصميم إلى كود: خط الأنابيب الرباعي ذو الحلقة المغلقة

بدلاً من مطالبة نموذج لغوي كبير بتخمين إحداثيات البكسل عبر محاولات متكررة ومكلفة
لنماذج الرؤية، يفصل Aether بين **التحسين الحتمي لشجرة بناء الجملة المجردة (AST)
والقيم الرقمية** (صفر رموز LLM) و**تأليف التخطيط الدلالي**:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    M["1. فحص النموذج<br/>(aether inspect)"] --> G["توليد الكود من المرة الأولى<br/>(.kt, .swift, .tsx, .dart)"]
    G --> X["2. إصلاح AST تلقائيًا<br/>(aether fix، 0 رموز)"]
    X --> F["3. مطابقة الانحدار الإحداثي<br/>(aether fit، 0 رموز)"]
    F --> R["4. التدقيق والمحاكاة<br/>(aether_render / aether_sim)"]
```

### المرحلة 1: معايرة الأبعاد والألوان (`bin/aether inspect`)

شغِّل `bin/aether inspect` على صورة PNG مستهدفة أو ملف مصدَّر من Figma قبل توليد
الكود:

```bash
bin/aether inspect designs/checkout_mock.png
```

بشكل افتراضي، يطبع الفاحص جدول معايرة للتخطيط والألوان بميزانية رموز محددة بصيغة
Markdown على المخرج القياسي (`stdout`) (يشمل مناطق `[x, y, width, height]`،
والألوان السداسية عشرية السائدة للأسطح والنصوص، والحشو المقاس، والفجوات بين
العناصر المتجاورة)، ويكتب تراكبات مرئية مشروحة (`<frame>.annotated.png`
و`<frame>.annotated.layout.png`) في `./designs/checkout_mock.png.inspect/`.
مرِّر الخيار `--emit md,json,overlay` عندما تحتاج أيضًا إلى ملف `MockIR` الخام
بصيغة JSON.

### المرحلة 2: تطبيق إصلاحات AST التلقائية دون رموز (`bin/aether fix`)

قبل إنفاق جولة أخرى من استدعاءات النموذج اللغوي الكبير لإصلاح خطأ ترجمة، شغِّل
`bin/aether fix` (أو أداة `aether_fix` في MCP). تطبّق هذه الأداة تعديلات حتمية
عبر الصيغ الأربع جميعها:

*   **Compose وSwiftUI وFlutter**: توحّد متغيرات الأيقونات غير القابلة للنقل إلى
    رموز الكتالوج متعدد المنصات (`AE1093`) وتزيل استيرادات المنصة غير المستخدمة
    (`AE2002`).
*   **JSX وTSX**: تضيف محارف الهروب إلى الرموز الخام `<` و`>` و`}` وأقواس صيغ
    TeX الرياضية داخل نصوص JSX (`AE1001` و`AE1101`)، وتدرج استيرادات المكونات
    المحلية المفقودة (`AE1047`)، وتزيل سمات `attr="default"` غير الصالحة
    (`AE1066`).

```bash
bin/aether fix --input src/CheckoutScreen.kt
```

### المرحلة 3: مطابقة القيم الرقمية للأنماط على مستوى البكسل (`bin/aether fit`)

غالبًا ما تقرّب النماذج اللغوية الكبيرة أحجام الخطوط والحشو والفجوات وأنصاف
أقطار الزوايا بفارق بضعة بكسلات. ينفّذ الأمر `bin/aether fit` (وأداة
`aether_fit` في MCP) انحدارًا إحداثيًا حتميًا مباشرةً على القيم الحرفية الرقمية
في شجرة AST (`fontSize` و`padding` و`gap` و`borderRadius` و`width` و`height`)،
مع إعادة العرض في الذاكرة بعد كل خطوة مرشحة لتعظيم مؤشر SSIM مقابل صورة PNG
المستهدفة—دون استهلاك **أي رموز LLM**:

```bash
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png
```

### المرحلة 4: تشغيل تدقيقات التخطيط بلا واجهة رسومية والمحاكاة التفاعلية

تحقّق من سلامة التخطيط والسلوك التفاعلي قبل اعتماد التغييرات:

*   **التدقيقات المرئية وتدقيقات التخطيط (`AE4001`–`AE4008`)**: تكتشف الأداتان
    `aether_inspect` و`aether_render` اقتصاص النصوص، وتداخل العناصر المتجاورة،
    وتجاوز حدود منفذ العرض، وأهداف اللمس الصغيرة جدًا، وأزواج ألوان المقدمة
    والخلفية منخفضة التباين عبر لوحة معاينة متعددة المنافذ بأبعاد اثنين في اثنين
    (`320x568` و`390x844` و`768x1024` و`1280x800`).
*   **أشرطة اللقطات التفاعلية (`aether_sim`)**: برمج إجراءات المستخدم (`click`
    و`input` و`submit` و`navigate`) وافحص شريط اللقطات الأفقي المعروض بصيغة PNG
    إلى جانب فروق الحالة بعد كل خطوة.
*   **حزمة الاختبارات المعيارية (`evals/`)**: قِس أداء نموذجك أو مطالبتك عبر
    المعيار المرجعي المكون من 50 مهمة متعددة الصيغ في Aether (`0-Shot` ← `+ Fix`
    ← `+ Fit` ← `+ Repair`) الموثَّق في `evals/README.md`.
