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

# `@aether/mermaid-live`

Mermaid-compatible diagrams across Android, iOS, Web, and Flutter through the
standalone Mermaid-Live engine. This package is the Aether wrapper: the manifest
([`aether_native_view.json`](aether_native_view.json)), TSX fallback, Android
and iOS views (`AE2D` -> `Ae2dCanvasPlayer`), and the sandboxed WebAssembly
frame (`web/`). The engine and full documentation live in the Mermaid-Live
project (`https://github.com/google/chart-live`).

> Mermaid-compatible; not affiliated with the Mermaid project.

## Use

```json
{
  "native_views": {
    "@aether/mermaid-live": {
      "version": "^1.0"
    }
  }
}
```

The package compiles static diagrams ahead of time through its own AOT crate
([`aot/`](aot/lib.rs)), declared by the manifest's `aot` block. Its
`client_runtime` is `"auto"`: client assets stage only when some `<MermaidLive>`
needs them (dynamic `code`, `editable`, `panZoom`, or `streaming`).

## Where the engine comes from

The engine is published from https://github.com/google/chart-live:

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Build | Android | iOS / macOS | Web |
| :--- | :--- | :--- | :--- |
| Bazel | `MERMAID_LIVE_JNI_SHARED` | `MERMAID_LIVE_IOS_C`, `MERMAID_LIVE_IOS_C_MODULE` | `MERMAID_LIVE_WASM` |
| Gradle / Xcode / npm | JitPack `com.github.google.chart-live:mermaid-live-android` | SwiftPM `github.com/google/chart-live` (`MermaidLiveC`) | npm `mermaid-live` (`mermaid_live.wasm`) |
<!-- mdformat on -->

The Bazel labels live in [`engine.bzl`](engine.bzl), the only file in this
package that names the engine's repository, and `aether_app_dist` stages the
WebAssembly binary via `mermaid_live_web_vendor`.

## Using a local engine checkout

<!-- mdformat off(reason: keep GFM single-line pipe tables) -->
| Platform | Override |
| :--- | :--- |
| iOS | `MERMAID_LIVE_IOS_DIR`: path to a local `chart-live` checkout (`Package.swift`), used instead of the GitHub SwiftPM package |
| Web | `build_app.py --native-view-vendor <file.json>` or `$AETHER_NATIVE_VIEW_VENDOR` |
<!-- mdformat on -->
