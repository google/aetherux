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

-   Ahead-of-time compilation moves into the package (`aot/`), declared by the
    manifest's `aot` block; the app-config `client_compiler` override is removed
    in favor of the manifest's `aot.client_runtime` (`"auto"`).
-   `onEdgeClick` (SwiftUI and Flutter: `onEdgeTap`): flowchart edges, state
    transitions and class / ER relationships become interactive, with `from` /
    `to`; edges are targets only when it is set, and nodes win where they
    overlap. On Tier 1 both handlers share the diagram's one tap action,
    branching on `$event.kind`.
-   SwiftUI and Flutter name the node handler `onNodeTap` (was `onNodeClick`).
-   Pie slices, diamonds and other non-rectangular targets hit-test by their
    exact outline.

## 1.0.0

-   Initial release of `@aether/mermaid-live` (`<MermaidLive>`) on native view
    contract 3.
-   Build-time compilation of static `code` literals and checked-in `src` `.mmd`
    files to `NodeType::Svg` with first-class rectangular `SvgHitRegion`
    overlays (`onNodeClick`), `showSource` tab switcher, `rtl` horizontal flow
    mirroring, and `AE3002` / `AE3003` diagnostics.
-   On-device tier-3 rendering via `AE2D` (`Ae2dCanvasPlayer`) on Android and
    iOS and a zero-network `sandbox="allow-scripts"` WebAssembly frame
    (`mermaid-live-sandbox.html`) on Web, keeping host `script-src 'self'` CSP
    unchanged.
-   `client_compiler` (`"auto"` | `"enabled"` | `"disabled"`) staging control so
    apps with only build-compiled diagrams ship 0 client compiler bytes.
