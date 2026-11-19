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

Aether is built for AI-assisted UI engineering and live generative UI across
**Android, iOS, Web, and Flutter**.

Because Aether compiles idiomatic **Compose** (`.kt`), **SwiftUI** (`.swift`),
zero-import **JSX** (`.tsx`), **Flutter** (`.dart`), and **A2UI** (`.a2ui` and
`.a2ui.json`) fast, coding agents can validate, auto-repair, pixel-fit, and
simulate UI surfaces—whether you're embedding live surfaces inside an existing
app or building a greenfield multiplatform app.

## Choose a generation workflow

The following table compares Aether's three AI UI workflows:

| Workflow         | Input           | Authoring format  | When to use        |
| :--------------- | :-------------- | :---------------- | :----------------- |
| **Prompt-to-UI   | Text prompt or  | Compose (`.kt`),  | Generating         |
: (semantic        : functional spec : SwiftUI           : interactive forms, :
: GenUI)**         :                 : (`.swift`), JSX   : dashboards, cards, :
:                  :                 : (`.tsx`), or      : and flows with     :
:                  :                 : Flutter (`.dart`) : ~36% fewer output  :
:                  :                 :                   : tokens and         :
:                  :                 :                   : automatic light    :
:                  :                 :                   : and dark theme     :
:                  :                 :                   : adaptation.        :
| **Design-to-code | Screenshot, PNG | Compose (`.kt`),  | Matching exact     |
: (mock to UI)**   : mock, or Figma  : SwiftUI           : bounds,            :
:                  : export          : (`.swift`), JSX   : typography, color  :
:                  :                 : (`.tsx`), or      : palettes, and      :
:                  :                 : Flutter (`.dart`) : spacing            :
:                  :                 :                   : hierarchies across :
:                  :                 :                   : **Android, iOS,    :
:                  :                 :                   : Web, and Flutter** :
:                  :                 :                   : via [`bin/aether   :
:                  :                 :                   : mcp`](mcp).        :
| **Live A2UI      | Agent tool      | A2UI (`.a2ui`,    | Streaming          |
: streaming**      : output or       : `.a2ui.json`,     : declarative UI     :
:                  : streaming LLM   : `.a2ui.jsonl`)    : cards, forms, and  :
:                  : response        :                   : modals directly    :
:                  :                 :                   : from a backend     :
:                  :                 :                   : agent into         :
:                  :                 :                   : `AetherHost` :
:                  :                 :                   : or `<AetherHost>`. :
:                  :                 :                   : See [A2UI and live :
:                  :                 :                   : agent              :
:                  :                 :                   : streaming](a2ui).  :

## Preinstalled agent skills and `llms.txt`

Every project created with `bin/aether init <app_name>` (and every session
connected to [`bin/aether mcp`](mcp)) includes:

*   **`AGENTS.md`**: Workspace instructions for coding agents.
*   **`.agents/skills/`**: Task-specific skills matched to your dialect:
    *   `aether_compose_genui`, `aether_swiftui_genui`, `aether_jsx_genui`, and
        `aether_flutter_genui`: Semantic prompt-to-UI authoring rules.
    *   `aether_compose_design_to_code`, `aether_swiftui_design_to_code`,
        `aether_jsx_design_to_code`, and `aether_flutter_design_to_code`: Mock
        calibration, layout auditing, and closed-loop numeric style fitting.
    *   `aether_compose_migrate`, `aether_swiftui_migrate`, and
        `aether_flutter_migrate`: Guided migration between native frameworks and
        Aether routes.
    *   `aether_a2ui`: **A2UI** streaming syntax rules.
*   **`llms.txt`**: A compact single-file reference at the repository root
    (`llms.txt`) and `/docs/llms.txt` for pasting into any LLM prompt.

## Prompt-to-UI: semantic authoring

When generating UI from a functional prompt without a pixel mockup, instruct the
model to compose screens from semantic components—using standard platform
imports in Compose (`androidx.compose.*`), SwiftUI (`SwiftUI`), and Flutter
(`package:flutter/material.dart`), and zero-import ambient hooks and tags in
JSX—instead of verbose inline CSS:

*   **~36% fewer output tokens** and **~46% fewer lines of code** than manually
    styled layouts.
*   **Automatic light and dark mode adaptation** across **Android, iOS, Web, and
    Flutter**.
*   **Direct native rendering** through platform UI primitives without a virtual
    DOM.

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

## Design-to-code: the four-stage closed-loop pipeline

Instead of asking an LLM to guess pixel coordinates across expensive
vision-model retries, Aether separates **deterministic AST and numeric
optimization** (zero LLM tokens) from **semantic layout authoring**:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    M["1. Inspect mock<br/>(aether inspect)"] --> G["0-shot codegen<br/>(.kt, .swift, .tsx, .dart)"]
    G --> X["2. AST auto-fix<br/>(aether fix, 0 tokens)"]
    X --> F["3. Coordinate-descent fit<br/>(aether fit, 0 tokens)"]
    F --> R["4. Audit + simulate<br/>(aether_render / aether_sim)"]
```

### Stage 1: Calibrate bounds and colors (`bin/aether inspect`)

Run `bin/aether inspect` on a target PNG or Figma export before generating code:

```bash
bin/aether inspect designs/checkout_mock.png
```

By default, the inspector prints a budgeted Markdown layout and color
calibration table to stdout (`[x, y, width, height]` regions, dominant surface
and text hex colors, measured padding, and sibling gaps) and writes annotated
visual overlays (`<frame>.annotated.png` and `<frame>.annotated.layout.png`) to
`./designs/checkout_mock.png.inspect/`. Pass `--emit md,json,overlay` when you
also need the raw `MockIR` JSON.

### Stage 2: Apply zero-token AST auto-fixes (`bin/aether fix`)

Before spending another LLM turn on a compile error, run `bin/aether fix` (or
the `aether_fix` MCP tool). It applies deterministic edits across all four
dialects:

*   **Compose, SwiftUI, and Flutter**: Normalizes non-portable icon variants to
    cross-platform catalog glyphs (`AE1093`) and removes unused platform-only
    imports (`AE2002`).
*   **JSX and TSX**: Escapes raw `<`, `>`, `}`, and TeX math braces in JSX text
    (`AE1001` and `AE1101`), inserts missing local component imports (`AE1047`),
    and strips invalid `attr="default"` attributes (`AE1066`).

```bash
bin/aether fix --input src/CheckoutScreen.kt
```

### Stage 3: Pixel-fit numeric style literals (`bin/aether fit`)

LLMs routinely approximate font sizes, padding, gaps, and corner radii by a few
pixels. `bin/aether fit` (and `aether_fit` in MCP) runs deterministic coordinate
descent directly over the AST's numeric literals (`fontSize`, `padding`, `gap`,
`borderRadius`, `width`, and `height`), re-rendering in memory after each
candidate step to maximize SSIM against the target mock PNG—using **zero LLM
tokens**:

```bash
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png
```

### Stage 4: Run headless layout audits and interactive simulations

Verify layout health and interactive behavior before committing:

*   **Visual and layout audits (`AE4001`–`AE4008`)**: `aether_inspect` and
    `aether_render` detect text clipping, sibling overlap, viewport overflow,
    tiny tap targets, and low-contrast foreground/background pairs across a
    two-by-two multi-viewport contact sheet (`320x568`, `390x844`, `768x1024`,
    and `1280x800`).
*   **Interactive filmstrips (`aether_sim`)**: Script user actions (`click`,
    `input`, `submit`, and `navigate`) and inspect the rendered horizontal
    filmstrip PNG alongside state diffs after every step.
*   **Benchmark harness (`evals/`)**: Measure your model or prompt across
    Aether's 50-task multi-dialect benchmark (`0-Shot` → `+ Fix` → `+ Fit` →
    `+ Repair`) documented in `evals/README.md`.
