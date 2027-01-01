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

# @aetherux/mcp

Compile, validate, render, fit, and fix **SwiftUI**, **Jetpack Compose**,
**Flutter**, and **React** components headlessly from a
[Model Context Protocol (MCP)](https://modelcontextprotocol.io) server or the
command line—with no Aether runtime required in your app.

![Animated progression of a Jetpack Compose EV charging card from a zero-shot agent draft (64.3% exact pixels), to mechanical aether_fix and aether_fit tuning with zero model tokens (88.3% exact, 93.5% fit), to the final verified UI (99.0% aligned match)](https://raw.githubusercontent.com/google/aetherux/main/apps/aetherux/src/images/docs/hero_mcp_fit.gif)

*   **Validate (`5 to 38 ms`)**: Static compiler diagnostics plus layout and
    accessibility audits across all four frameworks.
*   **Render (`43 to 73 ms`)**: Render `.swift`, `.kt`, `.dart`, `.tsx`, or
    `.jsx` components to PNG without Xcode, Gradle, an emulator, or a browser.
*   **Fit (`0` model tokens)**: Tune font sizes, padding, spacing, sizes, and
    corner radii via coordinate descent until the render matches a design mock
    or clears layout violations. Optionally polish with the platform's own
    renderer (Playwright, SwiftUI `ImageRenderer`, Paparazzi, or
    `flutter test`).
*   **Audit across viewports**: Catch overflow, clipping, sibling overlap, and
    tiny tap targets across light, dark, large-text, and RTL viewports.
*   **Fix (`0` model tokens)**: Repair mechanical compile issues automatically
    (`37 to 67 ms` validate, fix, and re-render) and report Aether-only
    constructs with the standard framework idiom (`--standalone`).

It ships as one native binary (macOS Apple Silicon and Linux x64) with bundled
fonts. You don't need Python, a JVM, or a build system. See
[Why Aether](https://aetherux.dev/docs/why#benchmarks) for full benchmark
results (`100%` pass rate across 55 multi-dialect eval tasks).

## Use with a coding agent

Add `@aetherux/mcp` to your agent's MCP configuration (Gemini CLI, Claude Code,
Cursor, VS Code, and other MCP clients):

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

The server exposes `aether_render`, `aether_validate`, `aether_sim`,
`aether_fit`, `aether_fix`, `aether_inspect`, and `aether_doctor`. For apps
that don't use the Aether runtime, pass `standalone: true`. Use the
`match_design_mock_standalone` prompt to run design-to-code end to end. See
[Verify AI-generated UI](https://aetherux.dev/docs/mcp) for full tool options.

## Use from the command line

```bash
npx @aetherux/mcp render Card.swift -o card.png --standalone
npx @aetherux/mcp render Card.swift --audit-only --standalone   # CLI equivalent of aether_validate
npx @aetherux/mcp render Card.swift --steps flow.steps.txt      # CLI equivalent of aether_sim
npx @aetherux/mcp fit --input Card.kt --golden mock.png --standalone
npx @aetherux/mcp fit --input Card.tsx --golden mock@2x.png --density 2 \
  --standalone --renderer playwright
npx @aetherux/mcp fix --input Card.dart --standalone
npx @aetherux/mcp doctor
```

Install globally with `npm i -g @aetherux/mcp` to invoke `aether-mcp` directly.

## Native renderers

`fit --renderer <name>` (MCP: `renderer`) scores candidates with the platform's
own renderer after a fast coarse pass on Aether's built-in CPU renderer. Run
`aether-mcp doctor` to check which renderers are available locally:

| `--renderer` | Platform | Local prerequisites |
| :--- | :--- | :--- |
| `playwright` | React | Node.js with `playwright` (plus Chromium), `esbuild`, `react`, and `react-dom` |
| `swiftui` | SwiftUI | macOS 14 or later with Xcode |
| `paparazzi` | Compose | Gradle module applying the Paparazzi plugin (`--native-project`) |
| `flutter` | Flutter | Flutter package with `flutter_test` (`--native-project`) |

## Install optional fonts

Text renders with bundled Roboto and Noto fonts, plus Arabic and Hebrew faces.
Chinese, Japanese, and Korean fonts (30 MB download, 50 MB installed) and emoji
fonts (11 MB download) are optional:

```bash
npx @aetherux/mcp fonts install cjk emoji
```

If text needs a font that isn't installed, the tools report it explicitly
instead of measuring missing glyphs silently.

## License

Apache 2.0. Bundled fonts use the SIL Open Font License or Apache 2.0, with
license files installed next to them in `lib/fonts`.
