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

*Disclaimer: This isn't an officially supported Google product.*

AetherUX is an AI-First Native UI framework with a compiler, headless
verification engine, and cross-platform rendering runtime for **Android, iOS,
Web, and Flutter**.

It compiles **Compose** (`.kt`), **SwiftUI** (`.swift`), **JSX** (`.tsx`),
**Flutter** (`.dart`), **Markdown** (`.md`), and **A2UI** (`.a2ui` and
`.a2ui.json`) fast—giving existing applications a native surface for
server-driven and live-streamed agent UIs, and giving coding agents a
deterministic visual verification loop.

---

## Two ways to adopt AetherUX

You can adopt AetherUX to add generative UI and server-driven updates to an
existing app, or to develop a new multiplatform app:

### Embed live surfaces in an existing app

Mount an `AetherHost` (or `<aether-host>` custom element) inside any existing
screen, card, or modal sheet on **Android** (Jetpack Compose), **iOS**
(SwiftUI), **Web**, or **Flutter**. Stream live **A2UI** responses from an LLM
or ship over-the-air server-driven promos, onboarding flows, and checkout
widgets—rendered with genuine platform primitives rather than a `WebView` or
Wasm pixel canvas, complete with two-way state synchronization (`StateStore`),
typed host callbacks (`Aether.host`), agent tools (`useTool`), and version-gated
native views.

### Build a greenfield multiplatform app

Author shared screens once in **Compose** (`--dialect=compose`), **SwiftUI**
(`--dialect=swiftui`), zero-import **JSX** (`--dialect=jsx`), or **Flutter**
(`--dialect=flutter`) and ship native applications across **Android, iOS, Web,
and Flutter** backed by offline startup bundles, server-side rendering (SSR),
localization, and differential Server-Sent Events (SSE) updates.

--------------------------------------------------------------------------------

## Headless AI verification with `aether mcp`

Install the CLI on macOS or Linux:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

Register `aether mcp` in your coding agent's MCP configuration (for example,
`.mcp.json` or `~/.gemini/settings.json`):

```json
{
  "mcpServers": {
    "aether": {
      "command": "aether",
      "args": ["mcp"]
    }
  }
}
```

Instead of waiting on Gradle, Xcode Previews, or a headless browser, your coding
agent gets headless tools to verify Aether surfaces and routes:

*   **`aether_inspect`**: Measures any exported PNG or Figma mock from pixels
    alone (`CALIBRATION.md` and annotated overlays—usable on any design mock
    even outside an Aether project), or renders an Aether route headlessly to
    check `AE4001`–`AE4008` layout audits and Structural Similarity Index
    Measure (SSIM).
*   **`aether_validate`**: Static syntax, semantic, and sandbox diagnostics
    (`AE1xxx`–`AE2xxx`) across `.kt`, `.swift`, `.tsx`, `.dart`, `.md`, and
    `.a2ui` files.
*   **`aether_fix`**: Zero-LLM-token AST auto-repair for Aether icon catalog
    variants (`AE1093`), unused platform imports (`AE2002`), JSX text escapes
    (`AE1001`), and missing component imports (`AE1047`).
*   **`aether_fit`**: Zero-LLM-token coordinate-descent optimization of numeric
    style literals (`fontSize`, `padding`, `gap`, `borderRadius`, `width`, and
    `height`) against a target mock PNG.
*   **`aether_render`**: Multi-viewport two-by-two contact sheet (`320x568`,
    `390x844`, `768x1024`, and `1280x800`) and side-by-side golden diff
    overlays.
*   **`aether_sim`**: Scripted multi-step user interactions (`click`, `input`,
    `submit`, and `navigate`) returning a horizontal filmstrip PNG and state
    diffs.
*   **`aether_compile`**, **`aether_i18n`**, **`aether_logs`**,
    **`aether_build`**, and **`aether_server`**: Compiled UI layout inspection,
    locale catalog linting, AI-formatted runtime error logs, multiplatform
    bundle builds, and live server management.

See the [MCP server and CLI verification guide](apps/aetherux/src/docs/mcp.md)
for the complete reference.

--------------------------------------------------------------------------------

## Embed in an existing app or scaffold a greenfield project

### Embed a surface in an existing app

Follow the platform integration guides for
[Android](apps/aetherux/src/docs/android.md),
[iOS](apps/aetherux/src/docs/ios.md), [Web](apps/aetherux/src/docs/web.md), and
[Flutter](apps/aetherux/src/docs/flutter.md) to drop an `AetherHost` into an
existing screen, sync host state via `StateStore`, and register native callbacks
via `HostFunctionRegistry`.

### Scaffold a greenfield project (or local surface workbench)

Use `aether init` to scaffold a greenfield multiplatform app—or a local
authoring workspace for routes you plan to serve into an existing host app—in
your preferred dialect (`compose`, `swiftui`, `jsx`, or `flutter`):

```bash
aether init my-app --dialect=compose
cd my-app
aether dev
```

When you run `aether dev` (or `bin/aether dev start`), you can preview and
inspect your screens with live hot reload:

*   **Aether Studio (`http://localhost:8080/_aether`)**: Browser workbench with
    side-by-side previews for **Android, iOS, Web, and Flutter**, a live Monaco
    editor, a design token inspector, and a network timeline.
*   **Phone preview via QR code**: Scan the terminal QR code with the
    **AetherUX** companion app on Android or iOS to render Jetpack Compose and
    SwiftUI directly on your phone without Android Studio or Xcode installed.
*   **Native host harnesses**: Build standalone packages or inspect staged host
    projects with `bin/aether build --platform=android`, `--platform=ios`,
    `--platform=web`, or `--platform=flutter`.

--------------------------------------------------------------------------------

## Core architecture

The following table summarizes how AetherUX compiles and renders UI across
**Android, iOS, Web, and Flutter**:

| Layer                   | Technology              | Role                     |
| :---------------------- | :---------------------- | :----------------------- |
| **Authoring compilers** | Rust (`compilers/*`)    | Compiles Compose,        |
:                         :                         : SwiftUI, zero-import     :
:                         :                         : JSX, Flutter, Markdown,  :
:                         :                         : and A2UI fast with zero  :
:                         :                         : JVM or Xcode daemon      :
:                         :                         : overhead.                :
| **UI layout tree**      | Protocol Buffers        | Compact, deterministic   |
:                         : (`protocol/`)           : UI layout tree with      :
:                         :                         : reactive expressions,    :
:                         :                         : W3C design tokens, and   :
:                         :                         : incremental UI updates.  :
| **Shared evaluation     | Rust (`core/`)          | Cross-platform layout    |
: core**                  :                         : solver, reactive state   :
:                         :                         : store, expression        :
:                         :                         : evaluator, and sandboxed :
:                         :                         : script engine.           :
| **Android renderer**    | Jetpack Compose         | Renders                  |
:                         : (`client/android/`)     : `AetherHost` into  :
:                         :                         : native Compose nodes     :
:                         :                         : with full TalkBack       :
:                         :                         : accessibility.           :
| **iOS renderer**        | SwiftUI (`client/ios/`) | Renders                  |
:                         :                         : `AetherHost` into  :
:                         :                         : native SwiftUI views     :
:                         :                         : with full VoiceOver      :
:                         :                         : accessibility.           :
| **Web renderer**        | Rust SSR + Direct-DOM   | Emits semantic HTML with |
:                         : JS (`client/web/`)      : zero virtual-DOM diffing :
:                         :                         : and modular              :
:                         :                         : `<AetherHost>` and       :
:                         :                         : `<aether-host>`        :
:                         :                         : embeds.                  :
| **Flutter renderer**    | Dart + Rust FFI         | Renders                  |
:                         : (`client/flutter/`)     : `AetherHost` into  :
:                         :                         : native Material and      :
:                         :                         : Cupertino widgets over   :
:                         :                         : C-ABI FFI.               :

---

## Quick CLI reference

```bash
# Measure any exported UI mock PNG from pixels alone
bin/aether inspect path/to/mock.png

# Auto-fix compiler findings and pixel-fit an Aether route against a mock
bin/aether fix --input src/Screen.kt
bin/aether fit --input src/Screen.kt --golden path/to/mock.png

# Start the Model Context Protocol (MCP) stdio server for AI coding agents
bin/aether mcp

# Start, inspect, or stop the local development server and Aether Studio
bin/aether dev start
bin/aether dev status
bin/aether dev stop

# Build multiplatform bundles or platform-specific packages
bin/aether build
bin/aether build --platform=android
bin/aether build --platform=ios
bin/aether build --platform=web
bin/aether build --platform=flutter
```

---

## Documentation index

Explore the interactive documentation in Aether Studio
(`http://localhost:8080/_aether/docs`) or read the Markdown guides in
[`apps/aetherux/src/docs/`](apps/aetherux/src/docs/):

*   **[Overview](apps/aetherux/src/docs/index.md)** — Adoption paths, supported
    dialects, and target platforms.
*   **[Quickstart](apps/aetherux/src/docs/quickstart.md)** — Embed a live
    surface in an existing app, connect `aether mcp`, or scaffold a greenfield
    app.
*   **[MCP server and CLI verification](apps/aetherux/src/docs/mcp.md)** —
    Headless verification tools for coding agents.
*   **[AI UI generation](apps/aetherux/src/docs/ai_codegen.md)** — Closed-loop
    design-to-code (`inspect`, `fix`, `fit`, `render`, and `sim`) and
    benchmarks.
*   **[A2UI and live agent streaming](apps/aetherux/src/docs/a2ui.md)** — Live
    **A2UI** streaming, `useTool`, and `<McpApp>`.
*   **[CLI reference](apps/aetherux/src/docs/cli.md)** — Command-line flags,
    diagnostics, and CI automation.
*   **[Recipes](apps/aetherux/src/docs/recipes.md)** — Copy-pasteable UI
    patterns in Compose, SwiftUI, JSX, and Flutter.
*   **[Client SDKs: Android](apps/aetherux/src/docs/android.md),
    [iOS](apps/aetherux/src/docs/ios.md), [Web](apps/aetherux/src/docs/web.md),
    and [Flutter](apps/aetherux/src/docs/flutter.md)** — Embed in existing apps
    or ship greenfield releases.
*   **[Native views](apps/aetherux/src/docs/native_views.md)** and
    **[Host functions](apps/aetherux/src/docs/host_functions.md)** — Bridge
    maps, Lottie, 3D scenes, and host actions safely across platforms.
*   **[Architecture](apps/aetherux/src/docs/architecture.md)** and
    **[Server deployment](apps/aetherux/src/docs/server.md)** — Wire protocol,
    static CDN hosting, HTTP/2 serving, and in-process FFI.

---

## Repository structure

*   `bin/` — Unified command-line entrypoint (`bin/aether`).
*   `apps/` — Reference showcase (`apps/aetherux/`), A2UI demo
    (`apps/aether_a2ui/`), and starter templates (`apps/templates/`).
*   `client/` — Platform-native SDKs for
    [Android](client/android/compose/README.md),
    [iOS](client/ios/swiftui/README.md),
    [Web runtime](client/web/runtime/README.md) and
    [Web SSR](client/web/ssr/README.md), and
    [Flutter](client/flutter/README.md), plus shared FFI targets
    (`client/core/`).
*   `compilers/` — Rust compilers for [Compose](compilers/compose/README.md),
    [SwiftUI](compilers/swiftui/README.md), [JSX](compilers/jsx/README.md),
    [Flutter](compilers/flutter/README.md), [A2UI](compilers/a2ui/README.md),
    Markdown (`compilers/md/`), and styles (`compilers/styles/`).
*   `chart_live/` — Mermaid-Live: the Mermaid compiler and its tooling,
    incubated here with no Aether dependencies (an alias at `compilers/mermaid/`
    keeps Aether's label).
*   `core/` — Shared Rust layout solver, CEL evaluator, state store, and Boa
    script sandbox ([architecture note](core/README.md)).
*   `evals/` — 50-task multi-dialect LLM UI generation and visual fitting
    benchmark suite ([benchmark guide](evals/README.md)).
*   `protocol/` — Protocol Buffer schemas and C-ABI headers.
*   `server/` — HTTP/2 serving engine, JIT compiler, SSE broadcaster, and Aether
    Studio workbench.
*   `skills/` — Modular agent skills for Compose, SwiftUI, JSX, Flutter,
    Markdown, and A2UI authoring.
*   `tools/` — Headless renderer and MCP server (`aether_render`), mock
    inspector (`aether_mock_inspect`), numeric style fitter (`aether_fit`), AST
    auto-fixer (`aether_fix`), bundler, and test suites.

--------------------------------------------------------------------------------

## Security

Eligibility for the
[Google Open Source Software Vulnerability Rewards Program](https://bughunters.google.com/open-source-security)
is determined by the
[Google Open Source Software Vulnerability Reward Program Rules](https://bughunters.google.com/about/rules/open-source/google-open-source-software-vulnerability-reward-program-rules).

---

## License

Apache License 2.0. See the [`LICENSE`](LICENSE) file for details.
