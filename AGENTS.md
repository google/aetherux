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

# Agent instructions for Aether (repository contributors)

This file guides coding agents working inside the Aether repository checkout.
If you're verifying UI in an external app without the Aether runtime, connect
`npx -y @aetherux/mcp` and pass `standalone: true` instead (see
`apps/aetherux/src/docs/mcp.md`).

Aether is a native UI toolchain and runtime built for agents. It compiles
declarative **Compose** (`.kt`, default authoring dialect), **SwiftUI**
(`.swift`), **JSX** (`.tsx`), **Flutter** (`.dart`), **Markdown** (`.md`), and
**A2UI / A2UI Express** (`.a2ui`, `.a2ui.json`, `.a2ui.jsonl`) in fast pure
Rust (`5 to 38 ms` warm compile) into compact Protocol Buffer screen payloads
(`.pb`) rendered natively on **Android** (Jetpack Compose), **iOS** (SwiftUI),
**Web** (HTML and lightweight Direct-DOM JS runtime), and **Flutter** (Dart and
Rust FFI, opt-in).

> **Default Dialect:** Follow the active project's existing source dialect
> (`.kt`, `.swift`, `.tsx`, `.dart`, or `.a2ui`), defaulting to **Compose**
> (`.kt`, `--dialect=compose`) when scaffolding a new project without an
> explicit `--dialect` flag. These UI dialects compile in-process in pure
> Rust with zero JVM or external SDK overhead.

## 1. Choosing the Right Authoring Workflow & Skill

Before generating or modifying UI code, load the matching skill under
[`skills/`](skills/):

Task                                                              | Recommended Skill                                                                                | Key Rule
:---------------------------------------------------------------- | :----------------------------------------------------------------------------------------------- | :-------
**Prompt-to-UI in Compose** (functional prompt, no pixel mock)    | [`skills/aether_compose_genui/SKILL.md`](skills/aether_compose_genui/SKILL.md)                   | Use idiomatic Jetpack Compose Material 3 (`Column`, `Row`, `Box`, `Card`, `Text`, `Button`, `Slider`, `Canvas`, `Modifier`, `remember { mutableStateOf(...) }`, `mutableStateListOf(...)`).
**Prompt-to-UI in SwiftUI** (functional prompt, no pixel mock)    | [`skills/aether_swiftui_genui/SKILL.md`](skills/aether_swiftui_genui/SKILL.md)                   | Use idiomatic SwiftUI (`struct Name: View`, `@State`, `@Binding`, `@AppStorage`, `@SceneStorage`, `VStack`, `HStack`, `ZStack`, `ForEach`, `Canvas`, postfix `.padding(...)` / `.background(...)` modifiers).
**Prompt-to-UI in JSX** (functional prompt, no pixel mock)        | [`skills/aether_jsx_genui/SKILL.md`](skills/aether_jsx_genui/SKILL.md)                           | Use standard HTML/JSX (`<div>`, `<button>`, `<span>`, `<svg>`) or `<VStack>`, `<HStack>`, `<Box>` with inline flexbox `style={{...}}`; use `useWindowDimensions()` / `useMedia(...)` for responsive layouts; declare helper subcomponents with `function` or `const` (never `let`/`var`, `AE1047`).
**Prompt-to-UI in Flutter** (functional prompt, no pixel mock)    | [`skills/aether_flutter_genui/SKILL.md`](skills/aether_flutter_genui/SKILL.md)                   | Use `StatelessWidget` or `StatefulWidget` + `State<T>` fields, `setState(() { ... })`, and expression-bodied `.map((item) => ...).toList()` in widget trees.
**Design-to-Code in Compose** (matching a screenshot or mock PNG) | [`skills/aether_compose_design_to_code/SKILL.md`](skills/aether_compose_design_to_code/SKILL.md) | Run `bin/aether inspect <mock.png>` first; use Compose `Modifier` chains (`padding`, `size`, `background`, `clip(RoundedCornerShape(...))`, `weight`) and `Color(0xFFRRGGBB)`.
**Design-to-Code in SwiftUI** (matching a screenshot or mock PNG) | [`skills/aether_swiftui_design_to_code/SKILL.md`](skills/aether_swiftui_design_to_code/SKILL.md) | Run `bin/aether inspect <mock.png>` first; respect inside-out SwiftUI modifier ordering (`.padding` before `.background` and `.clipShape`) and standard `Color(red: R / 255, green: G / 255, blue: B / 255)`.
**Design-to-Code in JSX** (matching a screenshot or mock PNG)     | [`skills/aether_jsx_design_to_code/SKILL.md`](skills/aether_jsx_design_to_code/SKILL.md)         | Run `bin/aether inspect <mock.png>` first for Markdown layout/color calibration and annotated PNG overlays; apply exact measured `style={{...}}` dimensions/colors; verify with `aether_render` / `aether_fit`.
**Design-to-Code in Flutter** (matching a screenshot or mock PNG) | [`skills/aether_flutter_design_to_code/SKILL.md`](skills/aether_flutter_design_to_code/SKILL.md) | Run `bin/aether inspect <mock.png>` first; use standard Flutter layout widgets (`Container`, `Row`, `Column`, `Expanded`, `CustomPaint`) and `Color(0xFFRRGGBB)`.
**Migrate Jetpack Compose to Aether**                             | [`skills/aether_compose_migrate/SKILL.md`](skills/aether_compose_migrate/SKILL.md)               | Migrate standard `androidx.compose.*` screens to Aether Compose (`.kt`) or Aether JSX (`.tsx`).
**Migrate SwiftUI to Aether**                                     | [`skills/aether_swiftui_migrate/SKILL.md`](skills/aether_swiftui_migrate/SKILL.md)               | Migrate standard Apple SwiftUI `.swift` views to Aether SwiftUI or transpile to `.tsx` via `swift_compiler --emit-tsx`.
**Migrate Flutter to Aether**                                     | [`skills/aether_flutter_migrate/SKILL.md`](skills/aether_flutter_migrate/SKILL.md)               | Migrate standard Flutter `.dart` screens to Aether Flutter or transpile to `.tsx` via `dartc --emit-tsx`.
**Live Agent Streaming (A2UI / A2UI Express)**                    | [`skills/aether_a2ui/SKILL.md`](skills/aether_a2ui/SKILL.md)                                     | Author compact `~data` + `~view` `.a2ui` payloads or `.a2ui.jsonl` envelopes compiled by `aether_a2ui_compiler`.
**Full / Multi-Screen App Architecture** *(optional)*             | [`skills/aether_app_architecture/SKILL.md`](skills/aether_app_architecture/SKILL.md)             | Keep state, networking, workflows, and UI in shared routes, `src/components/`, and `src/lib/`; reserve `src/host_functions/` strictly for thin OS/hardware/binary/CPU-heavy primitives. Skip for single screens or feeds.

For a single-file compact reference of all components, props, hooks, and
compiler diagnostics, read [`llms.txt`](llms.txt).

## 2. Data, State & Host Wiring Quick Reference

-   **State & Storage Hooks**: `useState(init)`, `useSession(init)`
    (`session.<name>`), and `useStorage(init)` (`storage.<name>`).
-   **Mock Data & Server Queries**: Place a `<route>.mock.json` sidecar next to
    `<route>.tsx` for offline mock data; fetch or bind server data with
    `useQuery('id', '/api/...')`, `useEntity('type', id)`, and
    `useEntitySet('id', { fetchUrl: '...', entityType: '...' })`.
-   **Navigation & Host Functions**: Navigate with
    `Aether.router.push('/route')` (or
    `const router = useRouter(); router.push('/route')`—never bare `router` or
    `navigate`, `AE1050`). Keep state, networking, and workflows in shared
    routes, `src/components/`, and `src/lib/` using built-in APIs (`fetch`,
    `Aether.secureStorage`, `Aether.blobs`, `Aether.device.showFilePicker`,
    `Aether.clipboard`, `Aether.share`, `Aether.openUrl`, `Aether.subscribe`);
    reserve `Aether.host('fn_id', { ... })` in
    `src/host_functions/{web,android,ios,macos,flutter}` for thin OS, hardware,
    binary, or CPU-heavy primitives Aether does not provide (see
    [`skills/aether_app_architecture/SKILL.md`](skills/aether_app_architecture/SKILL.md)).

## 3. Repository Architecture

-   **`apps/aetherux/`**: Reference showcase app, interactive tutorial lessons
    (`src/compose/`, `src/swiftui/`, `src/jsx/`, `src/flutter/`), and developer
    documentation (`src/docs/`).
-   **`apps/templates/blank/`**: Canonical starter template used by
    `bin/aether init <app_name>`.
-   **`compilers/compose/`**: Pure-Rust Compose compiler
    (`aether_compose_compiler`).
-   **`compilers/swiftui/`**: Pure-Rust SwiftUI compiler
    (`aether_swift_compiler` / `swift_compiler`).
-   **`compilers/jsx/`**: Rust OXC-based JSX/TSX compiler (`aether_compiler`).
-   **`compilers/flutter/`**: Pure-Rust Flutter / Dart compiler
    (`aether_flutter_compiler`).
-   **`compilers/a2ui/`**: A2UI v0.8, v0.9, v1.0 JSON/JSONL, and A2UI Express
    (`.a2ui`) compiler (`aether_a2ui_compiler`).
-   **`compilers/md/`**: Markdown documentation compiler (`aether_md_compiler`).
-   **`compilers/styles/`**: W3C design token and cross-platform CSS transcoder
    (`aether_styles`).
-   **`core/`**: Shared Rust evaluation engine (CEL AST evaluator, layout
    solver, state store, Boa sandbox).
-   **`client/`**: Platform SDKs and harnesses (`client/android/compose/`,
    `client/ios/swiftui/`, `client/web/runtime/`, `client/web/ssr/`,
    `client/flutter/`).
-   **`tools/`**: CLI bundler (`aether_bundler`), headless renderer & MCP stdio
    server (`aether_render`), mock inspector (`aether_mock_inspect`), visual
    fitter (`aether_fit`), and compiler-fix applier (`aether_fix_cli`).
-   **`build_defs/`, `deps/`**: The only way BUILD files reach build rules
    (`load("//build_defs:rust.bzl", ...)`) and third-party libraries
    (`//deps/rust:serde`, `//deps/java:junit`, `//deps/fonts:<file>`). Never
    name a library, rule, or file by any other repository path, in BUILD files
    or sources; tests find their data by repository-relative path in the
    runfiles.

## 4. Common CLI, Debugging & MCP Commands

-   **Start MCP stdio server**: `bin/aether mcp` (auto-discovered via root
    `.mcp.json`; exposes `aether_validate`, `aether_render`, `aether_sim`,
    `aether_inspect`, `aether_fit`, `aether_fix`, `aether_doctor`,
    `aether_compile`, `aether_i18n`, `aether_logs`, `aether_build`, and
    `aether_server`)
-   **Scaffold a new app**:
    `bin/aether init <app_name> --dialect=compose|swiftui|jsx|flutter`
-   **Run local dev server**: `bin/aether dev --app apps/<app_name>` (`--qr`
    prints LAN QR code for Android/iOS companion preview)
-   **Build & check structured diagnostics**:
    `bin/aether build --app apps/<app_name> --diagnostic-format json`
-   **Stream AI-formatted runtime error logs**: `bin/aether logs --format=ai`
    (or `bin/aether logs -e`)
-   **Inspect a design mock**: `bin/aether inspect <path/to/mock.png>` (emits
    Markdown calibration + `<frame>.annotated.png` overlay in
    `./<mock>.inspect/`)
-   **Apply the compiler's mechanical fixes**: `bin/aether fix --input <f.tsx>`
    (JSX-text escapes, TeX math in text, missing component imports; `--dry-run`,
    `--json`). Run it before rewriting a screen that fails to compile.
-   **Fit numeric styles to a mock**:
    `bin/aether fit --input <f.kt|f.swift|f.tsx|f.dart> --golden <mock.png>`
-   **Run test suites**: `bin/aether test`
