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

# Mermaid-Live Guide

Mermaid-Live compiles [Mermaid](https://mermaid.js.org/) diagram source into
deterministic 2D vector scenes (`SVG`, `CL2D`, and `AE2D`) in pure Rust with
zero browser dependencies, zero network access, logical hit-target bounds, and
streaming tolerance for token-by-token model output.

Mermaid-compatible; not affiliated with the Mermaid project.

## Supported diagram families

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Family | Header | Supported constructs |
| :--- | :--- | :--- |
| Flowchart | `flowchart` / `graph` (`TD`, `TB`, `BT`, `LR`, `RL`) | 12 node shapes, solid/dotted/thick edges, edge labels, nested `subgraph`, `direction`, `classDef` / `class` / `style`, `click` callbacks & tooltips |
| Sequence | `sequenceDiagram` | `participant` / `actor`, 10 arrow forms, `activate` / `deactivate` (`+` / `-`), `Note left of` / `right of` / `over`, `loop` / `alt` / `opt` / `par` / `critical` / `break` / `rect`, `autonumber` |
| State | `stateDiagram` / `stateDiagram-v2` | `[*]` start/end, transitions with labels, composite states, `<<choice>>`, `<<fork>>` / `<<join>>`, notes |
| Class | `classDiagram` | Attribute & method compartments, visibility markers (`+`, `-`, `#`, `~`), stereotypes, inheritance / composition / aggregation / association / dependency arrows |
| Entity-Relationship | `erDiagram` | Entities with typed attribute tables (`PK`, `FK`, `UK`), crow's-foot cardinalities (`\|\|--o{`, `}o--o{`, ...) |
| Pie | `pie` | Optional `showData`, `title`, quoted slice labels with numeric values |
| XY Chart | `xychart-beta` (`vertical` / `horizontal`) | `title`, categorical or numeric `x-axis`, `y-axis`, `bar [...]`, `line [...]` |
<!-- mdformat on -->

Unsupported diagram headers (`gantt`, `mindmap`, `timeline`, ...) emit warning
`ML301` without drawing partial output so hosts can display raw source text.

## CLI & MCP server

````bash
# Validate syntax and quotas with structured JSON diagnostics
npx mermaid-live validate architecture.mmd --json

# Render deterministic SVG, PNG, or terminal ASCII
npx mermaid-live render architecture.mmd -o architecture.svg
npx mermaid-live render architecture.mmd -o architecture.png --theme dark --scale 2
npx mermaid-live render architecture.mmd --format ascii

# Extract and render every ```mermaid block in a Markdown document
npx mermaid-live render README.md -o diagrams/

# Generate a self-contained #code=... playground URL and terminal QR code
npx mermaid-live link architecture.mmd --qr

# Run the MCP stdio server (mermaid_live_validate, mermaid_live_render,
# mermaid_live_convert, mermaid_live_link, mermaid_live_repair)
npx mermaid-live mcp
````

## Standalone web (`<mermaid-live>`)

```html
<script type="module" src="node_modules/mermaid-live/src/element.js"></script>

<mermaid-live theme="auto" pan-zoom editable>
  <script type="text/mermaid">
    flowchart LR
      Client([Web & Mobile]) -->|gRPC| Gateway[API Gateway]
      Gateway --> Store[(Primary Store)]
  </script>
</mermaid-live>

<script type="module">
  const el = document.querySelector('mermaid-live');
  el.addEventListener('node-click', (e) => {
    console.log('Clicked:', e.detail.id, e.detail.kind, e.detail.label);
  });
</script>
```

For Node, workers, or SSR, import the headless API:

```js
import {render, validate} from 'mermaid-live';

const {svg, report} = await render('flowchart TD\n  A --> B', {theme: 'auto'});
```

## Standalone Android (Jetpack Compose) & iOS (SwiftUI)

### Jetpack Compose

```kotlin
import com.google.chartlive.compose.MermaidLive
import com.google.chartlive.compose.MermaidTheme

@Composable
fun ArchitectureDiagram(code: String, onSelect: (String) -> Unit) {
  MermaidLive(
    code = code,
    theme = MermaidTheme.AUTO,
    streaming = true,
    panZoom = true,
    onNodeClick = { hit -> onSelect(hit.id) },
  )
}
```

### SwiftUI

```swift
import MermaidLive
import SwiftUI

struct ArchitectureDiagram: View {
  let code: String
  var onSelect: (String) -> Void

  var body: some View {
    MermaidLive(code: code, theme: .auto, streaming: true, panZoom: true) { hit in
      onSelect(hit.id)
    }
  }
}
```

## Using in Aether (`@aether/mermaid-live`)

Aether apps opt into the `@aether/mermaid-live` wrapper package in
`aether_app_config.json`:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/mermaid-live": {
      "version": "^1.0"
    }
  }
}
```

### Multi-dialect authoring in Aether

**Compose (`.kt`)**

```kotlin
MermaidLive(
  code = "flowchart LR\n  Client --> API\n  API --> Database",
  showSource = true,
  onNodeClick = { e -> selected = e.label },
  onEdgeClick = { e -> selected = "${e.from} → ${e.to}" }, // optional: edges are clickable only with it
)
```

**SwiftUI (`.swift`)**

```swift
MermaidLive(
  code: "flowchart LR\n  Client --> API\n  API --> Database",
  showSource: true,
  onNodeTap: { e in selected = e.label },
  onEdgeTap: { e in selected = e.from }  // optional: edges are tappable only with it
)
```

**JSX (`.tsx`)**

```tsx
import {MermaidLive} from '@aether/mermaid-live';

export default function ArchitectureScreen() {
  const [selected, setSelected] = useState('None');
  return (
    <VStack style={{gap: 12}}>
      <MermaidLive
        code={`flowchart LR
  Client --> API
  API --> Database`}
        showSource
        onNodeClick={(e) => setSelected(e.label)}
        onEdgeClick={(e) => setSelected(`${e.from} → ${e.to}`)}
      />
      <Text>Selected: {selected}</Text>
    </VStack>
  );
}
```

**Flutter (`.dart`)**

```dart
import 'package:aether_flutter/mermaid_live.dart';

MermaidLive(
  code: 'flowchart LR\n  Client --> API\n  API --> Database',
  showSource: true,
  onNodeTap: (e) => setState(() => selected = e.label),
  onEdgeTap: (e) => setState(() => selected = e.from), // optional
)
```

Each language uses its own word for the interaction: `onNodeClick` /
`onEdgeClick` in Compose and JSX, `onNodeTap` / `onEdgeTap` in SwiftUI and
Flutter. Edges (flowchart edges, state transitions, class / ER relationships)
are targets only when the edge handler is set; nodes win where they overlap, and
edges win over subgraphs. An edge's id is the one the author gave it
(`A e1@--> B`), else `edge-N`, its `linkStyle` index.

### Compilation tiers in Aether

Static `code` and checked-in `src` `.mmd` files lower ahead of time to
`NodeType::Svg` + `SvgHitRegion` overlays (`0` client bytes) through the
package's own AOT crate, declared by the `aot` block of its manifest. The
manifest's `aot.client_runtime` is `"auto"`: client assets (`mermaid_live.wasm`,
JNI, C FFI) stage only when a route uses dynamic `code`, `editable`, `panZoom`,
or `streaming`.

### Props & events (`@aether/mermaid-live`)

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Prop / Event | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `code` | `string` | — | Inline Mermaid source (reactive; mutually exclusive with `src`). |
| `src` | `string` | — | Build-time path to a `.mmd` file inside `src/` (mutually exclusive with `code`). |
| `theme` | `'auto' \| 'light' \| 'dark' \| 'css-vars'` | `'auto'` | Palette mode. |
| `editable` | `boolean` | `false` | Shows a live source editor with inline diagnostics. |
| `streaming` | `boolean` | `false` | Tolerates incomplete trailing lines and unclosed blocks while tokens stream in. |
| `panZoom` | `boolean` | `false` | Enables pinch/wheel zoom and drag panning on the client. |
| `showSource` | `boolean` | `false` | Adds a `Diagram` / `Source` tab switcher. |
| `rtl` | `boolean` | `false` | Mirrors horizontal flow (`LR` ↔ `RL`) for right-to-left layouts. |
| `fallback` | `Node` / `Widget` | — | Per-instance fallback rendered when the client package is unavailable. |
| `onNodeClick` (SwiftUI, Flutter: `onNodeTap`) | `{id, kind, label, callback, tooltip}` | — | Fired when an interactive node, subgraph, participant, state, class, entity, slice, or bar is activated. |
| `onEdgeClick` (SwiftUI, Flutter: `onEdgeTap`) | `{id, kind, label, from, to}` | — | Makes edges, transitions and relationships interactive, and fires when one is activated (`kind: "edge"`). |
| `onRender` | `{width, height}` | — | Fired when client compilation produces a valid diagram. |
| `onError` | `{code, line, message, suggestedFix}` | — | Fired when client compilation reports an error diagnostic. |
<!-- mdformat on -->
