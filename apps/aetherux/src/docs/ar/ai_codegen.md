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
التوليدية المباشرة. ونظرًا لأن Aether يترجم **Compose** الأصلي (`.kt`، الصيغة
الافتراضية)، و**SwiftUI** (`.swift`)، و**JSX** (`.tsx`)، و**Flutter** (`.dart`)،
و**A2UI** (`.a2ui`، `.a2ui.json`، `.a2ui.jsonl`) بلغة Rust خالصة إلى حزمة واجهة
مستخدم مدمجة متعددة المنصات، يمكن للنماذج اللغوية الكبيرة (LLMs) توليد شاشات
متعددة المنصات تُعرض أصليًا على Android وiOS والويب وWindows وFlutter دون كود
ربط مخصص لكل عميل.

## اختيار وضع توليد الكود

اختر مسار العمل الذي يناسب مدخلاتك ومتطلبات زمن الاستجابة (استخدم صيغة التأليف
المعتمدة في مشروعك: **Compose** أو **SwiftUI** أو **JSX** أو **Flutter**، مع
اعتماد **Compose** افتراضيًا للمشاريع الجديدة):

| الوضع              | المدخلات       | الصيغ المدعومة    | متى يُستخدم        |
| :----------------- | :------------- | :---------------- | :----------------- |
| **1. من المطالبة   | مطالبة نصية أو | Aether Compose    | توليد النماذج      |
: إلى الواجهة        : مواصفات وظيفية : (`.kt`) أو        : التفاعلية ولوحات   :
: (Prompt-to-UI بدون :                : SwiftUI           : المعلومات          :
: CSS)**             :                : (`.swift`) أو JSX : والبطاقات ومسارات  :
:                    :                : (`.tsx`) أو       : العمل بعدد رموز    :
:                    :                : Flutter (`.dart`) : مخرجات أقل بنسبة   :
:                    :                : بدون تنسيق        : ~36% وتكيّف تلقائي :
:                    :                :                   : مع السمة.          :
| **2. تحويل التصميم | لقطة شاشة أو   | Aether Compose    | مطابقة تخطيط مرئي  |
: إلى كود            : تصميم PNG أو   : (`.kt`) أو        : محدد ولوحة ألوان   :
: (Design-to-Code)** : تصدير Figma    : SwiftUI           : وتسلسل تباعد عبر   :
:                    :                : (`.swift`) أو JSX : Android وiOS       :
:                    :                : (`.tsx`) أو       : والويب وWindows    :
:                    :                : Flutter (`.dart`) : وFlutter.          :
:                    :                : المنسّقة بالرموز  :                    :
| **3. البث المباشر  | مخرجات أدوات   | A2UI (`.a2ui`،    | بث بطاقات ونماذج   |
: لـ A2UI**          : الوكيل أو      : `.a2ui.json`،     : واجهة مستخدم       :
:                    : استجابة LLM    : `.a2ui.jsonl`)    : تصريحية خفيفة      :
:                    : متدفقة         :                   : مباشرةً من وكيل    :
:                    :                :                   : عبر SSE أو         :
:                    :                :                   : WebSockets. راجع   :
:                    :                :                   : [واجهة المستخدم    :
:                    :                :                   : التوليدية باستخدام :
:                    :                :                   : A2UI](a2ui).       :

## مهارات الوكيل المثبّتة مسبقًا وملف `llms.txt`

يتضمن كل مشروع يتم إنشاؤه باستخدام `bin/aether init <app_name>` ما يلي:

* **`AGENTS.md`**: إرشادات على مستوى مساحة العمل لوكلاء البرمجة بالذكاء
  الاصطناعي.
* **`.agents/skills/`**: مهارات مخصصة للمهام ومصممة حسب صيغة مشروعك:
    *   `aether_kt_genui` / `aether_swift_genui` / `aether_jsx_genui` /
        `aether_dart_genui`: قواعد التأليف الدلالي من المطالبة إلى الواجهة
        (Prompt-to-UI).
    *   `aether_kt_design_to_code` / `aether_swift_design_to_code` /
        `aether_jsx_design_to_code` / `aether_dart_design_to_code`: الفحص المرئي
        للتصميم والمطابقة ذات الحلقة المغلقة.
    *   `aether_kt_migrate` / `aether_swift_migrate` / `aether_dart_migrate`:
        الترحيل الآلي والموجّه من Jetpack Compose وSwiftUI وFlutter.
    * `aether_a2ui`: مسارات عمل وقواعد تأليف واجهة المستخدم التوليدية باستخدام
      [A2UI](https://a2ui.org).
* **`llms.txt`**: مرجع مدمج في ملف واحد في جذر المستودع (`llms.txt`) وفي
  `/docs/llms.txt` يمكنك لصقه في أي مطالبة لنموذج لغوي كبير خارجي.

## من المطالبة إلى الواجهة: التأليف الدلالي بدون CSS

عند توليد واجهة مستخدم من مطالبة نصية (دون نموذج تصميم بالبكسل)، وجّه النموذج
إلى **تجاهل سمات `style={{...}}` المضمنة و`className`** وبناء الشاشات من العناصر
الدلالية الأساسية لـ HTML/JSX في Aether (`<Screen>`، `<VStack>`، `<HStack>`،
`<fieldset>`، `<legend>`، `<h1>`–`<h6>`، `<p>`، `<label>`، `<Input>`،
`<SegmentedControl>`، `<Picker>`، `<DatePicker>`، `<Chip>`، `<Badge>`،
`<Button>`، `<Dialog>`).

ونظرًا لأن `aether-components.css` ومحللات الرموز الأصلية في Compose وSwiftUI
وFlutter تنسّق المكونات الدلالية تلقائيًا من `tokens.json`، يحقق Aether JSX بدون
CSS ما يلي:

* **رموز مخرجات أقل بنسبة ~36%** و**أسطر كود أقل بنسبة ~46%** مقارنةً بـ JSX
  المنسّق يدويًا.
*   **تكيّف تلقائي مع الوضعين الفاتح والداكن** عبر Android وiOS والويب وFlutter.
* **صفر عبارات استيراد متكررة**: جميع العناصر الأساسية والمكونات الدلالية
  والخطافات (hooks) معرّفة تلقائيًا في `ambient.d.ts`.

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Submit Expense Claim")
@Composable
fun ExpenseClaimScreen() {
  var title by remember { mutableStateOf("") }
  var amount by remember { mutableStateOf("") }
  var category by remember { mutableStateOf("Travel") }
  var date by remember { mutableStateOf("2026-05-01") }

  Card {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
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
        rules = listOf(required("Description is required")),
      )
      OutlinedTextField(
        value = amount,
        onValueChange = { amount = it },
        label = { Text("Amount (USD)") },
        type = "number",
        rules = listOf(required("Amount is required")),
      )
      Text("Category", fontSize = 14.sp, fontWeight = FontWeight.Medium)
      SegmentedControl(
        value = category,
        options = listOf("Travel", "Meals", "Lodging"),
        onValueChange = { category = it },
      )
      Text("Receipt Date", fontSize = 14.sp, fontWeight = FontWeight.Medium)
      DatePicker(
        value = date,
        min = "2026-01-01",
        max = "2026-12-31",
        onValueChange = { date = it },
      )
      Button(
        variant = ComponentVariant.Primary,
        enabled = title.isNotEmpty() && amount.isNotEmpty(),
        onClick = Aether.host(
          "submit_expense",
          "title" to title,
          "amount" to amount,
          "category" to category,
          "date" to date,
        ),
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

@Screen(title: "Submit Expense Claim")
struct ExpenseClaimScreen: View {
  @State private var title = ""
  @State private var amount = ""
  @State private var category = "Travel"
  @State private var date = "2026-05-01"

  var body: some View {
    Card {
      VStack(alignment: .leading, spacing: 12) {
        Text("Submit Expense Claim")
          .font(.title2.bold())
        Text("Description")
        TextField("Client dinner or flight", text: $title)
        Text("Amount (USD)")
        TextField("0.00", text: $amount)
        Text("Category")
        SegmentedControl(
          selection: $category,
          options: ["Travel", "Meals", "Lodging"]
        )
        Text("Receipt Date")
        DatePicker("Receipt Date", selection: $date)
        Button("Submit Claim") {
          Aether.host(
            "submit_expense",
            [
              "title": title,
              "amount": amount,
              "category": category,
              "date": date,
            ]
          )
        }
        .buttonStyle(.borderedProminent)
        .disabled(title.isEmpty || amount.isEmpty)
      }
    }
  }
}
```

\=== "JSX"

```tsx
export default function ExpenseClaimScreen() {
  const [title, setTitle] = useState("");
  const [amount, setAmount] = useState("");
  const [category, setCategory] = useState("Travel");
  const [date, setDate] = useState("2026-05-01");

  return (
    <Screen title="Submit Expense Claim">
      <fieldset>
        <legend>Expense Details</legend>
        <VStack>
          <h2>Submit Expense Claim</h2>
          <label>
            Description
            <Input
              placeholder="Client dinner or flight"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required="Description is required"
            />
          </label>
          <label>
            Amount (USD)
            <Input
              type="number"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              required="Amount is required"
              min={1}
              max={10000}
            />
          </label>
          <label>
            Category
            <SegmentedControl
              options={["Travel", "Meals", "Lodging"]}
              selected={category}
              onChange={(e) => setCategory(e.target.value)}
            />
          </label>
          <label>
            Receipt Date
            <DatePicker
              value={date}
              min="2026-01-01"
              max="2026-12-31"
              onChange={(e) => setDate(e.target.value)}
            />
          </label>
          <Button
            variant="primary"
            disabled={!title || !amount}
            onClick={() =>
              Aether.host("submit_expense", { title, amount, category, date })
            }
          >
            Submit Claim
          </Button>
        </VStack>
      </fieldset>
    </Screen>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Submit Expense Claim')
class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';
  String date = '2026-05-01';

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Column(
        spacing: 12,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('Submit Expense Claim', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold)),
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
            onSelectionChanged: (selection) => setState(() => category = selection.first),
          ),
          InputDatePickerFormField(
            initialDate: DateTime.parse(date),
            firstDate: DateTime(2026),
            lastDate: DateTime(2026, 12, 31),
            onDateSubmitted: (picked) => setState(
              () => date = picked.toIso8601String().substring(0, 10),
            ),
          ),
          ElevatedButton(
            onPressed: (title.isEmpty || amount.isEmpty)
                ? null
                : () => const MethodChannel('aether/host').invokeMethod('submit_expense', {
                      'title': title,
                      'amount': amount,
                      'category': category,
                      'date': date,
                    }),
            child: const Text('Submit Claim'),
          ),
        ],
      ),
    );
  }
}
```

## تحويل التصميم إلى كود: ترجمة النماذج المرئية ولقطات الشاشة

عند ترجمة نموذج مرئي أو لقطة شاشة من Figma إلى كود Aether، استخدم أدوات الفحص
المرئي في Aether بدلاً من تخمين أبعاد البكسل بالنظر:

### 1. استخراج بنية التخطيط والألوان (`bin/aether inspect`)

شغّل الأمر `bin/aether inspect` على ملف PNG المرجعي لتقسيم الصورة إلى شجرة هرمية
من المربعات المحيطة مع قياس ألوان الخلفية والمقدمة السداسية عشرية والحشو والفجوات
ونسب العرض إلى الارتفاع:

```bash
bin/aether inspect path/to/mockup.png
```

بشكل افتراضي، يطبع الفاحص جدول معايرة التخطيط والألوان بصيغة Markdown على
`stdout` ويكتب تراكبات مرئية مشروحة (`<frame>.annotated.png`،
`<frame>.annotated.layout.png`) في `./<mockup>.inspect/`. مرّر الخيار
`--emit md,json,overlay` عندما تريد أيضًا ملف JSON الخاص بـ `MockIR` الذي يحتوي
على:

* **`bbox`**: الإحداثيات `[x, y, width, height]` بالبكسل لكل منطقة مكتشفة.
* **`bg` و`fg`**: الألوان السداسية عشرية السائدة للسطح والمقدمة (`#RRGGBB`).
* **`padding` و`gap`**: الحشو الداخلي المقاس والمسافات بين العناصر المتجاورة.
* **`children`**: المناطق الفرعية المتداخلة مرتبة من الأعلى إلى الأسفل ومن
  اليسار إلى اليمين.

### 2. ربط الألوان والمسافات المشتركة بملف `tokens.json`

ضع لوحة الألوان الأساسية ورموز الأسطح الخاصة بالتصميم في
`src/styles/tokens.json` وأشر إليها عبر `var(--color-surface)` و
`var(--color-primary)` و`var(--color-text-muted)` (أو `AetherTheme.colors.*` في
Compose).

### 3. الترجمة ذات الحلقة المغلقة وتصحيح أخطاء وقت التشغيل

1. **تشخيصات المترجم القابلة للقراءة آليًا**: شغّل
   `bin/aether build --diagnostic-format json` حتى يتمكن وكلاء البرمجة من تحليل
   رموز الأخطاء المنظمة (`AE1xxx`–`AE2xxx`) ونطاقات الكود المصدري والإصلاحات
   المقترحة (`suggested_fix`).
2. **سجلات وقت التشغيل المنسّقة للذكاء الاصطناعي**: شغّل
   `bin/aether logs --format=ai` (أو `bin/aether logs -e`) لفحص أخطاء وقت
   التشغيل وأخطاء 404 والانهيارات في تنسيق مدمج من سطر واحد مصمم لنوافذ سياق
   النماذج اللغوية الكبيرة.
3. **التحقق المرئي التكراري**: أعد تشغيل `bin/aether inspect` على لقطات الشاشة
   المعروضة لمقارنة المربعات المحيطة المقاسة والتباعد وألوان الأسطح مع النموذج
   المرجعي.
