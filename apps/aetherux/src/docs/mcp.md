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
title: "MCP server and CLI verification"
sidebar_title: "MCP and CLI verification"
description: "Connect Aether's Model Context Protocol (MCP) server and CLI to validate, auto-fix, layout-audit, pixel-fit, and simulate UI surfaces."
tags: [mcp, cli, ai, codegen, inspect, fix, fit]
layout: "default"
---

Aether includes a built-in Model Context Protocol (MCP) server
(`bin/aether mcp`) and companion CLI commands that give coding agents a
deterministic visual compiler, layout auditor, and pixel-fitting engine for
**Android, iOS, Web, and Flutter**.

Instead of waiting on Gradle, Xcode Previews, or a headless browser on every
edit, your coding agent can validate, auto-repair, pixel-fit, and simulate
Aether routes and [A2UI](a2ui) surfaces directly:

*   **Authoring embedded surfaces or greenfield apps**: Verify `.kt`, `.swift`,
    `.tsx`, `.dart`, `.md`, and `.a2ui` routes against `AE4001`–`AE4008` layout
    rules, repair Aether diagnostics with zero LLM tokens (`aether_fix`), fit
    numeric style literals to mock PNGs (`aether_fit`), and simulate multi-step
    user interactions (`aether_sim`).
*   **Pixel-only mock calibration (`aether_inspect` / `bin/aether inspect`)**:
    Measure any exported Figma, Sketch, or Penpot PNG from pixels alone into a
    token-budgeted Markdown calibration table, structured layout JSON, and
    ID-labeled overlays—even on design mocks outside an Aether workspace.

## Configure `aether mcp` in your coding agent

Register `aether mcp` as a `stdio` MCP server in your coding agent's
configuration (for example, `.mcp.json` or `~/.gemini/settings.json`). If you're
working inside a repository clone, point `command` to `./bin/aether` instead of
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

Once connected, the MCP server also exposes Aether's authoring reference
(`llms.txt`) and dialect skills (`aether_compose_genui`, `aether_swiftui_genui`,
`aether_jsx_genui`, `aether_flutter_genui`, `aether_a2ui`, and design-to-code
skills) as MCP resources.

## Closed-loop agent verification workflow

When generating or editing an Aether surface—whether embedded inside an existing
host app or part of a greenfield multiplatform app—the agent runs a fast
headless verification loop before presenting the result:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    A["Design mock PNG<br/>or prompt"] --> B["aether_inspect<br/>(calibration table)"]
    B --> C["Agent writes Aether<br/>.kt, .swift, .tsx, or .dart"]
    C --> D["aether_fix + aether_fit<br/>(0 LLM tokens)"]
    D --> E["aether_render + aether_sim<br/>(visual + state check)"]
    E --> F["Bundle for embedded host<br/>or greenfield app"]
```

Compose, SwiftUI, and Flutter screens use standard platform imports, while JSX
screens use zero-import ambient hooks and primitives:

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

## MCP tool reference

Call the inner-loop verification tools in the order listed in the following
table before invoking project-wide build or server tools:

| Tool                  | Purpose                                              |
| :-------------------- | :--------------------------------------------------- |
| **`aether_validate`** | Runs static syntax, semantic, and sandbox            |
:                       : diagnostics (`AE1xxx`–`AE2xxx`) on `.kt`, `.swift`,  :
:                       : `.tsx`, `.dart`, `.md`, or `.a2ui` sources and       :
:                       : previews machine-applicable fixes.                   :
| **`aether_fix`**      | Applies deterministic Aether compiler fixes (icon    |
:                       : catalog variants `AE1093`, unused platform imports   :
:                       : `AE2002`, JSX text escapes `AE1001`, TeX math        :
:                       : `AE1101`, missing imports `AE1047`, and              :
:                       : `attr="default"` `AE1066`) using zero LLM tokens.    :
| **`aether_inspect`**  | Extracts a Markdown layout and color calibration     |
:                       : table from any target mock PNG, or renders your      :
:                       : Aether source headlessly to check `AE4001`–`AE4008`  :
:                       : layout audits and compute SSIM against a mock.       :
| **`aether_fit`**      | Tunes numeric style literals (`fontSize`, `padding`, |
:                       : `gap`, `borderRadius`, `width`, and `height`) via    :
:                       : coordinate descent to maximize visual SSIM against a :

\: : mock PNG using zero LLM tokens. With `audit: true` : : : (the default) it
also removes layout overflow, : : : clipping, and overlap (`AE6101`–`AE6104`,
`AE6202`), : : : and with no `goldenPath` it fits layout alone at : : :
`viewport` (default `390x844`). : | **`aether_render`** | Renders a single
viewport or a two-by-two responsive | : : contact sheet (`320x568`, `390x844`,
`768x1024`, and : : : `1280x800`) plus optional side-by-side golden diff : : :
overlays. : | **`aether_sim`** | Executes a scripted sequence of user actions
| : : (`click`, `input`, `submit`, and `navigate`) and : : : returns a
horizontal filmstrip PNG alongside state : : : diffs for each step. : |
**`aether_compile`** | Returns the compiled UI layout tree JSON, initial | : :
state map, and lowered expression table for : : : inspection. : |
**`aether_i18n`** | Extracts translation keys, checks ICU plural | : :
categories, and verifies locale catalog completeness : : : across
`locales/*.json`. : | **`aether_logs`** | Returns recent AI-formatted,
deduplicated compile | : : and runtime errors from the active dev server. : |
**`aether_build`** | Compiles an entire Aether application directory into | : :
production or development bundles across **Android, : : : | iOS, Web, and
Flutter**. : | **`aether_server`** | Starts, stops, or queries the status of the
| : : background Aether development server and Studio : : : workbench. :

`aether_validate`, `aether_render`, `aether_sim`, and `aether_fit` render
controls and icons for the source's own platform by default (`platform: "auto"`:
SwiftUI as iOS with SF Symbols, JSX as web, Compose and Flutter as Android);
pass `platform` (`android`, `ios`, or `web`) or `iconSet` to override. Layout,
contrast, and golden findings on Compose, SwiftUI, and Flutter sources report
the authored `.kt`, `.swift`, or `.dart` file, line, and snippet.

For screens in apps that do not use the Aether runtime, pass `standalone: true`
to `aether_validate`, `aether_render`, `aether_sim`, `aether_fit`, or
`aether_fix`: Aether-only constructs are reported as `AE2119` with the stock
idiom, and Aether-only findings (`AE1093`, `AE6001`–`AE6003`) are hidden. See
[the CLI guide](cli) for details.

## Run the same loop from the CLI

Every inner-loop MCP operation has a direct `bin/aether` CLI counterpart for
local scripts and Continuous Integration (CI) pipelines:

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

## Next steps

*   **[AI UI generation](ai_codegen)**: Dive deeper into prompt-to-UI rules,
    `AE4001`–`AE4008` visual audit codes, and the 50-task `evals/` benchmark
    suite.
*   **[A2UI and live agent streaming](a2ui)**: Stream **A2UI** responses from
    backend agents into native apps, or expose interactive screen actions with
    `useTool` and `<McpApp>`.
*   **[Client SDKs](android)**: Embed an `AetherHost` into existing **Android,
    iOS, Web, and Flutter** apps.
