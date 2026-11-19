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
name: aether_md
description: Authors Aether Markdown (.md) documentation pages and interactive guides compiled by aether_md_compiler into native cross-platform UIScreen Protobufs with synced multi-dialect tabs, structured API prop cards, build-time Mermaid SVG diagrams, callouts, and reactive frontmatter state.
---

# Aether Markdown Authoring Skill (`aether_md`)

Use this skill when authoring or updating Aether Markdown (`.md`) documentation
pages, interactive guides, or `markdown_mounts` content compiled by
`aether_md_compiler` (`compilers/md`).

Aether lowers CommonMark/GFM and Aether Markdown extensions directly into native
`UIScreen` Protocol Buffer trees (`zero html_passthrough`, `zero html_source`)
that render natively across Android, iOS, Web, and Flutter with automatic table
of contents, full-text search indexing, and locale/RTL support.

--------------------------------------------------------------------------------

## 1. YAML Frontmatter & Reactive State Seeding (`AE3001`)

Every `.md` document may start with a `---` YAML frontmatter block:

```markdown
---
title: "State and Storage"
sidebar_title: "State"
description: "Reactive screen state, session state, and persistent storage."
tags: [state, storage, reactivity]
layout: "default"
lang: "en"
dir: "ltr"
state.counter: "0"
state.items: ["Alpha", "Beta"]
---
```

-   **Supported Metadata Keys**:
    -   `title`: Page title (if omitted, the first `# H1` heading is promoted).
    -   `sidebar_title` (or `nav_title`): Compact label shown in the docs
        sidebar.
    -   `description`: Summary used for SEO and search result snippets.
    -   `tags`: Inline array (`[a, b]`) or YAML list (`- a`) indexed for search.
    -   `layout`: Page layout mode (`"default"` includes the docs shell,
        sidebar, and TOC).
    -   `lang` / `dir`: Document language tag and direction (`"ltr"` or
        `"rtl"`).
-   **Reactive State Seeds (`state.<key>:`)**:
    -   Scalar values (`state.filter: "all"`) seed `UIScreen.initial_state` as
        strings.
    -   Unquoted JSON arrays or objects (`state.items: [1, 2]`,
        `state.user: {"ok": true}`) seed `UIScreen.structured_state` as native
        protobuf `list_value` / `struct_value` entries.
-   **Diagnostics (`AE3001`)**: Every frontmatter block must close with a
    line-anchored `---` (or `...`), and every non-comment line must contain a
    `key: value` separator.

--------------------------------------------------------------------------------

## 2. Synced Multi-Dialect & Custom Tab Groups (`=== "Tab"`)

Use `=== "Tab Label"` (or escaped `\=== "Tab Label"`) before fenced code blocks
to create interactive segmented tab cards with per-tab copy buttons:

````markdown
=== "Compose"

```kotlin
@Composable
fun CounterCard() {
    var count by remember { mutableStateOf(0) }
    Button(onClick = { count += 1 }) { Text("Count: $count") }
}
```

=== "SwiftUI"

```swift
struct CounterCard: View {
    @State private var count = 0
    var body: some View {
        Button("Count: \(count)") { count += 1 }
    }
}
```

=== "JSX"

```tsx
export default function CounterCard() {
  const [count, setCount] = useState(0);
  return <Button onClick={() => setCount(count + 1)}>Count: {count}</Button>;
}
```

=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => setState(() => count += 1),
  child: Text('Count: $count'),
)
```
````

-   **Canonical 4-Dialect Order**: Always present multi-dialect code examples in
    the order **Compose** (`kotlin`) → **SwiftUI** (`swift`) → **JSX** (`tsx`) →
    **Flutter** (`dart`).
-   **Automatic Cross-Page Persistence**:
    -   Any tab group containing 2 or more authoring dialect labels
        (`Compose`/`Kotlin`, `SwiftUI`/`Swift`, `JSX`/`TSX`/`TypeScript`,
        `Flutter`/`Dart`, plus optional `Markdown` on localization pages;
        parenthetical qualifiers like `=== "Compose (Android)"` are allowed)
        automatically binds to `storage.ae_doc_dialect`. Selecting a dialect tab
        on one page switches all dialect tab groups across the entire
        documentation site.
    -   Non-dialect tab groups (e.g., `=== "npm"` / `=== "yarn"` or
        `=== "Android"` / `=== "iOS"`) bind to a deterministic content-addressed
        key (`storage.ae_doc_tab_<hash>`).

--------------------------------------------------------------------------------

## 3. Structured API Property Cards (```` ```props```` / ```` ```api-props````)

Use a ```` ```props```` (or ```` ```api-props````) fence—either standalone or
inside a `=== "Tab"` pane—to render a styled 2-line-per-property API reference
table instead of a raw code block:

````markdown
```props title="Button Properties"
- name: variant
  type: "'primary' | 'secondary' | 'outline' | 'ghost' | 'destructive'"
  default: "'primary'"
  description: Visual prominence style of the button.

- name: onClick
  type: "() -> Unit"
  required: true
  description: |
    Callback invoked when the user activates the button.
    Supports inline Markdown such as `code` and [links](state).

- name: legacy Flat
  type: "boolean"
  deprecated: true
  description: Replaced by `variant="ghost"`.
```
````

-   **Supported Entry Keys**:
    -   `name` (or `prop` / `property`): Property identifier badge.
    -   `type` (or `signature`): Syntax-highlighted type signature.
    -   `default` (or `default_value`): Default value badge (`default: ...`).
    -   `required`: `true` | `false` (or `optional: true` | `false`) — renders a
        `required` warning badge.
    -   `deprecated`: `true` | `false` — renders a `deprecated` error badge.
    -   `description` (or `desc` / `summary`): Single-line string, folded block
        (`>`), or literal block (`|`) parsed as inline Markdown and indexed for
        search.
-   JSON array syntax
    (`[{"name": "...", "type": "...", "required": true, "description": "..."}]`)
    is also accepted.

--------------------------------------------------------------------------------

## 4. Fenced Code Blocks & Line Highlighting

Standard fenced code blocks compile into `CodeBlock` cards with compile-time
syntax highlighting, a language badge, and a clipboard copy button.

````markdown
```kotlin title="src/index.kt" showLineNumbers {2,4-6}
@Screen(title = "Home")
@Composable
fun HomeScreen() {
    var ready by remember { mutableStateOf(true) }
    Text(if (ready) "Online" else "Offline")
}
```
````

-   **`title="..."`**: Displays a filename or header title on the left of the
    code card header bar.
-   **`showLineNumbers`** (or **`linenums`**): Renders a monospace line-number
    gutter.
-   **`{2,4-6}`**: Highlights 1-based lines and line ranges with
    `.ae-code-line-highlight`.

--------------------------------------------------------------------------------

## 5. Build-Time Mermaid Vector Diagrams (`AE3002`, `AE3003`)

```` ```mermaid```` blocks compile at build time into native cross-platform
`NodeType::Svg` vector trees (`SvgElement` primitives styled with
`var(--color-*)` theme tokens) inside an interactive `[ 📊 Diagram | 📄 Source ]`
switcher card:

````markdown
```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    A["Source (.kt / .swift / .tsx / .dart)"] --> B["Rust Compiler"]
    B --> C["UIScreen (.pb)"]
```
````

-   **Supported Diagram Types**:
    1.  `flowchart TD` / `flowchart LR` / `flowchart RL` / `flowchart BT` (or
        `graph TD` / `graph LR`)
    2.  `sequenceDiagram` (`autonumber`, `actor`, `participant`, `->>`, `-->>`,
        `alt`/`else`/`opt`/`loop`, `Note`)
    3.  `stateDiagram-v2` / `stateDiagram`
    4.  `classDiagram` (`<<interface>>`, visibility `+`/`-`/`#`/`~`, `*`
        abstract, `$` static, relationships)
    5.  `erDiagram` (`||--o{`, entity attribute blocks with `PK`/`FK`/`UK`)
    6.  `pie` (`pie showData`, `title`, `"Slice" : 42`)
    7.  `xychart-beta` (`title`, `x-axis`, `y-axis`, `bar [...]`, `line [...]`)
-   **RTL Mirroring**: Add `%%{aether: {mirrorInRtl: true}}%%` to automatically
    swap `LR` ↔ `RL` flow direction when rendering in RTL locales (`ar`, `he`,
    `ar-XB`, or `dir: "rtl"`).
-   **Quoting Labels**: Always quote node labels containing parentheses,
    brackets, or colons (e.g., `A["Label (Info)"]`).
-   **Diagnostics**:
    -   `AE3002`: Empty Mermaid block or unrecognized diagram header keyword.
    -   `AE3003`: Unsupported Mermaid diagram type (`gantt`, `mindmap`,
        `timeline`, `gitGraph`, etc.) — use a `flowchart` or Markdown table
        instead.

--------------------------------------------------------------------------------

## 6. Callouts, Disclosures, Tables & Inline HTML (`AE3004`, `AE3005`)

### Callouts / Admonitions

Both GitHub Alert blockquotes and Docusaurus `:::` admonitions compile into
themed `Callout` cards (`Note`, `Tip`, `Important`, `Warning`, `Caution`) with
optional custom titles:

```markdown
> [!NOTE]
> Standard note callout.

> [!TIP:Performance Tip]
> Callout with a custom header title.

:::warning[Migration Notice]
Docusaurus-style admonition with a custom title.
:::
```

-   Supported markers: `[!NOTE]` / `[!INFO]`, `[!TIP]`, `[!IMPORTANT]`,
    `[!WARNING]`, `[!CAUTION]` / `[!DANGER]`, and `:::note` / `:::info`,
    `:::tip` / `:::success`, `:::important`, `:::warning` / `:::warn`,
    `:::caution` / `:::danger` / `:::error`.

### Disclosures (`<details>`)

```markdown
<details open>
<summary>Expand implementation details</summary>

Hidden Markdown content with `code` and [links](/docs/state).

</details>
```

### Multiline Table Continuation Rows (`: ... :`)

To keep wide GFM tables readable within 80–100 columns without breaking table
parsing, continue any `| ... |` row on the immediately following lines using
`: cell1 : cell2 :` delimiters:

```markdown
| Dialect | Entrypoint | State Primitive |
| :------ | :--------- | :-------------- |
| Compose | `@Composable` | `remember {` |
:         : `fun Screen()` : `mutableStateOf(...) }` :
```

### Supported Inline HTML & Accessibility Rules

-   **Inline HTML tags**: `<kbd>`, `<mark>`, `<sub>`, `<sup>`, `<small>`, `<u>`
    / `<ins>`, `<s>` / `<del>`, `<b>` / `<strong>`, `<i>` / `<em>`, `<code>`,
    `<br>`, `<hr>`, `<a href="...">`, and
    `<img src="..." alt="..." width="..." height="...">`.
-   **Headings & Anchors**: `## H2` and `### H3` headings automatically populate
    the page Table of Contents and deep-link search index. Override a heading's
    slug with `{#custom-id}` (e.g., `## Custom Section {#custom-id}`).
-   **Image Alt Text (`AE3005`)**: Always provide descriptive alt text on
    Markdown (`![Architecture overview](/images/arch.png)`) and HTML
    (`<img alt="..." ...>`) images; empty `![](...)` emits warning `AE3005`.
-   **Nesting Ceiling (`AE3004`)**: Block container nesting deeper than 64
    levels emits warning `AE3004` and flattens excess depth.

--------------------------------------------------------------------------------

## 7. Mounting & Localizing Docs (`aether_app_config.json`)

Configure documentation mounts under `markdown_mounts` in
`aether_app_config.json`:

-   Place default-locale `.md` files in `src/<mount.dir>/` (e.g.,
    `src/docs/quickstart.md` → route `/docs/quickstart`) and list them under
    `navigation` categories. Any `.md` file in the directory not listed in
    `navigation` is still compiled and indexed under **Additional Resources**.
-   Place translated `.md` files in `src/<mount.dir>/<locale>/<file>.md` (e.g.,
    `src/docs/es/quickstart.md`, `src/docs/ar/quickstart.md`,
    `src/docs/ja/quickstart.md`). `aether_md_compiler` automatically resolves
    localized pages with fallback to the default locale.
