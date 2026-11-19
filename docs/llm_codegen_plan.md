<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# AetherUX LLM Codegen, Design-to-Code, and Generative UI Architecture

This document outlines the architecture, authoring workflows, and developer
tooling that make AetherUX optimal for both **human + coding agent workflows**
(scaffolding and building apps with AI coding assistants) and **live
generative UI workflows** (streaming UI from an LLM at request time).

## 1. Three AI Codegen Workflows

AetherUX supports three distinct AI UI generation modes, each with dedicated
skills, compiler diagnostics, and documentation:

| Workflow       | Goal        | Primary        | Key Tools & Skills                               |
:                :             : Dialects       :                                                  :
| :------------- | :---------- | :------------- | :----------------------------------------------- |
| **1.           | Generate    | Unstyled       | `skills/aether_jsx_genui/SKILL.md`,              |
: Prompt-to-UI   : interactive : Aether JSX     : `skills/aether_compose_genui/SKILL.md`,          :
: (Semantic      : screens     : (`.tsx`),      : `skills/aether_flutter_genui/SKILL.md`,          :
: GenUI)**       : from a text : Kotlin Compose : `skills/aether_swiftui_genui/SKILL.md`           :
:                : prompt with : DSL (`.kt`),   :                                                  :
:                : minimal     : or Flutter /   :                                                  :
:                : output      : Dart (`.dart`) :                                                  :
:                : tokens and  :                :                                                  :
:                : automatic   :                :                                                  :
:                : theming.    :                :                                                  :
| **2.           | Match a     | Token-styled   | `bin/aether inspect`, `aether_render`,           |
: Design-to-Code : visual      : Aether JSX     : `aether_fit`,                                    :
: (Mock /        : mockup or   : (`.tsx`),      : `skills/aether_jsx_design_to_code/SKILL.md`,     :
: Screenshot to  : Figma       : Kotlin Compose : `skills/aether_compose_design_to_code/SKILL.md`, :
: UI)**          : screenshot  : DSL (`.kt`),   : `skills/aether_flutter_design_to_code/SKILL.md`, :
:                : with high   : or Flutter /   : `skills/aether_swiftui_design_to_code/SKILL.md`  :
:                : with high   : or Flutter /   :                                                  :
:                : pixel and   : Dart (`.dart`) :                                                  :
:                : structural  :                :                                                  :
:                : fidelity    :                :                                                  :
:                : across Web, :                :                                                  :
:                : Android,    :                :                                                  :
:                : iOS,        :                :                                                  :
:                : Windows,    :                :                                                  :
:                : and         :                :                                                  :
:                : Flutter.    :                :                                                  :
| **3. Live A2UI | Stream      | A2UI Express   | `aether_a2ui_compiler`,                          |
: / A2UI Express : compact     : (`.a2ui`) or   : `skills/aether_a2ui/SKILL.md`                    :
: Streaming**    : declarative : A2UI v1.0      :                                                  :
:                : UI payloads : JSON/JSONL     :                                                  :
:                : from an LLM : (`.a2ui.json`, :                                                  :
:                : agent over  : `.a2ui.jsonl`) :                                                  :
:                : SSE or      :                :                                                  :
:                : WebSockets. :                :                                                  :

## 2. Prompt-to-UI: Zero-CSS Semantic Authoring

When generating UI from a functional prompt without a pixel mockup, LLMs
should emit **zero inline CSS** (`style={{...}}` or `className="..."`) and
rely on Aether's semantic components and layout primitives:

-   **Layout containers**: `<Screen title="...">`, `<VStack>`, `<HStack>`,
    `<Stack>`, `<ZStack>`, `<Box>`, `<ScrollView>`, `<AppBar>`, `<section>`,
    `<article>`, `<form>`, `<fieldset>` + `<legend>`, `<Dialog open={...}>`,
    `<Drawer open={...}>`
-   **Typography**: `<h1>`–`<h6>`, `<p>`, `<small>`, `<strong>`, `<em>`,
    `<code>`, `<pre>`, `<blockquote>`, `<Text>`
- **Interactive controls**:
    -   `<Button variant="primary" | "secondary" | "outline" | "ghost" |
        "destructive" size="xs" | "sm" | "md" | "lg" | "xl" disabled={...}
        onClick={...}>`
    -   `<Badge variant="primary" | "secondary" | "outline" | "destructive">`
    -   `<Chip variant="primary" | "secondary" | "outline" | "ghost" |
        "destructive" selected={...} onClick={...}>`
    -   `<label>Field <Input placeholder="..." value={...} onChange={...}
        required="..." pattern="..." title="..." /></label>`
    -   `<SegmentedControl options={[...]} selected={...} onChange={...} />`
    -   `<Picker value={...} onChange={...}><option
        value="...">...</option></Picker>`
    -   `<DatePicker value={...} min="..." max="..." onChange={...} />`
    -   `<Switch>`, `<Checkbox>`, `<RadioButton>`, `<Slider>`, `<ProgressBar>`,
        `<ActivityIndicator>`, `<Gauge>`

Because `core/styles/aether-components.css` and the native
Compose/SwiftUI/Flutter token resolvers automatically style these semantic
primitives using `tokens.json`, zero-CSS Aether JSX achieves: - **~36% fewer
output tokens** and **~46% fewer lines of code** than manually styled JSX. -
**Full multi-platform parity** across Web, Android, iOS, and Flutter with
automatic light/dark mode support.

## 3. Design-to-Code: Visual Grounding and Closed-Loop Fitting

When translating a screenshot or mock into Aether code: 1. **Extract layout &
color measurements**: Run `bin/aether inspect <mock.png>` to emit a budgeted
Markdown layout/color calibration table on stdout and annotated visual overlays
(`<frame>.annotated.png`, `<frame>.annotated.layout.png`) in `./<mock>.inspect/`
(pass `--emit md,json,overlay` when `MockIR` JSON is also needed). 2. **Map to
design tokens**: Put shared palette colors and typography scales into
`src/styles/tokens.json` (`var(--color-surface)`, `var(--color-primary)`,
`var(--space-md)`). 3. **Compile, debug, and verify**: Run
`bin/aether build --diagnostic-format json` for structured compiler diagnostics,
`bin/aether logs --format=ai` for runtime error triage, and `aether_render` /
`aether_fit` to optimize numeric spacing literals against the target image.

## 4. App Template and Scaffolder Integration

Every app scaffolded via `bin/aether init <app_name>` includes: -
**`AGENTS.md`**: Workspace instructions for AI coding assistants covering
project structure, ambient globals (`ambient.d.ts`), semantic components,
data/host wiring, design tokens, and verification commands. -
**`.agents/skills/`**: Pre-installed dialect-matched skills (`aether_jsx_genui`
and `aether_jsx_design_to_code` for TypeScript/JSX apps; `aether_compose_genui`
and `aether_compose_design_to_code` for Kotlin Compose apps; plus
`aether_a2ui`). - **`llms.txt`**: A single-file compact reference in
`apps/aetherux/src/docs/llms.txt` and the repository root for pasting into any
external LLM context window.
