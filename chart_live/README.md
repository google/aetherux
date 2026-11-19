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

# Mermaid-Live

Mermaid-Live renders [Mermaid](https://mermaid.js.org/) diagrams natively, with
no browser engine, no JavaScript and no network. One small Rust compiler parses
and lays a diagram out; the result is a 2D scene that any canvas can draw: SVG
on the web, Compose and SwiftUI canvases on Android and iOS, Aether's display
list in Aether apps.

Mermaid-compatible; not affiliated with the Mermaid project.

```text
Mermaid source ──▶ mermaid-live-compiler ──▶ ChartScene ──┬─▶ SVG
                   (parse, check, lay out)   + hit index  ├─▶ CL2D (Compose / SwiftUI canvas)
                                             + diagnostics└─▶ AE2D (Aether native views)
```

## What it draws

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Family | Header | Highlights |
| :--- | :--- | :--- |
| Flowchart | `flowchart` / `graph` | 12 node shapes, every edge style, `subgraph`, `classDef` / `style`, `click` |
| Sequence | `sequenceDiagram` | Participants and actors, 10 arrow types, activations, notes, `loop` / `alt` / `par` / `critical` / `break` / `rect` |
| State | `stateDiagram-v2` | `[*]`, composite states, `<<choice>>`, `<<fork>>` / `<<join>>` |
| Class | `classDiagram` | Compartments, stereotypes, every UML relationship |
| ER | `erDiagram` | Attribute tables, crow's-foot cardinality |
| Pie | `pie` | `title`, `showData` |
| XY chart | `xychart-beta` | Bars and lines, horizontal or vertical |
<!-- mdformat on -->

Other Mermaid types (`gantt`, `mindmap`, `timeline`, ...) report `ML301` and are
not drawn; hosts show the source instead.

## Crates

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Crate | What it is |
| :--- | :--- |
| [`mermaid-live`](crates/mermaid-live) | The API: `render(code, options)` → scene, report, SVG, CL2D, AE2D, JSON |
| [`mermaid-live-compiler`](crates/mermaid-compiler) | The compiler: parse, check, lay out into any `SvgSink`; pure `std`, no dependencies, `forbid(unsafe_code)` |
| [`chart-live-scene`](crates/chart-scene) | `ChartScene` and its SVG, `CL2D` and `AE2D` writers; no dependencies |
| [`mermaid-live-ffi`](crates/mermaid-ffi) | C ABI ([`mermaid_live.h`](crates/mermaid-ffi/include/mermaid_live.h)), the same exports for `wasm32`, and JNI (feature `jni`) |
<!-- mdformat on -->

## Quickstart (Rust)

```rust
use mermaid_live::{render, Options, Theme};

let out = render(
    "flowchart LR\n  A[Client] -->|gRPC| B{Auth}\n  B --> C[(DB)]\n",
    &Options { theme: Theme::Dark, ..Options::default() },
);
assert!(out.report.drawn);
let svg: String = out.svg(); // standalone <svg>
let canvas: Vec<u8> = out.cl2d(); // for the Compose / SwiftUI canvas
let tapped = out.scene.hit_test(60.0, 40.0); // which node is at (60, 40)?
println!("{}", out.report_json()); // diagnostics and hit targets
```

## Quickstart (C, Swift, Kotlin/Native)

```c
#include "mermaid_live.h"

MermaidLiveResult *r = mermaid_live_render(code, len, MERMAID_LIVE_THEME_CSS_VARS);
size_t n = 0;
const uint8_t *cl2d = mermaid_live_result_data(r, MERMAID_LIVE_OUTPUT_CL2D, &n);
/* draw cl2d ... */
mermaid_live_result_free(r);
```

Build the libraries with Cargo alone:
`cargo build --release -p mermaid-live-ffi` (add `--features jni` for Android,
`--target wasm32-unknown-unknown --profile wasm` for the web).

## Quickstart (web)

```html
<!-- npm install mermaid-live; any bundler or CDN that serves the package works -->
<script type="module" src="node_modules/mermaid-live/src/element.js"></script>

<mermaid-live theme="auto" pan-zoom>
  <script type="text/mermaid">
    flowchart LR
      A([Client]) -->|gRPC| B[(DB)]
  </script>
</mermaid-live>

<script type="module">
  document.querySelector('mermaid-live')
      .addEventListener('node-click', (e) => console.log(e.detail.id));
</script>
```

Headless, in Node or a worker: `import {render, validate} from 'mermaid-live'`.
See [`packages/mermaid-live`](packages/mermaid-live), the
[gallery](examples/web/gallery.html) and the
[playground](examples/web/playground.html), which opens `mermaid-live link`
share links.

## Quickstart (Android, Compose)

```kotlin
var code by remember { mutableStateOf("flowchart LR\n  A --> B\n") }
MermaidLive(
  code = code,
  theme = MermaidTheme.AUTO,
  panZoom = true,
  onNodeClick = { hit -> showDetails(hit.id) },
  onError = { diagnostics -> /* show, or send back to the model */ },
)
```

`MermaidRenderer.render(code)` gives the scene and report without a view, and
`MermaidAIEditor(provider)` edits a diagram with any model you pass in (one
repair attempt with the diagnostics; it swaps only if the reply compiles). Build
the AAR with [`scripts/build_android_aar.sh`](scripts/build_android_aar.sh).

## Quickstart (iOS, SwiftUI)

```swift
MermaidLive(code: code, theme: .auto, panZoom: true) { hit in
  showDetails(hit.id)
}
.onMermaidError { diagnostics in /* show, or send back to the model */ }
```

Build the XCFramework with
[`scripts/build_ios_xcframework.sh`](scripts/build_ios_xcframework.sh). Both
mobile libraries draw natively (Compose `Canvas`, SwiftUI `Canvas`): no WebView,
no network, compiled off the main thread. Sample "describe a diagram" screens
are in [`mobile/examples`](mobile/examples).

## Checked compilation

`render` and `validate` check a diagram before laying it out, so a host can
accept diagrams from users or models safely.

**Limits.** Input over any limit is refused with an `ML2xx` error and nothing is
drawn, never a partial diagram: 64 KiB of source, 2,000 statements, 500 nodes
(participants, states, classes, entities, slices or points), 1,000 edges
(messages or relationships), 64 levels of nesting. `Options::limits` changes
them.

**Streaming.** With `Options::streaming`, the source is a prefix of a diagram
still arriving (token by token from a model): its unfinished last line is held
back and open blocks are closed, so every prefix draws without errors (`ML106`).

**Hit index.** Every node, subgraph, participant, message, state, class, entity,
slice, bar and point has a hit target: its kind, the id the author wrote
(`Client` in `Client --> API`), a label, its bounds and any `click` callback or
tooltip. Messages are `message-1`, `message-2`, ...; slices use their label;
bars and points are `{series}:{category}`. `click ... href` links are dropped
(`ML302`): diagrams never navigate. Non-rectangular targets (pie slices,
diamonds, hexagons, trapezoids, circles) also have an exact outline (`polygon`,
or an open polyline with `stroke_slop`), so a tap in a box corner outside the
shape, or in a neighboring slice's box, picks the right target (or none); every
host applies the same rules (`chart-scene/src/hit.rs`).

**Diagnostics.** Each finding has a stable code, a severity, a 1-based line and
column, a message and, where obvious, a suggested fix:

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Code | Severity | Meaning |
| :--- | :--- | :--- |
| `ML101` | error | The diagram is empty |
| `ML102` | error | Unknown diagram type (with a "did you mean" fix) |
| `ML103` | warning | A statement could not be read; it is drawn as text |
| `ML104` | warning | Unbalanced brackets or quotes |
| `ML105` | warning | A block (`subgraph`, `loop`, `state X {`, ...) is never closed |
| `ML106` | info | Streaming: the unfinished tail was held back or closed |
| `ML201`–`ML205` | error | Over a limit: source size, nodes, edges, nesting, statements |
| `ML301` | warning | A Mermaid type this compiler does not draw |
| `ML302` | warning | A `click ... href` link was dropped |
| `ML401` | info | The diagram is very wide |
| `ML402` | warning | Two nodes overlap |
<!-- mdformat on -->

## Outputs

-   **SVG**: byte-for-byte what the compiler's own SVG writer produces,
    whichever path drew it.
-   **`CL2D`**: a compact binary scene for canvases: resolved ARGB colors (with
    their `var(--token)` names kept for re-theming), absolute path segments
    (arcs already cubics), text runs and the hit index. Format:
    [`crates/chart-scene/src/cl2d.rs`](crates/chart-scene/src/cl2d.rs).
-   **`AE2D`**: Aether's 2D display list, which Aether's Android and iOS clients
    draw.
-   **JSON report**: kind, size, counts, diagnostics and hit targets.

## Themes

`Theme::Light`, `Theme::Dark`, and `Theme::CssVars`, which writes light colors
as `var(--mermaid-*, <light>)` so a stylesheet, or a canvas reading `CL2D`
tokens, can follow the system's dark mode.

## Security

No scripts run, nothing is fetched, links are dropped, input is bounded by the
limits above, and the output is inert geometry. Every FFI entry point catches
panics. See [`SECURITY.md`](SECURITY.md).

## Status

The compiler, scene, FFI, `<mermaid-live>` element and headless API, and the
Compose and SwiftUI `MermaidLive` views are here. The `mermaid-live` CLI and MCP
server, and the Aether `<MermaidLive>` native view, build on the same core.

## Development

```bash
cargo test --all-features
cargo clippy --all-targets --all-features
(cd packages/mermaid-live && npm install && npm test)   # builds the Wasm first
node evals/score.mjs evals/reference.jsonl              # the model eval scorer
```

See [`docs/mermaid-live.md`](docs/mermaid-live.md) for the full authoring and
platform integration guide (CLI, MCP, Web, Compose, SwiftUI, and Aether),
[`AGENTS.md`](AGENTS.md) for the invariants contributors (and coding agents)
keep, and [`CONTRIBUTING.md`](CONTRIBUTING.md).
