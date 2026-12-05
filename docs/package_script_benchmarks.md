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

# Package script benchmarks

These numbers measure what it costs to run a native-view package's JavaScript
(today, the Three-Live compiler bundle) inside Aether's Boa, rather than in a
second engine the package ships itself. They set the defaults for package script
modules (`core/src/script_modules.rs`).

## How to run

Workstation:

```shell
bazel run -c opt //native_views/three-live/bench:script_bench -- 5
```

Device (Android 14 on Pixel 8a, Tensor G3):

```shell
./gradlew :benchmarks:connectedReleaseAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.class=com.google.aetherux.bench.PackageScriptBenchmarkTest
```

The device report is emitted under the `SCRIPTBENCH` instrumentation status key.
The benchmark targeted a Pixel 8a (Tensor G3, same SoC as Pixel 8).

The benchmark threads do not get the ADPF performance hint the Aether script
thread gets, so device numbers are an upper bound.

## Workloads

| Workload                | What it does                                       |
| :---------------------- | :------------------------------------------------- |
| `bundle_load_cold`      | New context, evaluate the 684 KB Three-Live author |
:                         : bundle.                                            :
| `context_new`           | New Boa context only.                              |
| `primitives_100`        | 100 meshes over 5 primitive geometries, compiled   |
:                         : to GLB.                                            :
| `csg_8`                 | 8 `THREE.CSG.subtract` operations.                 |
| `procedural_textures_4` | 4 `THREE.ProceduralTexture` materials.             |
| `selection_attr_5000`   | A D3-style loop setting 5 attributes on 5000       |
:                         : objects.                                           :

"Hosted" runs the scene through the bundle's JS-only path (no native kernels)
under Three-Live's published limits (250k loops, 256 recursion, 262144 stack
slots). "Native" is Three-Live's own Rust transcoder.

## Results (p50)

Workload                | Workstation | Pixel 8a   | Pixel 8a, native Three-Live
:---------------------- | ----------: | ---------: | --------------------------:
`context_new`           | 0.24 ms     | 3.1 ms     | –
`bundle_load_cold`      | 484 ms      | 1169 ms    | –
`selection_attr_5000`   | 45 ms       | 196 ms     | –
`primitives_100`        | 938 ms      | 4155 ms    | over its 1000 ms ceiling
`csg_8`                 | 595 ms      | 2819 ms    | 242 ms
`procedural_textures_4` | loop limit  | loop limit | 275 ms

Workstation native Three-Live: `primitives_100` 299 ms, `csg_8` 47 ms,
`procedural_textures_4` 120 ms.

Hosted and native GLB output differ in size (`primitives_100`: 1,029,132 vs
1,248,836 bytes; `csg_8`: 162,064 vs 173,808), so they are not interchangeable
byte-for-byte; parity is Three-Live's to define.

## Native stack

Peak native stack, measured by painting a 15 MiB region of a 16 MiB thread:

Workload                 | Workstation | Pixel 8a
:----------------------- | ----------: | -------:
Bundle load and compiles | 232 KB      | 266 KB
`selection_attr_5000`    | 139 KB      | 155 KB

Boa's VM keeps frames on the heap, so native stack is dominated by the parser.
The existing 4 MiB script thread is more than enough for Boa itself; the package
worker uses 8 MiB only because Three-Live's `engine-requirements.json` asks for
it (`threading.minNativeStackBytes`).

## Static SVG and AE2D caching

Static SVG is not re-encoded every frame on either native platform:

-   Android: `AnimatedSvgCanvas` (`client/android/compose/sdk/.../Canvas2D.kt`)
    evaluates the display list inside the Compose `Canvas` draw lambda, which
    reruns only on a frame tick, a version change or a size change. The
    RenderNode keeps the recording in between. Any invalidation re-encodes the
    whole list. SVG that needs no AE2D draws as `ClientSvgElement` directly.
-   iOS: `Canvas2D.swift` draws in a SwiftUI `Canvas` keyed on the invalidation
    tick and size; `TimelineView` wraps it only when animated.

So retained scenes are cheap at rest; the cost is full re-encoding on change,
which chunked AE2D (P2) addresses.

## What this decides

-   **Kernels are required, not an optimization.** Procedural textures don't
    finish under Three-Live's loop limit without them (Three-Live's own embedder
    test raises the limit 20x when kernels are absent), and hosted CSG is 12x
    slower than native on device.
-   **Realms stay warm.** A cold bundle load is 1.2 s on a Pixel 8a, so a
    package realm is loaded once and reused across calls. Loading is budgeted
    separately from calls (5 s default load ceiling, 15 s cap).
-   **Per-module limits.** Aether's per-event limits (50 ms) can't host a
    compiler; package modules carry their own limits, capped by the core.
-   **A bulk attribute kernel is worth it.** 5000 D3-style attribute updates
    take 196 ms on device in pure JS.
-   **Native Three-Live's own transcode ceiling is tight on device.**
    `primitives_100` exceeded its 1000 ms ceiling on the Pixel 8a. That's a
    Three-Live tuning question, noted here because Aether inherits the ceiling.
