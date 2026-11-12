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
name: aether_a2ui
description: Generates A2UI Express v1.0 (.a2ui) or A2UI v1.0 JSON/JSONL (.a2ui.json, .a2ui.jsonl) payloads that compile into Aether UIScreen Protobufs via aether_a2ui_compiler.
---

# Aether A2UI & A2UI Express Skill

Use this skill when generating declarative agent-to-UI payloads in **A2UI
Express v1.0** (`.a2ui`) or **A2UI v1.0 JSON / JSONL** (`.a2ui.json`,
`.a2ui.jsonl`) for compilation via `aether_a2ui_compiler` or live streaming.

## When to Choose A2UI Express vs. Aether JSX

- **Choose A2UI Express (`.a2ui`)** when streaming compact, standard-catalog
  forms, cards, and modals from an LLM agent where minimal token count is the
  top priority and no custom CSS, 2D canvas, or custom client scripting is
  needed.
- **Choose Aether JSX (`.tsx`)** (see `aether_jsx_genui`) when you need
  virtually identical token efficiency (~288 vs. ~256 output tokens) **plus**
  full expressions (`map`/`filter`/`reduce`), i18n
  (`formatNumber`/`formatDateTime`), responsive `@media`, SVG/Canvas, or
  custom styling.

## A2UI Express v1.0 (`.a2ui`) Syntax Reference

An A2UI Express document has an optional `~data` preamble followed by a
`~view` tree:

```text
~data
<json-pointer>: <json-value>

~view
<root-component>
```

### 1. Component Syntax
`id:ComponentName(pos0, pos1, ..., key=val, ...) { children }`
- Omit `id:` when not referenced by tests or styles (the compiler synthesizes
  a deterministic ID).
- Children inside `{ ... }` are separated by newlines or `;`.

### 2. Values & Bindings
- **Strings**: `"double-quoted"`
- **Numbers / Booleans**: `42`, `3.14`, `true`, `false`
- **Data bindings**: `$/path` (absolute JSON pointer into `~data`, e.g.,
  `$/user/name`) or `$item` (relative inside a template repeat `{for item in
  $/items: ...}`)
- **String interpolation**: `"Hello ${/user/name}!"`
- **Formatters**: `formatNumber($/price, currency="USD")`, `formatDate($/date,
  format="yyyy-MM-dd")`, `pluralize($/count, one="1 item", other="${/count}
  items")`

### 3. Positional Arguments by Component

| Component | Positional Args | Common Named Props | Children |
| :--- | :--- | :--- | :--- |
| `Text` | `(text, variant?)` (`h1`..`h5`, `body`, `caption`) | — | none |
| `Image` | `(url, variant?)` (`icon`, `avatar`, `smallFeature`, `mediumFeature`, `largeFeature`, `header`) | `fit="cover"\|"contain"`, `alt="..."` | none |
| `Icon` | `(name)` | — | none |
| `Video` / `AudioPlayer` | `(url)` | `description="..."` | none |
| `Row` / `Column` | `()` | `justify="start"\|"center"\|"end"\|"spaceBetween"`, `align="start"\|"center"\|"end"\|"stretch"` | `{ ... }` |
| `List` | `()` | `direction="vertical"\|"horizontal"`, `align=...` | `{ ... }` or `{for item in $/list: ...}` |
| `Card` | `()` | — | `{ singleChild }` |
| `Tabs` | `()` | — | `{ "Tab 1": Child1(...) "Tab 2": Child2(...) }` |
| `Modal` | `()` | — | `{ trigger: Button(...) content: Column(...) }` |
| `Divider` | `()` | `axis="horizontal"\|"vertical"` | none |
| `Button` | `(label)` | `variant="primary"\|"borderless"`, `action=event(...)`, `checks=[...]` | optional `{ Icon(...) }` |
| `TextField` | `(label, value?)` | `variant="shortText"\|"longText"\|"number"\|"obscured"`, `checks=[...]` | none |
| `CheckBox` | `(label, value)` | `checks=[...]` | none |
| `ChoicePicker` | `(label, options, value)` | `variant="mutuallyExclusive"\|"multipleSelection"`, `displayStyle="checkbox"\|"chips"`, `checks=[...]` | none |
| `Slider` | `(label, min, max, value)` | `checks=[...]` | none |
| `DateTimeInput` | `(label, value)` | `enableDate=true`, `enableTime=true`, `min="..."`, `max="..."`, `checks=[...]` | none |

### 4. Validation Checks & Actions
- **Checks**: `checks=[check(required($/email), "Email is required"),
  check(email($/email), "Invalid email")]`
  - Built-in predicates: `required(val)`, `email(val)`, `regex(val, pattern)`,
    `length(val, min=..., max=...)`, `numeric(val, min=..., max=...)`,
    `and(...)`, `or(...)`, `not(...)`.
- **Actions**:
  - `action=event("submit_order", { item: $/item, qty: $/qty })`
  - `action=set($/open, true)`

### 5. Canonical A2UI Express Example

```text
~data
/name: ""
/email: ""
/role: ["dev"]

~view
Card() {
  Column() {
    Text("Team Onboarding", h2)
    TextField("Full Name", $/name, checks=[
      check(required($/name), "Name is required")
    ])
    TextField("Work Email", $/email, checks=[
      check(required($/email), "Email is required"),
      check(email($/email), "Enter a valid work email")
    ])
    ChoicePicker("Role", [
      {label: "Developer", value: "dev"},
      {label: "Designer", value: "design"},
      {label: "Product Manager", value: "pm"}
    ], $/role, variant="mutuallyExclusive", checks=[
      check(required($/role), "Select a role")
    ])
    Button("Complete Setup", variant="primary",
      checks=[
        check(required($/name), "Name is required"),
        check(email($/email), "Enter a valid work email"),
        check(required($/role), "Select a role")
      ],
      action=event("complete_onboarding", {name: $/name, email: $/email, role: $/role})
    )
  }
}
```
