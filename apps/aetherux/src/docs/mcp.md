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
title: "Verify AI-generated UI"
sidebar_title: "Verify AI-generated UI"
description: "Validate, render, audit accessibility, auto-fix, and pixel-fit AI-generated Compose, SwiftUI, React, and Flutter UI in under 100 ms—offline or at request time."
tags: [mcp, ai, codegen, accessibility, inspect, fix, fit, standalone]
layout: "default"
---

AI models generate Jetpack Compose, SwiftUI, React, and Flutter UI in seconds,
but they ship blind—missing clipped text, broken dark mode, low contrast,
undersized tap targets, and spacing drift. Aether gives coding agents and
backend services a sub-100 ms headless loop to compile, render, audit layout
and accessibility, and repair UI using **zero model tokens** for mechanical and
numeric fixes. Connect `@aetherux/mcp` to your coding agent for ahead-of-time
codegen—with no Aether runtime, Xcode, Gradle, emulator, or browser—or run the
same verification inline **at request time** before serving generated UI to
users. You can also compile, validate, and render [A2UI](a2ui) payloads through
the same server.

## Before you begin

*   Install Node.js 18 or later (for `npx`) on macOS (Apple Silicon) or Linux
    (x64).
*   Use an MCP client that supports stdio servers, such as Gemini CLI, Claude
    Code, Cursor, or VS Code—or call the CLI and Rust library directly from a
    backend service or CI job.

## Connect the MCP server

Add `@aetherux/mcp` to your agent's MCP configuration file (for example,
`.mcp.json` or `~/.gemini/settings.json`):

```json
{
  "mcpServers": {
    "aether": {
      "command": "npx",
      "args": ["-y", "@aetherux/mcp"]
    }
  }
}
```

The single native binary bundles Roboto, Noto, Arabic, and Hebrew fonts. If
your UI renders Chinese, Japanese, Korean, or emoji glyphs, install the
optional font packs once:

```bash
npx @aetherux/mcp fonts install cjk emoji
```

## Verify an existing component

Ask your agent to validate and render an existing Compose (`.kt`), SwiftUI
(`.swift`), React (`.tsx`), or Flutter (`.dart`) file with `standalone: true`.
For example:

> "Use `aether_render` with `standalone: true` on `src/Card.swift` and check
> for layout, contrast, tap-target, or overflow findings across phone light,
> dark, large-text, and RTL viewports."

On success, the tool returns a rendered PNG and a JSON summary:

```json
{
  "status": "ok",
  "standalone": true,
  "standalone_violations": 0,
  "dialect": "swift",
  "compile_us": 21400,
  "render_us": 48200,
  "compiler_diagnostics": [],
  "audit": { "violations": 0 }
}
```

![Two-by-two responsive audit grid rendered headlessly by aether_render showing light phone, dark phone, 1.4x large-text, and right-to-left layouts with no simulator or browser](/images/docs/mcp_contact_sheet.png)

Passing `standalone: true` enforces two safeguards for apps that don't use the
Aether runtime:

*   **Standard idioms only**: Aether-only constructs such as `@Screen`,
    `Color(hex:)`, or unimported `<VStack>` and `useState` fail with `AE2119`
    and suggest the standard framework idiom.
*   **No runtime-specific noise**: Aether runtime rules (`AE1093`, `AE6001`
    through `AE6003`) are suppressed, and `aether_fit` keeps font sizes on
    whole points.

## Audit and auto-fix accessibility and layout

Every `aether_render` and `aether_inspect` pass audits the rendered tree for
inclusive-design and layout defects that static linters can't see:

| Check | Diagnostic | What Aether verifies and repairs |
| :--- | :--- | :--- |
| **Color contrast** | `AE6203` | Computes actual composited foreground-to-surface contrast in both light and dark modes against **WCAG 2.1 AA** thresholds. |
| **Touch targets** | `AE6201`, `AE6202` | Flags interactive controls smaller than `48x48 dp` or with overlapping hit regions; `aether_fit` expands undersized padding and gaps automatically. |
| **Screen-reader labels** | `AE6204` | Catches icon buttons, switches, sliders, and inputs missing an accessible label (`contentDescription`, `accessibilityLabel`, or `aria-label`). |
| **Large text and RTL** | `AE6101` to `AE6105` | Renders at `1.4x` and `2.0x` Dynamic Type (`fontScale`) and RTL direction to catch clipped text, mid-word wraps, sibling overlap, and container overflow, then tunes spacing with `aether_fit` using zero model tokens. |

## Ahead-of-time codegen vs. request-time UI

Because Aether compiles in pure Rust (`5 to 38 ms` warm) and renders on a
built-in CPU rasterizer (`43 to 73 ms`), the same verification pipeline fits
both offline repositories and live user requests:

| Workflow | How it runs |
| :--- | :--- |
| **Ahead-of-time (IDE and CI)** | Coding agents call `@aetherux/mcp` (`standalone: true`) while authoring `.kt`, `.swift`, `.tsx`, or `.dart` files in your repo, and CI gates pull requests with `npx @aetherux/mcp render --audit`. |
| **Request-time (live server UI)** | Your backend compiles, audits, and auto-fits LLM-generated UI inline before streaming a verified `.pb` payload (`trust = untrusted`) to [embedded native clients](quickstart)—blocking broken or inaccessible UI before a user sees it. |

## Verify final pixels with the native renderer

By default, `aether_render` and `aether_fit` use Aether's built-in CPU renderer
so agents can test dozens of layout candidates in seconds. When you need final
pixel accuracy against the platform's own typography and controls during
ahead-of-time codegen, pass `renderer` to `aether_fit` (`--renderer` on the
CLI) to run a fast coarse pass on Aether followed by a polish pass on the
native engine:

| `renderer` value | Platform | Local prerequisite |
| :--- | :--- | :--- |
| `playwright` | React (`.tsx`) | Node.js with `playwright`, `esbuild`, `react`, and `react-dom` |
| `swiftui` | SwiftUI (`.swift`) | macOS 14 or later with Xcode |
| `paparazzi` | Jetpack Compose (`.kt`) | Gradle module applying Paparazzi (`nativeProject`) |
| `flutter` | Flutter (`.dart`) | Flutter package with `flutter_test` (`nativeProject`) |

Call `aether_doctor` (or `npx @aetherux/mcp doctor`) to check which native
renderers and font packs are available on your machine.

## Tool reference

The MCP server exposes these verification and project tools, along with
`llms.txt` and dialect skills as MCP resources:

| Tool | Purpose |
| :--- | :--- |
| **`aether_inspect`** | Measures any design mock PNG into a layout and color calibration table with labeled overlays, or audits a screen's layout and accessibility (`AE6101` through `AE6204`) against a mock. |
| **`aether_validate`** | Runs syntax, semantic, standalone (`AE2119`), and sandbox checks on `.kt`, `.swift`, `.tsx`, `.dart`, `.md`, and `.a2ui` files. |
| **`aether_fix`** | Applies deterministic AST fixes (`AE1001`, `AE1047`, `AE1066`, `AE1093`, `AE1101`, `AE2002`) using zero model tokens. |
| **`aether_fit`** | Tunes numeric style literals (`fontSize`, `padding`, `gap`, `borderRadius`, `width`, `height`) via coordinate descent using zero model tokens. With `audit: true` (default) and no mock, it fixes overflow, clipping, and tap-target sizing on its own. |
| **`aether_render`** | Renders a single viewport or a four-panel responsive contact sheet with optional golden diff overlays. |
| **`aether_sim`** | Runs scripted `click`, `input`, `submit`, and `navigate` actions and returns a step filmstrip PNG and state diffs. |
| **`aether_doctor`** | Reports installed font packs and available native `--renderer` harnesses. |
| **`aether_compile`**, **`aether_i18n`**, **`aether_logs`**, **`aether_build`**, **`aether_server`** | Project-level tools for Aether apps: inspect compiled layout trees, lint translations, read dev logs, build bundles, and control `aether dev`. |

Visual tools infer the platform skin from the file extension by default
(`platform: "auto"`: Compose and Flutter as Android, SwiftUI as iOS with SF
Symbols, JSX as web). Pass `platform` (`android`, `ios`, or `web`) or `iconSet`
to override.

## Troubleshoot

*   **Missing font warning**: Run `npx @aetherux/mcp fonts install cjk emoji`.
    Tools report missing glyphs explicitly rather than measuring fallback
    metrics silently.
*   **Third-party UI APIs not modeled by Aether**: When a file imports
    third-party UI libraries outside Aether's preview subset, call `aether_fit`
    with `nativeOnly: true` and `renderer` so coordinate descent runs directly
    against the native renderer.

## What's next

*   Walk through the four-stage mock-fitting pipeline in
    [Fit UI to a design mock](ai_codegen).
*   Run the same verification checks in CI scripts using the
    [CLI reference](cli).
*   Serve request-time generated UI inside an untrusted sandbox in
    [Embed AI-generated UI](quickstart).
