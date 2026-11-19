---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "CLI and Makefile"
layout: "default"
---

Aether provides two ways to run build, verification, and development workflows:
`Makefile` targets for common tasks and the `bin/aether` CLI for granular flag
control, agent verification loops, and CI automation. In addition,
`bin/aether inspect` measures any exported UI mock PNG from pixels alone, even
outside an Aether workspace.

## Command reference

The following table lists the primary `Makefile` shortcuts and their corresponding `bin/aether` commands:

| Task             | Makefile       | `bin/aether` command                     | Description                                      |
:                  : shortcut       :                                          :                                                  :
| :--------------- | :------------- | :--------------------------------------- | :----------------------------------------------- |
| **Interactive    | `make` or      | `bin/aether --help`                      | Displays the command catalog grouped by          |
: help**           : `make help`    :                                          : category.                                        :
| **Diagnostics**  | `make doctor`  | `bin/aether doctor [--quiet\|--fix]`     | Validates system compilers, runtimes, and mobile |
:                  :                :                                          : SDKs, and prints OS-specific install commands.   :
| **Local setup**  | `make setup`   | `bin/aether setup`                       | Runs `doctor`, installs local dependencies (`npm |
:                  :                :                                          : install`), and configures `./gradlew`.           :
| **MCP server**   |                | `bin/aether mcp`                         | Starts the stdio Model Context Protocol server   |
:                  :                :                                          : exposing 11 UI verification and build tools. See :
:                  :                :                                          : [MCP server and standalone CLI](mcp).            :
| **Mock           |                | `bin/aether inspect <mock.png> [--scale  | Measures an exported UI mock (Figma, Sketch, or  |
: inspection**     :                : auto|<n>] [--emit md,json,overlay]`      : Penpot PNG) and reports its layout tree, colors, :
:                  :                :                                          : typography, assets, and state changes. See       :
:                  :                :                                          : [Inspect UI mocks](#inspect-ui-mocks).           :
| **Fix compiler   |                | `bin/aether fix --input                  | Applies deterministic compiler-prescribed edits  |
: findings**       :                : <f.kt|swift|tsx|dart> [--dry-run]        : across Compose, SwiftUI, JSX, and Flutter        :
:                  :                : [--json]`                                : sources and recompiles. See [Fix compiler        :
:                  :                :                                          : findings](#fix-compiler-findings).               :
| **Fit to a       |                | `bin/aether fit --input                  | Tunes numeric style literals via coordinate      |
: mock**           :                : <f.kt|swift|tsx|dart> --golden           : descent until the rendered screen matches the    :
:                  :                : <mock.png>`                              : target mock or passes layout audits. See [Fit    :
:                  :                :                                          : numeric styles to a                              :
:                  :                :                                          : mock](#fit-numeric-styles-to-a-mock).            :
| **Compile and    | `make build`   | `bin/aether build [--platform <p>]       | Compiles Compose, SwiftUI, JSX, Flutter, and     |
: bundle**         :                : [--app <d>] [--profile <p>] [--scripting : Markdown routes into native UI and web bundles.  :
:                  :                : <s>]`                                    :                                                  :
| **Development    | `make dev`     | `bin/aether dev                          | Starts the local development server on           |
: server**         :                : [start|stop|restart|status]`             : `http\://localhost\:8080` with hot reload and    :
:                  :                :                                          : Aether Studio.                                   :
| **Production     | `make server`  | `bin/aether server                       | Runs the production HTTP and SSE streaming       |
: server**         :                : [start|stop|restart|status]`             : server without development watchers.             :
| **Runtime logs** |                | `bin/aether logs [-e] [-f]               | Streams and queries client runtime logs and 404  |
:                  :                : [--format=terminal|json|ai]`             : resource errors across Android, iOS, Web, and    :
:                  :                :                                          : Flutter.                                         :
| **Android        | `make          | `bin/aether run android`                 | Builds and launches the Android Compose app on a |
: launch**         : run-android`   :                                          : connected device or emulator.                    :
| **iOS launch**   | `make run-ios` | `bin/aether run ios`                     | Builds and launches the iOS SwiftUI app in the   |
:                  :                :                                          : iOS Simulator.                                   :
| **Device sync**  | `make sync`    | `bin/aether sync`                        | Synchronizes code and assets between your        |
:                  :                :                                          : development machine and a device or simulator.   :
| **Android        | `make          | `bin/aether build --platform=android`    | Compiles layouts and assembles the Android debug |
: package**        : build-android` :                                          : APK (`\:app\:assembleDebug`).                    :
| **iOS package**  | `make          | `bin/aether build --platform=ios`        | Compiles layouts and assembles the iOS SwiftUI   |
:                  : build-ios`     :                                          : package with SwiftPM.                            :
| **Flutter        |                | `bin/aether build --platform=flutter`    | Compiles layouts and stages the Flutter package  |
: package**        :                :                                          : (`flutter/pubspec.yaml`).                        :
| **Test suite**   | `make test`    | `bin/aether test [web\|rust\|all]`       | Runs Web client tests, Rust unit tests, and      |
:                  :                :                                          : layout parity tests.                             :
| **Code quality** | `make lint` or | `bin/aether lint` or `bin/aether format` | Runs ESLint, Clippy, Prettier, and `cargo fmt`   |
:                  : `make format`  :                                          : across the workspace.                            :
| **Translations** |                | `bin/aether i18n                         | Extracts message keys into catalogs, validates   |
:                  :                : [extract|lint|gen-res]`                  : locales, and generates a typed Kotlin `Res`      :
:                  :                :                                          : object. See                                      :
:                  :                :                                          : [Internationalization](i18n#command-line-tools). :
| **Scaffold app** |                | `bin/aether init <project-name>          | Scaffolds a project from the starter template in |
:                  :                : [--dialect=compose|swiftui|jsx|flutter]` : Compose, SwiftUI, JSX, or Flutter.               :
| **Migrate        |                | `bin/aether migrate <src>                | Migrates existing Compose, SwiftUI, React, or    |
: screens**        :                : --from=compose|swiftui|react|flutter`    : Flutter screens into Aether routes.              :
| **Clean          | `make clean`   | `bin/aether clean [--app <dir>]`         | Removes `dist/`, build caches, and temporary     |
: artifacts**      :                :                                          : files.                                           :

## Build flags

Pass flags to `bin/aether build` to customize your target platform, compiler profile, and output directories:

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Build for a static host that serves the app from a folder (see Production and CDN)
bin/aether build --mode production --base-path=/apps/demo --url-style=html

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Compile and stage a Flutter package
bin/aether build --platform flutter

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## Start the MCP server (`bin/aether mcp`)

`bin/aether mcp` starts Aether's `stdio` Model Context Protocol server so coding
agents can compile, render, audit, auto-fix, and pixel-diff Aether routes and
[A2UI](a2ui) surfaces without Xcode, Gradle, Android Studio, or a browser.

```bash
# Start Aether's stdio MCP server directly
bin/aether mcp

# Register Aether's MCP server in Gemini CLI
gemini mcp add aether /path/to/aether_ux/bin/aether mcp
```

For setup configs, the complete tool reference, and verification workflows, see
[MCP server and CLI verification](mcp).

## Inspect UI mocks

`bin/aether inspect` measures an exported UI mock (such as a Figma, Sketch, or
Penpot PNG export, or a screenshot) from pixels alone and reports what matters
for implementing it: the layout tree (stacks, padding, gaps, alignment, and
repeated items), surface fills, gradients, corner radii, borders, shadows, text
sizes, weights, line heights, colors, asset placements, design-token matches,
and changes between interaction states or responsive frames. It doesn't read
Figma documents; export frames and assets first.

```bash
# Markdown calibration on stdout plus annotated overlays in ./home@3x.inspect/
# (scale auto-detected from @2x/@3x suffixes, PNG DPI, or device widths)
bin/aether inspect exports/home@3x.png

# Explicit scale, assets, states, responsive variants, and design tokens
bin/aether inspect home.png --scale 2 --asset exports/icons/ \
  --state pressed=home_pressed.png --frame tablet=home_tablet.png \
  --tokens src/styles/tokens.json

# Also write the full MockIR JSON
bin/aether inspect home.png --emit md,json,overlay --out-dir home.inspect
```

By default, `bin/aether inspect` emits the Markdown calibration and the
annotated overlays together. Pairing structured measurements with ID-labeled
visual overlays gives coding agents exact geometry while clarifying which
element each measurement belongs to.

The following table describes each output format:

| Output               | Description                                          |
| :------------------- | :--------------------------------------------------- |
| **`md`** *(default)* | Token-budgeted Markdown (`--budget <tokens>`): frame |
:                      : dimensions, layout tree with IDs, palette roles,     :
:                      : type styles, assets, states, responsive notes, and   :
:                      : ambiguities to resolve explicitly.                   :
| **`json`**           | The full `MockIR` document (`aether.mock_ir.v1`,     |
:                      : schema at                                            :
:                      : `tools/mock_inspect/schema/mock_ir.v1.schema.json`). :
| **`overlay`**        | `<frame>.annotated.png` (ID-labeled boxes),          |
:                      : `<frame>.annotated.layout.png` (shaded padding and   :
:                      : gaps), `ids.json`, zoomed icon crops, and            :
:                      : `<state>.annotated.png` per state. Magenta marks are :
:                      : annotations rather than part of the design. Emitted  :
:                      : by default alongside `md`.                           :

## Fix compiler findings

`bin/aether fix` applies deterministic, semantics-preserving edits prescribed by
compiler diagnostics and recompiles round by round. It supports all four
authoring dialects—Compose (`.kt`), SwiftUI (`.swift`), JSX (`.tsx` and `.jsx`),
and Flutter (`.dart`)—and keeps a round only when recompiling produces strictly
fewer findings without introducing errors.

The following table summarizes the findings `bin/aether fix` repairs
automatically:

| Finding      | Dialects               | What `fix` writes              |
| :----------- | :--------------------- | :----------------------------- |
| **`AE1001`** | JSX                    | Escapes JSX text that the      |
:              :                        : parser can't read as markup\:  :
:              :                        : `x < 5` becomes `x {"<"} 5`,   :
:              :                        : `a -> b` becomes `a -{">"} b`, :
:              :                        : and TeX math such as           :
:              :                        : `$\frac{a}{b}$` becomes        :
:              :                        : `{"$\\frac{a}{b}$"}`.          :
| **`AE1101`** | JSX                    | Escapes TeX math that parses   |
:              :                        : as JSX braces (`$x^{2}$`) so   :
:              :                        : it renders as literal math     :
:              :                        : text instead of `x2`.          :
| **`AE1047`** | JSX                    | Adds a missing import when     |
:              :                        : exactly one imported module    :
:              :                        : exports the component, or      :
:              :                        : removes built-in primitives    :
:              :                        : (`Chip`, `Icon`) from module   :
:              :                        : imports that don't export      :
:              :                        : them.                          :
| **`AE1066`** | JSX                    | Removes redundant              |
:              :                        : `size="default"`-style         :
:              :                        : attributes so the primitive    :
:              :                        : uses its default value         :
:              :                        : cleanly.                       :
| **`AE1093`** | Compose, SwiftUI, JSX, | Replaces platform-only icon    |
:              : Flutter                : frame or fill variants (such   :
:              :                        : as `arrow.up.circle.fill` or   :
:              :                        : `Icons.Filled.DeleteOutlined`) :
:              :                        : with their cross-platform      :
:              :                        : catalog equivalents            :
:              :                        : (`arrow.up`,                   :
:              :                        : `Icons.Filled.Delete`).        :
| **`AE2002`** | Compose                | Removes unused platform        |
:              :                        : imports (such as `import       :
:              :                        : android.graphics.Paint`) that  :
:              :                        : aren't referenced in the       :
:              :                        : component body.                :

```bash
# Repair findings in place across any dialect (keeps <file>.bak)
bin/aether fix --input src/HomeScreen.kt
bin/aether fix --input src/HomeScreen.swift
bin/aether fix --input src/HomeScreen.tsx
bin/aether fix --input lib/home_screen.dart

# Preview edits without modifying the file, or emit JSON for coding agents
bin/aether fix --input src/HomeScreen.tsx --dry-run
bin/aether fix --input src/HomeScreen.tsx --json
```

`bin/aether fix` exits with `0` when the file compiles cleanly afterward and `2`
when findings that require human or agent judgment remain.

## Fit numeric styles to a mock

`bin/aether fit` tunes literal numeric style values in a `.kt`, `.swift`,
`.tsx`, or `.dart` component—font sizes, line heights, padding, spacing,
dimensions, and corner radii—using coordinate descent against the headless Skia
renderer until the rendered output matches one or more target mock PNGs. It
never alters component structure, text, colors, or business logic. Run
`bin/aether fix` first so the component compiles cleanly, then run
`bin/aether fit`:

```bash
# Tune numeric literals in a component against a single exported mock (keeps <file>.bak)
bin/aether fit --input src/HomeScreen.kt --golden exports/home@3x.png

# Fit across multiple interaction states and use calibration hints from aether inspect
bin/aether fit --input src/HomeScreen.tsx \
  --golden exports/home.png \
  --golden exports/home_expanded.png \
  --calibration home.inspect/CALIBRATION.md \
  --target 92

# Score layout audit violations (overflow, clipping, overlap, tap targets) without a mock
bin/aether fit --input lib/home_screen.dart --audit --viewport 390x844

# Re-fit automatically whenever you save the file
bin/aether fit --input src/HomeScreen.swift --golden exports/home.png --watch
```

Both `bin/aether fix` and `bin/aether fit` are also exposed to coding agents
through `bin/aether mcp` as the `aether_fix` and `aether_fit` tools.

## Check stock platform code (`--standalone`)

Aether's fast compile, render, and fit loop also works on screens and components
for ordinary apps that do not use the Aether runtime. Pass `--standalone` to
`bin/aether render`, `bin/aether fix`, and `bin/aether fit` (or
`standalone: true` to the MCP tools) to check a `.kt`, `.swift`, `.dart`, or
`.tsx` file as stock Jetpack Compose, SwiftUI, Flutter, or React:

*   Each Aether-only construct, such as `@Screen`, an Aether import,
    `Color(hex:)`, or `<VStack>` and `useState` without an import, is reported
    as `AE2119` with the stock idiom to use instead, and the command fails.
*   Findings that only apply to Aether apps are hidden: icons outside Aether's
    cross-platform catalog (`AE1093`) and flat-canvas render tiers
    (`AE6001`–`AE6003`). An unbundled native icon renders as a placeholder of
    the same size.
*   `AE2002` reads as a construct the fast preview does not model, not as
    invalid code.
*   `bin/aether fit` keeps font sizes on whole points and defaults to a 90%
    target, because Aether's text metrics only approximate SF Pro and Roboto.

```bash
# Check a stock SwiftUI view: Aether-only constructs, layout, and accessibility
bin/aether render --input Sources/App/CardView.swift --audit-only --platform auto --standalone

# Fit a stock Compose screen to a mock without overfitting typography
bin/aether fit --input app/src/main/java/com/example/Home.kt --golden home.png --standalone
```

Finish with the platform's own compiler (`swiftc` or Xcode, Gradle,
`flutter analyze`, or `tsc`): the fast preview covers most layout and
accessibility problems, not every API.

To fit against the platform's real renderer, pass `--render-cmd` with a command
that renders `{source_file}` to `{out_png}` at `{width_px}` by `{height_px}`.
`bin/aether fit` first gets close with Aether's renderer, then polishes
typography and control metrics with the native renderer within
`--native-max-renders` (default 25). `--native-only` skips the first pass, which
also works for files that Aether cannot compile. Reference adapters for
Playwright, SwiftUI `ImageRenderer`, Paparazzi, and `flutter test` are in
`tools/fit/harnesses/`:

```bash
bin/aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 --standalone \
  --render-cmd 'node tools/fit/harnesses/web_playwright.mjs {source_file} {out_png} {width_px} {height_px} {density}'
```

## Stream runtime logs (`bin/aether logs`)

Aether captures client-side console errors, 404 resource failures, and native
crashes across Android, iOS, Web, and Flutter (plus optional desktop harnesses),
and forwards them to the development server. Use `bin/aether logs` to inspect
runtime logs from your terminal:

```bash
# View recent client and server logs
bin/aether logs

# Filter to errors and fatal exceptions only
bin/aether logs -e

# Stream incoming logs in real time as you interact with the app
bin/aether logs -f

# Filter by platform or subsystem
bin/aether logs --source android
bin/aether logs -s WebRuntime
bin/aether logs -s Network

# Search messages and stack traces with a regular expression
bin/aether logs -g "TypeError"

# Clear the server log buffer
bin/aether logs --clear

# Format recent runtime errors as a prompt for an AI coding assistant
bin/aether logs --format=ai
```

### Output formats

The `--format` flag supports three output modes:

* **`terminal`** *(default)*: Colorized log output with timestamps, severity badges, and source locations (`--> file:line:col`).
* **`json`**: Structured JSON array for scripts and CI pipelines.
* **`ai`**: A structured prompt that groups error bursts, filters out stale errors from previous reloads, and includes source line references for AI debugging.

## Configure your application

Configure your application in `aether_app_config.json` at the project root:

```json
{
  "name": "Aether",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager",
  "prefetch": "hover",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  },
  "server": {
    "host": "0.0.0.0",
    "port": 8080
  },
  "i18n": {
    "default_locale": "en",
    "supported_locales": ["en", "es", "ar", "ja"]
  }
}
```

The optional `i18n` block declares your app's locales and catalog directory; see
[Internationalization](i18n#configuration) for every field. Keep your server
host, port, and TLS settings in the `server` block so the CLI maps them to
client bundles automatically during the build.

## Configure compiler profiles and scripting

Configure compiler diagnostic thresholds, ambient component libraries,
client-side scripting, and web asset delivery in `aether_app_config.json`:

```json
{
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

The following table describes these compiler and delivery settings:

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: Sets diagnostic thresholds. `permissive` halts only on fatal errors, `parity` halts on fatal and error diagnostics, and `strict` halts on any error or warning.

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: Modules whose exported components every route may use as tags without importing them, written from the source root (`./components/ui`, `@/components/ui`). A file's own declarations and imports take precedence; a name exported by two libraries requires an explicit import. Compilers, `bin/aether fix`, and the MCP tools read this setting unless given an explicit list (`--component-library`, `componentLibraries`).

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: When `disabled`, the compiler prunes non-declarative actions (`AE2101`), omits script modules (`AE2102`), and links lean client targets without the embedded JavaScript engine.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR CSS delivery: inlined on cold start with background cache preload, always inlined in HTML, or always linked externally.

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR JavaScript runtime delivery: inlined on cold start with background `modulepreload`, always inlined in HTML, or always linked externally.
```

For details on compiler profiles and lean mobile targets, see
[Language compatibility](compatibility#compiler-profiles-and-lean-apps). For web
asset inlining strategies, see [Web runtime](web).

## Environment variables

The CLI recognizes the following environment variable:

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | Workspace path | Absolute path to the Aether installation root directory. |
