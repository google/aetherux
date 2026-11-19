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
