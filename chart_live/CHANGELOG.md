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

# Changelog

## Unreleased

*   D3-Live native kernels: `simulation.tick(n)` runs in a bit-exact Rust port
    of `d3-force` / `d3-quadtree` (identical positions, velocities, `alpha` and
    random state; golden-tested against real D3), alongside the contours and
    Delaunay kernels, all bound as globals (`__d3_live_force__`, ...) by the
    standalone engine or loaded from the new Boa-free C ABI v1 kernel table
    (`crates/d3-kernels`, `include/d3_live_kernels.h`). `nativeKernels()`
    reports what is bound. D3's sources are no longer vendored: the npm build
    resolves the pinned D3 packages as `devDependencies`.
*   D3-Live interaction: links become `edge` hit targets with `from` / `to`
    (bound `{source, target}`, `data-from` / `data-to`, `data-pick-kind`);
    `<d3-live>` adds selection (`selectable`, `multi-select`, `selected-marks`,
    `setSelection`, `d3-select`), outline-following focus and selection rings,
    keyboard navigation, `edge-hits` with `d3-edge-click` / `d3-edge-hover`,
    hover, zoom, 1D/2D brush and drag events, `pan-zoom`, `editable`,
    `streaming`, and `theme="auto"` / `css-vars` (`--chart-*` tokens; scripts
    get `theme.text`, `theme.accent`, `theme.palette`, ...). Compose and SwiftUI
    `D3Live` / `MermaidLive` add `selectedIds` / `selection` and selection
    rings; `D3Live` adds `onEdgeClick` / `onEdgeTap`. Finished transitions no
    longer keep hosts animating.
*   D3-Live fixes found by the eval suite: scripts whose functions declare a
    `let` / `const` captured by an inner closure no longer crash the Boa VM
    (author scripts now compile through global eval after a `Function` syntax
    check), and `mouseover` / `mouseout` / `mouseenter` / `mouseleave` handlers
    fire when the pointer enters or leaves a mark (hosts only send moves).
*   Layout and accessibility lint shared by both engines (`DL401`-`DL407`,
    `DL601`-`DL603`) in `validate`; CSS named colors in `CL2D` / `AE2D`.
*   `d3-live` CLI and MCP: `--state`, `sim` / `d3_sim`, `repair` / `d3_repair`,
    `link` / `d3_link`, `render --reference` comparison sheets, `select`,
    `edit`, `from-image`. New `chart-live` CLI and MCP server for both engines,
    `npx chart-live`, and the `d3-live-authoring` skill.
*   `chart-live-ai` and `d3-live/ai`: bring-your-own-model selection-aware
    editing with repair, constraints and undo; talk-to-select; chart from image
    with visual refinement; Gemini Live / Realtime voice setup. Kotlin and
    Swift `D3AIEditor` over `d3_live_ai_call`.

*   Clickable edges, opt-in: flowchart edges (with Mermaid 11 edge ids,
    `A e1@--> B`), state transitions and class / ER relationships become `edge`
    hit targets with `from` / `to` and a polyline outline
    (`CompileOptions::edge_hits`, `MERMAID_LIVE_EDGE_HITS`, `edgeHits`, the
    `edge-hits` attribute with `edge-click` / `edge-hover`, Compose
    `onEdgeClick`, SwiftUI `.onEdgeTap`). Nodes beat edges beat subgraphs.
    `CL2D` is version 3 (decoders still read 1 and 2). SwiftUI's
    `MermaidLive(onNodeClick:)` is now `onNodeTap:`.
*   Hit targets carry an optional exact outline (`polygon`, or an open polyline
    with `stroke_slop`): pie slices, diamonds, hexagons, asymmetric shapes,
    trapezoids and circles. `CL2D` is version 2 (decoders still read version 1);
    the JSON report adds `polygon` / `strokeSlop` only for those targets;
    `hitTest` (Rust, Kotlin, Swift and npm) follows outlines.
*   `mermaid-live-compiler`: the Mermaid compiler (7 families), with checked
    compilation: `compile` / `validate` / `check_limits`, `Limits`, streaming
    prefixes, hit targets with `click` metadata, and `ML` diagnostics with
    lines, columns and suggested fixes.
*   `chart-live-scene`: `ChartScene` with a hit index, and its SVG, `CL2D` and
    `AE2D` writers.
*   `mermaid-live`: `render` / `validate` and the JSON report.
*   `mermaid-live-ffi`: C ABI (`include/mermaid_live.h`), `wasm32` exports and
    JNI (feature `jni`).
*   `mermaid-live` (npm): the `<mermaid-live>` element (themes, streaming, pan
    and zoom, editor, `node-click`, keyboard navigation, atomic swap) and the
    headless `render` / `validate` / `renderScene` / `hitTest` API over the Wasm
    compiler, with TypeScript types and a size budget.
*   Android: `MermaidLive` and `ChartSceneCanvas` (Compose), `MermaidRenderer`,
    the CL2D decoder and `MermaidAIEditor`; iOS: the same in SwiftUI.
*   The web gallery and playground, Compose and SwiftUI samples, the model eval
    set, and AAR, XCFramework and npm release scripts.
*   The Wasm build aborts on panic and is stripped (165 KB gzipped, from 193
    KB).
