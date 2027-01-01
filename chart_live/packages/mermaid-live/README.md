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

# mermaid-live

Mermaid diagrams drawn by one small Rust compiler built to WebAssembly: a
`<mermaid-live>` element and a headless `render` / `validate` API. No
`mermaid.js`, no network, no scripts in the output. Mermaid-compatible; not
affiliated with the Mermaid project.

## The element

```html
<!-- npm install mermaid-live; in a bundler (Vite/esbuild/Rollup) import 'mermaid-live/element' -->
<script type="module">
  import 'mermaid-live/element';
</script>

<mermaid-live theme="auto" pan-zoom>
  <script type="text/mermaid">
    flowchart LR
      A([Client]) -->|gRPC| B[(DB)]
  </script>
</mermaid-live>
```

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Attribute | Meaning |
| :--- | :--- |
| `code` | Mermaid source (or the `code` property, or an inner `<script type="text/mermaid">`) |
| `theme` | `auto` (default: follows `prefers-color-scheme` and `--mermaid-*` CSS variables), `light`, `dark` |
| `streaming` | The source is a prefix still arriving: complete statements draw, the tail is held back |
| `pan-zoom` | Wheel zooms, drag pans, `0` resets |
| `editable` | Shows a source editor with inline diagnostics |
| `label` | Accessible name (default: "flowchart diagram, 3 nodes, 2 edges") |
| `edge-hits` | Edges, transitions and relationships are targets too (`edge-click`, `edge-hover`); nodes win where they overlap |
<!-- mdformat on -->

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Event | `detail` |
| :--- | :--- |
| `render` | `{kind, width, height, nodeCount, edgeCount, report}` after new source draws |
| `error` | `{diagnostics, report}` when new source draws nothing or has errors |
| `node-click` | The hit target: `{kind, id, label, x, y, width, height, callback, tooltip}`, plus `polygon` (and `strokeSlop`) for non-rectangular targets |
| `node-hover` | The hit target under the pointer, or `null` |
| `edge-click` | With `edge-hits`: the edge (`kind: "edge"`, `id` from `A e1@--> B` or `edge-N`, `label`, `from`, `to`, `polygon`, `strokeSlop`) |
| `edge-hover` | With `edge-hits`: the edge under the pointer, or `null` |
<!-- mdformat on -->

The last drawn diagram stays on screen until new source draws (atomic swap), so
streaming and editing never flash an error. Non-fatal warnings (such as `ML103`,
`ML104`, and `ML105`) are delivered on `render` inside
`event.detail.report.diagnostics` rather than triggering `error`; each
`Diagnostic` has `{code, severity, line, column, message, suggestedFix}` (where
`line` and `column` are 1-based, or `0` for whole-diagram/whole-line findings).
Arrow keys move between nodes and
Enter clicks one. Restyle any color from the page:
`mermaid-live { --mermaid-node-bg: #fef7e0; }`.

Pages that enforce Trusted Types should allow the policy name `mermaid-live`.
The compiler needs `'wasm-unsafe-eval'` in `script-src`.

## Headless

```js
import {render, validate, renderScene, hitTest} from 'mermaid-live';

const {svg, report} = await render(code, {theme: 'dark'});
const {diagnostics, nodeCount} = await validate(code, {streaming: true});
const {cl2d} = await renderScene(code); // the binary scene native canvases draw
const target = hitTest(report.hits, x, y); // follows pie slice and diamond outlines
```

Works in browsers, workers and Node 18+. `setWasmSource(urlOrBytes)` loads the
compiler from somewhere other than `mermaid_live.wasm` next to the module.

## Size

`mermaid_live.wasm` is about 163 KB gzipped (`wasm-opt -Oz`); the element and
API are under 12 KB. `npm test` fails if the compiler grows past its budget.

## Development

```bash
npm install
npm run build   # cargo build --target wasm32-unknown-unknown --profile wasm, then wasm-opt if present
npm test        # the API against the real compiler, a DOM spec (happy-dom), size budgets
```
