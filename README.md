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

# Aether

[![CI](https://github.com/google/aetherux/actions/workflows/ci.yml/badge.svg)](https://github.com/google/aetherux/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/@aetherux/mcp?label=%40aetherux%2Fmcp)](https://www.npmjs.com/package/@aetherux/mcp)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/google/aetherux/badge)](https://scorecard.dev/viewer/?uri=github.com/google/aetherux)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Docs](https://img.shields.io/badge/docs-aetherux.dev-0f172a)](https://aetherux.dev)

**Verify, repair, and embed AI-generated UI—natively.**

*Disclaimer: This isn't an officially supported Google product.*

Models write their best UI in languages they already know—Jetpack Compose,
SwiftUI, React (JSX), and Flutter—rather than custom schemas or DSLs. Aether
compiles all four in pure Rust, with no Xcode, Gradle, emulator, or browser, so
you can **verify and pixel-fit screens in your IDE** or **embed live
LLM-generated UI inside a native capability sandbox** (no `WebView`) on
**Android, iOS, Web, Flutter, and React Native**.

![Animated progression of a Jetpack Compose EV charging card from a zero-shot agent draft (64.3% exact pixels), to mechanical aether_fix and aether_fit tuning with zero model tokens (88.3% exact, 93.5% fit), to the final verified UI (99.0% aligned match)](apps/aetherux/src/images/docs/hero_mcp_fit.gif)

## Verify AI-generated UI

`@aetherux/mcp` works on Jetpack Compose, SwiftUI, React, and Flutter files
with no Aether runtime required. Add it to your agent's MCP configuration (for
example, `.mcp.json` or `~/.gemini/settings.json`):

```json
{
  "mcpServers": {
    "aether": { "command": "npx", "args": ["-y", "@aetherux/mcp"] }
  }
}
```

Pass `standalone: true` (CLI: `--standalone`) when checking code in an app that
doesn't use the Aether runtime. Standalone mode targets new AI-generated
screens, design-to-code drafts, and self-contained UI components—not arbitrary
existing app code or third-party UI libraries. Your agent gets six core
verification tools:

*   **`aether_inspect`**: Measures any PNG or Figma export into a layout and
    color calibration table, or audits a rendered screen for WCAG AA contrast,
    `48x48 dp` tap targets, overlap, missing labels, `2x` text scaling, and RTL.
*   **`aether_validate`**: Checks syntax, semantics, standalone portability, and
    sandbox rules across `.kt`, `.swift`, `.tsx`, `.dart`, `.md`, and `.a2ui`
    files.
*   **`aether_fix`**: Repairs mechanical compiler findings from the syntax tree
    using zero model tokens.
*   **`aether_fit`**: Tunes numeric style literals (`fontSize`, `padding`,
    `gap`, `borderRadius`, `width`, `height`) to match a mock PNG or clear
    layout violations using zero model tokens. Pass `renderer` (`playwright`,
    `swiftui`, `paparazzi`, or `flutter`) to polish against the platform's own
    renderer after Aether's fast pass (see
    [native render adapters](tools/fit/harnesses/README.md)).
*   **`aether_render`**: Renders a single viewport or a four-panel responsive
    contact sheet (light, dark, large text, and RTL) with golden diff overlays.
*   **`aether_sim`**: Runs scripted taps, text input, and navigation, returning
    a step filmstrip PNG and state diffs.

Run the same checks from scripts or CI with `npx @aetherux/mcp render ...` (or
install the standalone binary via `sh install.sh --flavor mcp`). Install
optional CJK and emoji fonts with `npx @aetherux/mcp fonts install cjk emoji`.
See [Verify AI-generated UI](apps/aetherux/src/docs/mcp.md).

## Embed AI-generated UI in an existing app

The same Rust compiler that verifies screens in your IDE can run inline on your
backend—compiling live LLM-generated Compose, SwiftUI, JSX, or Flutter into a
data-only binary IR in `5 to 38 ms`, rendered with native platform controls
inside `AetherHost` (`<aether-host>` on the web) in an **untrusted capability
sandbox** (isolating state to `sandbox.*`, blocking host credentials and
unlisted endpoints, with no `WebView` or `eval`). Already emitting
[A2UI](apps/aetherux/src/docs/a2ui.md)? Aether renders A2UI payloads in the same
native sandbox.

```text
LLM → Compose / SwiftUI / JSX / Flutter
    → Rust compiler (validate, auto-fix, pixel-fit)
    → data-only IR → AetherHost (native Compose, SwiftUI, HTML, Flutter)
```

Start with [Embed AI-generated UI](apps/aetherux/src/docs/quickstart.md) or
go straight to your platform guide:
[Android](apps/aetherux/src/docs/android.md),
[iOS](apps/aetherux/src/docs/ios.md), [Web](apps/aetherux/src/docs/web.md),
[Flutter](apps/aetherux/src/docs/flutter.md), or
[React Native](apps/aetherux/src/docs/react_native.md).

## Benchmarks

Aether's [benchmarks](apps/aetherux/src/docs/why.md#benchmarks) measure warm
MCP latency on a 43-node interactive screen, code generation across 50 tasks
(`gemini-3.8-flash`), and compressed release binary deltas:

*   **Agent loop speed**: `5 to 38 ms` compile · `43 to 73 ms` PNG render ·
    `37 to 67 ms` (`0` model turns) validate, auto-fix, and re-render.
*   **Code generation evals**: `100%` pass rate across Compose, SwiftUI, JSX,
    and Flutter after the repair loop (`95.2% to 97.1%` design-to-code
    similarity).
*   **Incremental runtime cost**: `2.4 to 3.3 MB` on mobile (`+1.5 to 1.6 MB`
    with embedded JS) · under `40 kB` on the web (under `8 kB` for declarative
    pages) · `2 to 96 ms` cold start to first rendered surface.

## What Aether isn't

*   **A compiler for arbitrary Kotlin, Swift, TypeScript, or Dart code.**
    Aether compiles the declarative UI subset of each language. Platform APIs
    and business logic stay in your app behind
    [host functions](apps/aetherux/src/docs/host_functions.md) and
    [native views](apps/aetherux/src/docs/native_views.md). See
    [Dialect differences and lean mode](apps/aetherux/src/docs/compatibility.md).
*   **A replacement for Compose, SwiftUI, or Flutter.** Aether renders with
    them and embeds in apps built with them.
*   **Tied to a custom schema or DSL.** Models author directly in Compose,
    SwiftUI, JSX, or Flutter—while existing
    [A2UI](apps/aetherux/src/docs/a2ui.md) producers also render natively in the
    same sandbox.
*   **A replacement for Xcode, Gradle, or your app's CI on legacy screens.** Use
    `@aetherux/mcp` for fast drafting and pixel fitting on new or isolated UI,
    then hand off to your platform toolchain (or `--renderer`) for full-app
    builds.

## Documentation

Read the guides at [aetherux.dev](https://aetherux.dev), in
[`apps/aetherux/src/docs/`](apps/aetherux/src/docs/), or in the local docs
portal (`aether dev` → `http://localhost:8080/_aether/docs`):

*   **Start**: [Aether overview](apps/aetherux/src/docs/index.md) ·
    [Why Aether](apps/aetherux/src/docs/why.md)
*   **Verify AI-generated UI**:
    [Verify AI-generated UI](apps/aetherux/src/docs/mcp.md) ·
    [Fit UI to a design mock](apps/aetherux/src/docs/ai_codegen.md)
*   **Embed AI-generated UI**:
    [Embed AI-generated UI](apps/aetherux/src/docs/quickstart.md) ·
    [Stream live A2UI surfaces](apps/aetherux/src/docs/a2ui.md) ·
    [Android](apps/aetherux/src/docs/android.md) ·
    [iOS](apps/aetherux/src/docs/ios.md) ·
    [Web](apps/aetherux/src/docs/web.md) ·
    [Flutter](apps/aetherux/src/docs/flutter.md) ·
    [React Native](apps/aetherux/src/docs/react_native.md) ·
    [Host functions](apps/aetherux/src/docs/host_functions.md) ·
    [Native views](apps/aetherux/src/docs/native_views.md)
*   **Deploy to production**:
    [Deploy to CDN and static hosts](apps/aetherux/src/docs/production.md) ·
    [Configure the server](apps/aetherux/src/docs/server.md) ·
    [Authentication](apps/aetherux/src/docs/auth.md) ·
    [Run experiments](apps/aetherux/src/docs/experimentation.md)
*   **Build a new app**:
    [Create and preview an app](apps/aetherux/src/docs/multiplatform_apps.md) ·
    [Build native release packages](apps/aetherux/src/docs/release_packages.md) ·
    [Routes, cache, and prefetch](apps/aetherux/src/docs/navigation.md) ·
    [Push notifications](apps/aetherux/src/docs/notifications.md)
*   **Reference**:
    [Dialect differences](apps/aetherux/src/docs/compatibility.md) ·
    [CLI reference](apps/aetherux/src/docs/cli.md) ·
    [Architecture](apps/aetherux/src/docs/architecture.md) ·
    [Contributing and repo layout](CONTRIBUTING.md)

## Security

Report vulnerabilities at https://g.co/vulnz; see [`SECURITY.md`](SECURITY.md).
Eligibility for the
[Google Open Source Software Vulnerability Rewards Program](https://bughunters.google.com/open-source-security)
is determined by the
[Google Open Source Software Vulnerability Reward Program Rules](https://bughunters.google.com/about/rules/open-source/google-open-source-software-vulnerability-reward-program-rules).

## Contributing

We welcome issues and pull requests. Read [`CONTRIBUTING.md`](CONTRIBUTING.md)
to build from source, and follow our [code of conduct](CODE_OF_CONDUCT.md). Ask
questions in
[GitHub Discussions](https://github.com/google/aetherux/discussions), and see
[`CHANGELOG.md`](CHANGELOG.md) for what's new.

## License

Apache License 2.0. See the [`LICENSE`](LICENSE) file for details.
