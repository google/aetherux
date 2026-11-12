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
title: "AI code generation and design-to-code"
sidebar_title: "AI codegen"
layout: "default"
---

Aether is built for AI-assisted UI engineering and live generative UI. Because
Aether compiles idiomatic **Compose** (`.kt`, the default dialect), **SwiftUI**
(`.swift`), **JSX** (`.tsx`), **Flutter** (`.dart`), and **A2UI** (`.a2ui`,
`.a2ui.json`, `.a2ui.jsonl`) in sub-millisecond pure Rust into a compact
cross-platform UI bundle, LLMs can generate multi-platform screens that render
natively on Android, iOS, Web, Windows, and Flutter without bespoke client glue.

## Choosing a code generation mode

Select the workflow that matches your input and latency requirements (use your
project's authoring dialect—**Compose**, **SwiftUI**, **JSX**, or **Flutter**,
defaulting to **Compose** when starting a new project):

| Mode           | Input             | Supported Dialects | When to Use        |
| :------------- | :---------------- | :----------------- | :----------------- |
| **1.           | Text prompt or    | Unstyled Aether    | Generating         |
: Prompt-to-UI   : functional spec   : Compose (`.kt`),   : interactive forms, :
: (Zero-CSS      :                   : SwiftUI            : dashboards, cards, :
: Semantic       :                   : (`.swift`), JSX    : and flows with     :
: GenUI)**       :                   : (`.tsx`), or       : ~36% fewer output  :
:                :                   : Flutter (`.dart`)  : tokens and         :
:                :                   :                    : automatic theme    :
:                :                   :                    : adaptation.        :
| **2.           | Screenshot, PNG   | Token-styled       | Matching a         |
: Design-to-Code : mock, or Figma    : Aether Compose     : specific visual    :
: (Mock to UI)** : export            : (`.kt`), SwiftUI   : layout, color      :
:                :                   : (`.swift`), JSX    : palette, and       :
:                :                   : (`.tsx`), or       : spacing hierarchy  :
:                :                   : Flutter (`.dart`)  : across Android,    :
:                :                   :                    : iOS, Web, Windows, :
:                :                   :                    : and Flutter.       :
| **3. Live A2UI | Agent tool output | A2UI (`.a2ui`,     | Streaming          |
: Streaming**    : or streaming LLM  : `.a2ui.json`,      : lightweight        :
:                : response          : `.a2ui.jsonl`)     : declarative UI     :
:                :                   :                    : cards and forms    :
:                :                   :                    : directly from an   :
:                :                   :                    : agent over SSE or  :
:                :                   :                    : WebSockets. See    :
:                :                   :                    : [Generative UI     :
:                :                   :                    : with A2UI](a2ui).  :

## Pre-installed agent skills and `llms.txt`

Every project created with `bin/aether init <app_name>` includes:

* **`AGENTS.md`**: Workspace-level instructions for AI coding agents.
*   **`.agents/skills/`**: Task-specific skills tailored to your project's
    dialect:
    *   `aether_kt_genui` / `aether_swift_genui` / `aether_jsx_genui` /
        `aether_dart_genui`: Prompt-to-UI semantic authoring rules.
    *   `aether_kt_design_to_code` / `aether_swift_design_to_code` /
        `aether_jsx_design_to_code` / `aether_dart_design_to_code`: Visual mock
        inspection and closed-loop fitting.
    *   `aether_kt_migrate` / `aether_swift_migrate` / `aether_dart_migrate`:
        Automated and guided migration from Jetpack Compose, SwiftUI, and
        Flutter.
    *   `aether_a2ui`: [A2UI](https://a2ui.org) generative UI workflows and
        authoring rules.
* **`llms.txt`**: A single-file compact reference at the repository root
  (`llms.txt`) and `/docs/llms.txt` that you can paste into any external LLM
  prompt.

## Prompt-to-UI: zero-CSS semantic authoring

When generating UI from a text prompt (without a pixel mockup), instruct the
model to **omit inline styles and manual CSS classes** and compose screens from
Aether's semantic primitives (`Card`, `Column`/`Row`, `VStack`/`HStack`,
`<Screen>`, `<fieldset>`, `<legend>`, `<h1>`–`<h6>`, `<p>`, `<label>`,
`Input`/`TextField`, `SegmentedControl`, `Picker`, `DatePicker`, `Chip`,
`Badge`, `Button`, `Dialog`).

Because `aether-components.css` and the native Compose, SwiftUI, and Flutter
token resolvers style semantic components automatically from `tokens.json`,
zero-CSS semantic authoring achieves:

*   **~36% fewer output tokens** and **~46% fewer lines of code** than manually
    styled screens.
*   **Automatic light and dark mode adaptation** across Android, iOS, Web, and
    Flutter.
*   **Minimal import boilerplate** across Compose, SwiftUI, JSX, and Flutter.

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

## Design-to-Code: translating mockups and screenshots

When translating a visual mockup or Figma screenshot into Aether code, use
Aether's visual inspection and closed-loop fitting tools instead of guessing
pixel dimensions from sight:

### 1. Extract layout and color structure (`bin/aether inspect`)

Run `bin/aether inspect` on the reference PNG to segment the image into a
hierarchical bounding-box tree with measured background/foreground hex colors,
padding, gaps, and aspect ratios:

```bash
bin/aether inspect path/to/mockup.png
```

By default, the inspector prints a budgeted Markdown layout & color calibration
table to stdout and writes annotated visual overlays (`<frame>.annotated.png`,
`<frame>.annotated.layout.png`) to `./<mockup>.inspect/`. Pass
`--emit md,json,overlay` when you also want the `MockIR` JSON containing:

* **`bbox`**: `[x, y, width, height]` in pixels for each detected region.
* **`bg` and `fg`**: Dominant surface and foreground hex colors (`#RRGGBB`).
* **`padding` and `gap`**: Measured interior padding and sibling spacing.
* **`children`**: Nested child regions ordered top-to-bottom / left-to-right.

### 2. Map shared colors and spacing to `tokens.json`

Place the mockup's primary palette and surface tokens in
`src/styles/tokens.json` and reference them via `AetherTheme.colors.*` (in
Compose and SwiftUI) or `var(--color-surface)`, `var(--color-primary)`, and
`var(--color-text-muted)`.

### 3. Closed-loop compilation and runtime debugging

1. **Machine-readable compiler diagnostics**: Run `bin/aether build
   --diagnostic-format json` so coding agents can parse structured error codes
   (`AE1xxx`–`AE2xxx`), source spans, and suggested fixes (`suggested_fix`).
2. **AI-formatted runtime logs**: Run `bin/aether logs --format=ai` (or
   `bin/aether logs -e`) to inspect runtime errors, 404s, and crashes in a
   compact single-line format tailored for LLM context windows.
3. **Iterative visual verification**: Re-run `bin/aether inspect` on rendered
   screenshots to compare measured bounding boxes, spacing, and surface colors
   against the reference mockup.
