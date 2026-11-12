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

# AetherUX

> **AI-First Native UI**

*Disclaimer: This is not an officially supported Google product.*

Aether is an AI-First Native UI framework for Android, iOS, Web and Flutter that
delivers fast, server-driven updates. You can embed Aether as a server-driven UI
surface inside an existing app, or use Aether to build a multiscreen
application.

---

## Core architecture and mental model

*   **AI-first authoring**: Aether uses **TypeScript / JSX** (`--dialect=jsx`)
    as its primary, recommended authoring format—compiled in sub-millisecond
    Rust with zero JVM overhead and maximum LLM token efficiency. **Kotlin
    Compose** (`--dialect=compose`) and **Flutter** (`--dialect=flutter`) are
    also supported as opt-in ecosystem bridges for Android and Flutter teams and
    for migrating existing Compose and Flutter screens.
* **Cross-platform IR**: Screens compile into a lightweight, compact, platform-independent intermediate representation (`.pb`), styled with W3C-standard design tokens.
* **Native rendering**:
    - **Android**: Native Jetpack Compose (`UiViewportCanvas`) with full accessibility.
    - **iOS**: Native SwiftUI (`UiViewportCanvas`) with full accessibility.
    - **Web**: Semantic HTML with a lightweight JS runtime and full accessibility.
    -   **Flutter**: Native Flutter widget tree (`UiViewportCanvas`) with full
        accessibility.
* **Extensibility**: Build custom components purely out of cross-platform Aether primitives, or register fully custom native components (such as a custom card, map, or video player optimized for each platform) via the Native Views protocol (`src/native_views/`) with automatic fallback rendering and version gating.

---

## Supported platforms

* **Android**: Jetpack Compose (Kotlin SDK)
* **iOS**: SwiftUI (Swift SDK)
* **Web**: Semantic HTML with lightweight JS runtime
* **Flutter**: Flutter Material/Cupertino widgets (Dart + Rust FFI SDK)

## Installation

Install the standalone AetherUX CLI and native toolchain:

```bash
# macOS (Apple Silicon) & Linux (x86_64)
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

Or clone the repository from GitHub to build and run from source:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
make setup
```

Initialize a new application (defaults to `--dialect=jsx`; pass
`--dialect=compose` or `--dialect=flutter` to opt into Kotlin Compose or
Flutter):

```bash
aether init my-app
cd my-app
aether dev
```

## Live preview and mobile companion app

When you run `aether dev` (or `bin/aether dev start`), you can preview and
interact with your screens in three ways with live hot reload:

1.  **Aether Studio (`http://localhost:8080/_aether`)**: Multi-platform browser
    workbench with side-by-side previews for Android, iOS, Web, and Flutter, a
    live Monaco code editor, a design token inspector, and a network timeline.
2.  **Instant Phone Preview (QR Code)**: Scan the QR code printed in your
    terminal using the **AetherUX** companion app on Android or iOS. The
    companion app opens your project in an isolated developer session and
    renders real Jetpack Compose and SwiftUI on your phone immediately—without
    needing Android Studio or Xcode installed.
3.  **Native Host App Harnesses**: When you are ready to build your own native
    host app binary or register custom native views, run
    `bin/aether build --platform=android` or `bin/aether build --platform=ios`.

---

## Quick CLI reference

```bash
# 1. Start local development server with live hot reload
bin/aether dev start

# 2. Check daemon and server status
bin/aether dev status

# 3. Build and bundle all application screens, design tokens, and assets
bin/aether build

# 4. Android: Build APK and launch in Android Studio or Emulator
bin/aether build --platform=android
bin/aether run --platform=android

# 5. iOS: Build app package and launch in Simulator
bin/aether build --platform=ios
bin/aether run --platform=ios

# 6. Stop development server
bin/aether dev stop

# 7. Start Model Context Protocol (MCP) stdio server for AI coding agents
bin/aether mcp
```

---

## Documentation index

Explore the interactive documentation portal in Aether Studio (`http://localhost:8080/_aether/docs`) or read the markdown sources under **[`apps/aetherux/src/docs/`](apps/aetherux/src/docs/)**:

* 🚀 **[Quickstart guide](apps/aetherux/src/docs/quickstart.md)** — Installation, prerequisites, and first project build
*   📖 **[Recipes](apps/aetherux/src/docs/recipes.md)** — Copy-pasteable UI
    recipes in JSX, Compose, and Flutter
* 🏛️ **[Architecture and runtime](apps/aetherux/src/docs/architecture.md)** — Rendering pipeline and Protobuf IR
* 🧩 **[Layout primitives](apps/aetherux/src/docs/primitives.md)** — `Box`, `Stack`, `Grid`, `ScrollView`, `LazyColumn`, `Spacer`, `Divider`
* 🧱 **[Standard components](apps/aetherux/src/docs/components.md)** — `Text`, `Button`, `Input`, `Switch`, `Slider`, `ProgressBar`, `Gauge`, and custom components
* 🖼️ **[Images, video, and audio](apps/aetherux/src/docs/media.md)** — Responsive images, video players, and audio playback
* 🎨 **[SVG and Canvas graphics](apps/aetherux/src/docs/graphics.md)** — Vector graphics, 2D canvas drawing, and animations
* 🪟 **[Sandboxed HTML and webviews](apps/aetherux/src/docs/webviews.md)** — Isolated HTML fragments and embedded webviews
* 🎭 **[Theming and design tokens](apps/aetherux/src/docs/theming.md)** — W3C design tokens and cross-platform styling
* ⚡ **[State and reactivity](apps/aetherux/src/docs/state.md)** — Dynamic state, CEL expressions, and companion logic scripts
* 🧭 **[Navigation and routing](apps/aetherux/src/docs/navigation.md)** — Deep linking, stacks, and route transitions
* 📱 **[Native views](apps/aetherux/src/docs/native_views.md)** — Host platform views (`GoogleMap`, `Camera`) with fallback layouts
* 🤖 **[Android integration](apps/aetherux/src/docs/android.md)** — Jetpack Compose harness, AVD setup, and Play Store release
* 🍎 **[iOS integration](apps/aetherux/src/docs/ios.md)** — SwiftUI harness, Xcode setup, and App Store release
* 🌐 **[Web runtime](apps/aetherux/src/docs/web.md)** — Semantic HTML generation, hydration, and plugin system
* 🦋 **[Flutter integration](apps/aetherux/src/docs/flutter.md)** — Flutter widget harness, Dart FFI bridge, and embedding
* 🛠️ **[CLI reference](apps/aetherux/src/docs/cli.md)** — Full command-line manual and build flags

---

## Repository structure

* `bin/` — The unified command-line entrypoint (`bin/aether`).
* `apps/` — Application packages and project blueprints.
  * `aetherux/` — The canonical showcase tutorial application and documentation suite.
  * `templates/` — Starter app templates (`blank`, etc.).
* `client/` — Platform-native viewport renderer SDKs.
    *   `android/` — Jetpack Compose viewport engine (`UiViewportCanvas`,
        [architecture note](client/android/compose/README.md)).
    *   `ios/` — SwiftUI viewport engine (`UiViewportCanvas`,
        [architecture note](client/ios/swiftui/README.md)).
    *   `web/` — Web platform stack:
        *   `runtime/` — Direct-DOM (no-VDOM) web client runtime
            (`aether.js`, [architecture note](client/web/runtime/README.md)).
        *   `ssr/` — Rust UPB Server-Side Rendering and template pre-compilation
            engine (`aether_web_ssr`,
            [architecture note](client/web/ssr/README.md)).
    *   `flutter/` — Flutter viewport engine (`UiViewportCanvas`,
        [architecture note](client/flutter/README.md)).
    *   `core/` — Target-specific FFI shared native libraries (Android JNI, iOS
        C-FFI, Flutter Dart FFI).
*   `core/` -- Native layout parser, state store, and the Boa JavaScript
    runtime, written in Rust ([architecture note](core/README.md)).
* `protocol/` — Protobuf schema definitions and cross-platform layout protocols.
* `server/` — Unified serving engine, developer JIT compiler, file watcher, and Monaco-based Studio workbench.
* `tools/` — Developer tooling (`build_app.py`, `build_platform.py`, `scaffolder.py`, `developer_sync.py`, test runners).
* `compilers/` — Layout compilers:
    *   `jsx/` — Rust/oxc-based JSX/TSX layout compiler
        ([architecture note](compilers/jsx/README.md)).
    *   `kt/` — Kotlin FIR compiler plugin and daemon compiler
        ([architecture note](compilers/kt/README.md)).
    *   `dart/` — Rust Dart/Flutter widget layout compiler
        ([architecture note](compilers/dart/README.md)).
    *   `a2ui/` — Rust A2UI / A2UI Express streaming layout compiler
        ([architecture note](compilers/a2ui/README.md)).
    *   `md/` — Markdown to Aether UI compiler and documentation generator.
    *   `tests/` — Cross-compiler parity and error-path checks.

---

## License

Apache License 2.0. See the [LICENSE](LICENSE) file for details.
