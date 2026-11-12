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
title: "Generative UI with A2UI"
sidebar_title: "A2UI"
layout: "default"
---

In addition to Compose (`.kt`), SwiftUI (`.swift`), JSX (`.tsx`), Flutter
(`.dart`), and Markdown (`.md`), Aether natively supports
**[A2UI](https://a2ui.org)** so AI agents and LLMs can generate and stream
declarative UI surfaces that render natively across Android, iOS, Web, Windows,
and Flutter.

For the A2UI specification, message format, and standard component catalog, see
the official A2UI documentation at **[https://a2ui.org](https://a2ui.org)**.

## Choosing between A2UI and full authoring dialects

* **Use A2UI (`.a2ui`, `.a2ui.json`, `.a2ui.jsonl`)** when an AI agent or LLM
  endpoint streams declarative forms, cards, and modals from the standard A2UI
  component catalog without custom styling or client-side scripting.
*   **Use Zero-CSS Compose, SwiftUI, JSX, or Flutter** when you want compact
    semantic authoring with full access to data comprehensions
    (`map`/`filter`/`reduce`), responsive layouts, locale-aware formatting
    (`Intl` / `formatNumber`), inline `<svg>` / `<canvas>`, and custom theme
    styling. See [AI code generation and design-to-code](ai_codegen).

## Using A2UI in an Aether project

### 1. Place A2UI files in `src/`

Add `.a2ui`, `.a2ui.json`, or `.a2ui.jsonl` files anywhere under `src/` in your
Aether app alongside your `.kt`, `.swift`, `.tsx`, `.dart`, and `.md` routes:

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── flights/
        └── booking.a2ui.json
```

### 2. Run or build with `bin/aether`

Use the standard `bin/aether` CLI commands to preview or bundle your app:

```bash
# Start the live development server and preview across platforms
bin/aether dev --app apps/my_app

# Build the multi-platform application bundle
bin/aether build --app apps/my_app
```

`bin/aether` automatically detects and compiles all A2UI routes in `src/` so
they render natively on Android, iOS, Web, Windows, and Flutter with zero
client-side setup.

### 3. Pre-installed agent skill

Every project created with `bin/aether init <app_name>` includes the
`aether_a2ui` skill in `.agents/skills/aether_a2ui/`, giving AI coding agents
built-in instructions for generating valid A2UI surfaces in your workspace.
