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

# `@aether/three-live`

Interactive 3D and spatial scenes (glTF, ThreeLive scripts, AR, XR) through the
ThreeLive engine. This package is the Aether wrapper: the TSX fallback, the
Android and iOS views, the hosted `ThreeCompilerBackend` running inside Aether's
single Boa runtime, and the web template. The engine is a separate project.

## Use

```json
"native_views": {"@aether/three-live": "^2.0"}
```

The props are declared in [`aether_native_view.json`](aether_native_view.json)
and typed in [`index.d.ts`](index.d.ts); [`web/web.html`](web/web.html) maps
each to the `<three-live>` attribute it sets (mostly the same name
in kebab case). On the web an optional prop left unset renders no attribute, so
the element keeps its own default; a reactive prop is forwarded live when its
binding changes, and a binding that returns to an engine default (`"auto"`, or
`"none"` for `sectionCap`) drops the attribute. Web-only engine attributes
include `sectionGizmo`, `sectionCap`, `sectionCapColor`, `cameraFitFill`,
`cutaway`, `shadowMaps`, `renderer`, `autoRotateDelay` and `rotationPerSecond`.
`capabilities` and `allow-client-scripts` are set by the view from the route's
capability grant, never from a prop.
`native_views/tests/three_live_bridge_attrs_test.py` keeps the manifest, the
template and the bridge in agreement.

## Where the engine comes from

The engine is published from https://github.com/google/three-live. On Android
and Apple platforms, `@aether/three-live` depends on Three-Live's Boa-free
`runtime`, renderer (`filament` / RealityKit), and C-ABI `kernels` libraries,
evaluating `three-live-compiler-bundle.min.js` inside an isolated package realm
in Aether's own Boa runtime so an Aether app carries only one copy of Boa:

| Build  | Android                                  | iOS / macOS                    | Web                                          |
| :----- | :--------------------------------------- | :----------------------------- | :------------------------------------------- |
| Bazel  | `THREE_LIVE_ANDROID_RUNTIME`,            | `THREE_LIVE_IOS_RUNTIME`,      | `THREE_LIVE_WEB`, `THREE_LIVE_WEB_PLUGINS`,  |
:        : `THREE_LIVE_ANDROID_KERNELS`,            : `THREE_LIVE_IOS_KERNELS`       : `THREE_LIVE_WEB_KITS`                        :
:        : `THREE_LIVE_KERNELS_SHARED`              :                                :                                              :
| Gradle | JitPack                                  | SwiftPM                        | npm `three-live`                             |
: /      : `com.github.google.three-live\:runtime`, : `github.com/google/three-live` :                                              :
: Xcode  : `\:filament`, `\:kernels`                : (`ThreeLiveRuntime`,           :                                              :
: / npm  :                                          : `ThreeLiveKernels`)            :                                              :

Outside Bazel, install the bundles from npm (`npm install three-live` in
the app or project); the build stages
`node_modules/three-live/dist/three-live-full.min.js` (as `three-live-full.js`),
`node_modules/three-live/dist/three-live-compiler-bundle.min.js`, the opt-in
runtime/XR plugin bundles (`three-live-xr.min.js`, `three-live-xr-sensors.min.js`,
`three-live-spatial.min.js`, `three-live-sim.min.js`,
`three-live-splat-webgpu.min.js`, `three-live-walkthrough.min.js`,
`three-live-layers.min.js`, `three-live-lighting.min.js`,
`three-live-meshopt.min.js`, `three-live-mirrors.min.js`, `three-live-procedural.min.js`,
`three-live-edits.min.js`, `three-live-ai.min.js`), and the domain kit bundles
for the web `kits` prop and hosted compiler
(`node_modules/three-live/dist/three-live-kit-*.min.js`,
`three-live-kits.min.js`). Android
resolves the `runtime`, `filament`, and `kernels` AARs from JitPack and Xcode
the `ThreeLiveRuntime` and `ThreeLiveKernels` SwiftPM products.

The Bazel labels are in [`engine.bzl`](engine.bzl), the only file that names the
engine's repository, and `aether_app_dist` stages the bundles by default
(`native_view_vendor`). Aether's core never links the engine: the package brings
it (native_views/README.md §8.1).

## Using a local engine checkout

| Platform              | Override                                             |
| :-------------------- | :--------------------------------------------------- |
| Android               | `THREE_LIVE_ANDROID_DIR` (or Gradle                  |
:                       : `-PthreeLiveAndroidDir`, `scaffolder.py              :
:                       : --three-live-android-dir`)\: the checkout's          :
:                       : `mobile/` directory, substituted for the JitPack     :
:                       : `runtime`, `kernels`, and `filament` artifacts       :
| iOS                   | `THREE_LIVE_IOS_DIR` (`scaffolder.py                 |
:                       : --three-live-ios-dir`)\: the checkout (its           :
:                       : `Package.swift`), used instead of the GitHub package :
| Web / Compiler Bundle | `build_app.py --native-view-vendor <file.json>` or   |
:                       : `THREE_LIVE_COMPILER_BUNDLE`                         :
