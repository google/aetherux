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
title: "CLI reference"
sidebar_title: "CLI reference"
description: "Command-line reference for aether build, verify, inspect, fix, fit, render, logs, test, and configuration flags."
layout: "default"
---

Use the `aether` CLI for headless CI verification, multiplatform builds, live
development servers, and runtime log inspection. From a repository source
checkout, invoke `./bin/aether` (or matching `make` targets) in place of
`aether`.

## Install the CLI

For verification and mock-fitting (`render`, `inspect`, `fix`, `fit`, and
`doctor`), you can invoke `@aetherux/mcp` directly without installing a global
CLI:

```bash
npx -y @aetherux/mcp render --input src/Card.tsx --contact-sheet
```

To install the `aether` binary locally (either the verification-only
`--flavor mcp` package or the full multiplatform toolchain):

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh --flavor mcp   # verification and MCP tools only
# Or omit --flavor to install the full CLI and server
```

## Command reference

| Command | Makefile | Purpose |
| :--- | :--- | :--- |
| `aether mcp` | — | Start the stdio MCP server. See [Verify AI-generated UI](mcp). |
| `aether inspect <mock.png>` | — | Measure a PNG or Figma export into a Markdown layout and color table plus annotated overlays (`--scale`, `--emit md,json,overlay`, `--tokens`). |
| `aether fix --input <file>` | — | Apply deterministic zero-token AST fixes (`--dry-run`, `--json`, `--standalone`). Exits `0` when clean or `2` when manual fixes remain. |
| `aether fit --input <file> --golden <png>` | — | Tune numeric style literals via coordinate descent (`--standalone`, `--renderer`, `--native-project`, `--audit`, `--watch`, `--target`). |
| `aether render --input <file>` | — | Render a PNG or 2×2 contact sheet (`--contact-sheet`, `--golden`, `--diff-out`, `--steps`, `--audit-only`, `--standalone`). |
| `aether doctor [--platform <p>]` | `make doctor` | Check bundled fonts, optional font packs, native `--renderer` harnesses, and mobile SDK prerequisites. |
| `aether fonts install cjk emoji` | — | Download optional CJK and emoji font packs for headless rendering. |
| `aether init <name> --dialect=<d>` | — | Scaffold a standalone app in `compose`, `swiftui`, `jsx`, or `flutter` (add `--platform=flutter` to include the Flutter target). |
| `aether dev [start\|stop\|status]` | `make dev` | Start the local development server on `http://localhost:8080` with Aether Studio and phone QR preview. |
| `aether build [flags]` | `make build` | Compile screens into native UI bundles and platform packages (`--platform`, `--mode`, `--profile`, `--scripting`, `--base-path`). |
| `aether server [start\|stop\|status]` | `make server` | Run the production HTTP/2 and SSE server without dev watchers. |
| `aether logs [-e] [-f] [--format=<f>]` | — | Query or stream unified client logs across Android, iOS, Web, and Flutter (`terminal`, `json`, or `ai` format). |
| `aether run <android\|ios>` | `make run-android` | Build and launch a standalone native harness on a device or simulator. |
| `aether i18n [extract\|lint\|gen-res]` | — | Extract translation keys, validate ICU catalogs, and generate Kotlin `Res` helpers. |
| `aether migrate <src> --from=<d>` | — | Migrate existing Compose, SwiftUI, React, or Flutter screens to Aether routes. |
| `aether test [web\|rust\|size\|all]` | `make test` | Run web runtime specs, Rust unit tests, binary size ratchets, or the full suite. |
| `aether evals [flags]` | — | Run the 50-task multi-dialect UI generation benchmark. |
| `aether lint`, `aether format` | `make lint` | Run ESLint, Clippy, Prettier, and `cargo fmt`. |
| `aether clean` | `make clean` | Remove `dist/` outputs and local build caches. |

## Build flags

Pass flags to `aether build` to control compiler strictness, lean mobile builds,
and static CDN output:

```bash
# Production build with minification and content-hashed assets
aether build --mode production

# Fail the build on any warning in CI
aether build --profile strict

# Omit the embedded JavaScript engine on declarative mobile apps
aether build --scripting disabled

# Build a smaller Android, iOS, macOS, or Flutter app whose scripts run slower
aether build --platform ios --optimize-for size

# Host static output under a sub-path
aether build --mode production --base-path=/apps/demo --url-style=html

# Package a specific platform harness
aether build --platform android
aether build --platform ios
aether build --platform flutter
```

## Standalone verification flags

Pass `--standalone` to `aether render`, `aether fix`, or `aether fit` when
checking components in apps that don't use the Aether runtime:

```bash
# Audit a SwiftUI view for layout and accessibility
aether render --input Sources/App/CardView.swift --audit-only --platform auto --standalone

# Pixel-fit a React component using Playwright after Aether's fast pass
aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 \
  --standalone --renderer playwright
```

`--standalone` flags Aether-only constructs as `AE2119` and suggests the
standard framework idiom, hides Aether-runtime findings (`AE1093`, `AE6001`
through `AE6003`), and keeps fitted font sizes on whole points. Add
`--native-only` to run `--renderer` or `--render-cmd` directly on files
containing third-party APIs that Aether doesn't model.

## Stream runtime logs

Use `aether logs` to inspect client exceptions, network 404s, and native
crashes captured during `aether dev`:

```bash
aether logs -e                     # Errors and fatals only
aether logs --level all            # Include DEBUG entries (also works with -f)
aether logs -f --source android    # Stream live Android client logs
aether logs -f --epoch 3           # Only show logs from hot-reload epoch 3
aether logs --format=ai            # Deduplicated prompt format for coding agents
```

## Application configuration (`aether_app_config.json`)

Top-level compiler and delivery settings in `aether_app_config.json`:

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: Sets diagnostic thresholds (`permissive` fails on fatal only, `parity` on fatal and error, `strict` on any warning).

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: Local modules whose exported components every route can use without explicit imports.

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: Set to `"disabled"` to prune scripted actions (`AE2101`, `AE2102`) and link lean mobile cores without Boa.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR stylesheet delivery (`cold` inlines on first paint with cache preload).

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR JavaScript runtime delivery.
```

Set the `AETHER_ROOT` environment variable when pointing the CLI at a custom
installation directory.

## What's next

*   Connect `@aetherux/mcp` to a coding agent in [Verify AI-generated UI](mcp).
*   Run the full four-stage mock-fitting pipeline in
    [Fit UI to a design mock](ai_codegen).
*   Build standalone app packages in
    [Create and preview an app](multiplatform_apps).
