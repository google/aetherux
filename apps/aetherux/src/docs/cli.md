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

Aether provides two ways to run build and development workflows: `Makefile` targets for common tasks and the `bin/aether` CLI for granular flag control and CI automation.

## Command reference

The following table lists the primary `Makefile` shortcuts and their corresponding `bin/aether` commands:

| Task             | Makefile       | `bin/aether` command          | Description                                      |
:                  : shortcut       :                               :                                                  :
| :--------------- | :------------- | :---------------------------- | :----------------------------------------------- |
| **Interactive    | `make` or      | `bin/aether --help`           | Displays the command catalog grouped by          |
: help**           : `make help`    :                               : category.                                        :
| **Diagnostics**  | `make doctor`  | `bin/aether doctor            | Validates system compilers, runtimes, and mobile |
:                  :                : [--quiet|--fix]`              : SDKs, and prints OS-specific install commands.   :
| **Local setup**  | `make setup`   | `bin/aether setup`            | Runs `doctor`, installs local dependencies (`npm |
:                  :                :                               : install`), and configures `./gradlew`.           :
| **Compile and    | `make build`   | `bin/aether build [--platform | Compiles Compose, SwiftUI, JSX, Flutter, and     |
: bundle**         :                : <p>] [--app <d>] [--profile   : Markdown routes into native UI and web bundles.  :
:                  :                : <p>] [--scripting <s>]`       :                                                  :
| **Development    | `make dev`     | `bin/aether dev               | Starts the local development server on           |
: server**         :                : [start|stop|restart|status]`  : `http\://localhost\:8080` with hot reload and    :
:                  :                :                               : Aether Studio.                                   :
| **Production     | `make server`  | `bin/aether server            | Runs the production HTTP and SSE streaming       |
: server**         :                : [start|stop|restart|status]`  : server without development watchers.             :
| **Runtime logs** |                | `bin/aether logs [-e] [-f]    | Streams and queries client runtime logs and 404  |
:                  :                : [--format=terminal|json|ai]`  : resource errors across Android, iOS, Web,        :
:                  :                :                               : Windows, and Flutter.                            :
| **Android        | `make          | `bin/aether run android`      | Builds and launches the Android Compose app on a |
: launch**         : run-android`   :                               : connected device or emulator.                    :
| **iOS launch**   | `make run-ios` | `bin/aether run ios`          | Builds and launches the iOS SwiftUI app in the   |
:                  :                :                               : iOS Simulator.                                   :
| **Device sync**  | `make sync`    | `bin/aether sync`             | Synchronizes code and assets between your        |
:                  :                :                               : development machine and a device or simulator.   :
| **Android        | `make          | `bin/aether build             | Compiles layouts and assembles the Android debug |
: package**        : build-android` : --platform=android`           : APK (`\:app\:assembleDebug`).                    :
| **iOS package**  | `make          | `bin/aether build             | Compiles layouts and assembles the iOS SwiftUI   |
:                  : build-ios`     : --platform=ios`               : package with SwiftPM.                            :
| **Flutter        |                | `bin/aether build             | Compiles layouts and stages the Flutter package  |
: package**        :                : --platform=flutter`           : (`flutter/pubspec.yaml`).                        :
| **Test suite**   | `make test`    | `bin/aether test              | Runs Web client tests, Rust unit tests, and      |
:                  :                : [web|rust|all]`               : layout parity tests.                             :
| **Code quality** | `make lint` or | `bin/aether lint` or          | Runs ESLint, Clippy, Prettier, and `cargo fmt`   |
:                  : `make format`  : `bin/aether format`           : across the workspace.                            :
| **Translations** |                | `bin/aether i18n              | Extracts message keys into catalogs, validates   |
:                  :                : [extract|lint|gen-res]`       : locales, and generates a typed Kotlin `Res`      :
:                  :                :                               : object. See                                      :
:                  :                :                               : [Internationalization](i18n#command-line-tools). :
| **Mock           |                | `bin/aether inspect           | Measures an exported UI mock                     |
: inspection**     :                : <mock.png> [--scale auto|<n>] : (Figma/Sketch/Penpot PNG) and reports its layout :
:                  :                : [--emit md,json,overlay]`     : tree, colors, typography, assets, and state      :
:                  :                :                               : changes. See [Mock                               :
:                  :                :                               : inspection](#mock-inspection).                   :
| **Fix compiler   |                | `bin/aether fix --input       | Applies the edits the compiler's findings        |
: findings**       :                : <f.tsx> [--dry-run] [--json]` : prescribe and recompiles. See [Fixing and        :
:                  :                :                               : fitting](#fixing-and-fitting).                   :
| **Fit to a       |                | `bin/aether fit --input       | Tunes numeric style values until the render      |
: mock**           :                : <f.kt|swift|tsx|dart>         : matches the mock. See [Fixing and                :
:                  :                : --golden <mock.png>`          : fitting](#fixing-and-fitting).                   :
| **Scaffold app** |                | `bin/aether init              | Scaffolds a new project from the standard        |
:                  :                : <project-name> [--dialect=com : template (`compose` by default, or `swiftui` /   :
:                  :                : pose|swiftui|jsx|flutter]`    : `jsx` / `flutter`).                              :
| **Migrate        |                | `bin/aether migrate <src>     | Migrates existing Compose, SwiftUI, React, or    |
: screens**        :                : --from=compose|swiftui|react| : Flutter screens into Aether routes.              :
:                  :                : flutter`                      :                                                  :
| **Clean          | `make clean`   | `bin/aether clean [--app      | Removes `dist/`, build caches, and temporary     |
: artifacts**      :                : <dir>]`                       : files.                                           :

## Build flags

Pass flags to `bin/aether build` to customize your target platform, compiler profile, and output directories:

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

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

## Runtime logging (`bin/aether logs`)

Aether captures client-side console errors, 404 resource failures, and native crashes across Android, iOS, Web, Windows, and Flutter, and forwards them to the development server. Use `bin/aether logs` to inspect runtime logs from your terminal:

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

## Mock inspection

`bin/aether inspect` measures an exported UI mock (a Figma, Sketch, or Penpot
PNG export, or a screenshot) from pixels alone and reports what matters for
implementing it: the layout tree (stacks, padding, gaps, alignment, repeated
items), surface fills, gradients, corner radii, borders, and shadows, text
sizes, weights, line heights, and colors, asset placements, design-token
matches, and changes between interaction states or responsive frames. It never
reads Figma documents; export frames and assets first.

```bash
# Markdown calibration on stdout plus annotated overlays in ./home@3x.inspect/
# (scale auto-detected from `@2x` suffixes, PNG DPI, or device widths)
bin/aether inspect exports/home@3x.png

# Explicit scale, assets, states, responsive variants, and design tokens
bin/aether inspect home.png --scale 2 --asset exports/icons/ \
  --state pressed=home_pressed.png --frame tablet=home_tablet.png \
  --tokens src/styles/tokens.json

# Also write the full MockIR JSON
bin/aether inspect home.png --emit md,json,overlay --out-dir home.inspect
```

By default `aether inspect` emits the Markdown calibration and the annotated
overlays together. In agent evaluations this pairing gave the most accurate
first attempts at the lowest token cost: the text supplies exact measurements,
and the overlays resolve which element each measurement belongs to.

| Output           | Description                                          |
| :--------------- | :--------------------------------------------------- |
| `md` *(default)* | Budgeted Markdown (`--budget <tokens>`): frame,      |
:                  : layout tree with IDs, palette roles, type styles,    :
:                  : assets, states, responsive notes, and ambiguities to :
:                  : decide explicitly.                                   :
| `json`           | The full `MockIR` document (schema                   |
:                  : `aether.mock_ir.v1`, published at                    :
:                  : `tools/mock_inspect/schema/mock_ir.v1.schema.json`). :
| `overlay`        | `<frame>.annotated.png` (ID-labelled boxes),         |
:                  : `<frame>.annotated.layout.png` (padding and gaps     :
:                  : shaded), `ids.json`, zoomed icon crops, and          :
:                  : `<state>.annotated.png` per state. Magenta marks are :
:                  : annotations, not part of the design.                 :
:                  : Emitted by default together with `md`.               :

## Fixing and fitting

Two commands change a component for you, and neither needs another authoring
turn.

`bin/aether fix` applies the edits the compiler's own findings carry, then
recompiles, round by round. A finding carries an edit only when applying it
cannot change what you meant, and a round that would make the compile worse is
not kept:

| Finding  | What `fix` writes                                                 |
| :------- | :---------------------------------------------------------------- |
| `AE1001` | JSX text the parser cannot read, kept as text: `x < 5` becomes `x |
:          : {"<"} 5`, `a -> b` becomes `a -{">"} b`, and TeX math such as     :
:          : `$\frac{a}{b}$` becomes `{"$\\frac{a}{b}$"}`.                     :
| `AE1101` | TeX math that parses but renders wrong (`$x^{2}$` renders `x2`),  |
:          : kept as text the same way.                                        :
| `AE1047` | The missing import of a component the file uses, when exactly one |
:          : imported module exports it; or a built-in (`Chip`, `Icon`)        :
:          : removed from an import of a module that does not export it.       :
| `AE1066` | `size="default"` and the like left out: without the attribute the |
:          : primitive uses its default.                                       :

```bash
bin/aether fix --input src/Home.tsx            # writes the result; keeps src/Home.tsx.bak
bin/aether fix --input src/Home.tsx --dry-run  # reports without writing
bin/aether fix --input src/Home.tsx --json     # machine-readable report for agents
```

It exits `0` when the file compiles afterwards and `2` when findings that need a
person remain. `fix` edits `.tsx` and `.jsx` sources; Compose, SwiftUI, and
Flutter sources are not supported yet.

`bin/aether fit` tunes the numeric style values of a `.kt`, `.swift`, `.tsx`, or
`.dart` component (font sizes, line heights, spacing, sizes, and corner radii)
until its render matches one or more mock PNGs. It never changes structure,
text, colors, or logic. Run `fix` first so the component compiles, then `fit`.

The MCP server (`bin/aether mcp`) offers both as the `aether_fix` and
`aether_fit` tools.

## Application configuration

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
    "supported_locales": ["en", "es", "ar"]
  }
}
```

The optional `i18n` block declares your app's locales and catalog directory. See [Internationalization](i18n#configuration) for details on every field.

Keep your server host, port, and TLS settings in the `server` block of `aether_app_config.json`. The CLI automatically maps these settings to client bundles during the build.

## Compiler profiles and scripting

Configure compiler diagnostic thresholds, client-side scripting, and web asset delivery in `aether_app_config.json`:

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
  description: Modules whose exported components every route may use as tags without importing them, written from the source root (`./components/ui`, `@/components/ui`). A file's own declarations and imports win; a name two libraries export needs an import. Compilers, `bin/aether fix`, and the MCP tools read this unless given their own list (`--component-library`, `componentLibraries`).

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

For details on compiler profiles and lean mobile targets, see [Language compatibility](compatibility#compiler-profiles-and-lean-apps). For web asset inlining strategies, see [Web integration](web).

## Environment variables

The CLI recognizes the following environment variable:

| Variable | Default | Purpose |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | Workspace path | Absolute path to the Aether installation root directory. |
