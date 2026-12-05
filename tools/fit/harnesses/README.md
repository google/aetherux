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

# Native render adapters for `aether fit --renderer`

`aether fit` searches a component's numeric style literals (font sizes, spacing,
sizes, radii) to match a design mock. By default it scores each candidate with
Aether's fast CPU renderer. With `--renderer <name>` (MCP: `renderer`) it scores
candidates with the platform's real renderer instead, so typography and control
metrics converge against true platform pixels. The literal search never needs
Aether's compilers, so this works for any Compose, SwiftUI, React, or Flutter
component—including files that Aether doesn't compile.

When Aether can compile the file, `aether fit` runs two passes: a coarse pass on
Aether's renderer (about 1 ms per candidate) gets close, then the native pass
polishes within `--native-max-renders` (default 25). `--native-only` skips the
coarse pass.

The scripts in this directory are small, copy-and-adapt reference adapters.
`--renderer` runs them for you. A release installs them in `lib/harnesses/`, and
`AETHER_HARNESS_DIR` overrides that location. Each one takes
`{source_file} {out_png} {width_px} {height_px} {density}`:

| `--renderer` | Adapter | Platform | Needs | Per render |
| :--- | :--- | :--- | :--- | :--- |
| `playwright` | `web_playwright.mjs` | React (`.tsx`) | Node, `esbuild`, `playwright` + Chromium, `react`, `react-dom` | about 1 s |
| `swiftui` | `swiftui_render.sh` | SwiftUI (`.swift`) | macOS 14+, Xcode (`xcrun swiftc`) | 3 to 6 s (compiles) |
| `paparazzi` | `compose_paparazzi.sh` | Compose (`.kt`) | A Gradle module with the Paparazzi plugin (`AETHER_COMPOSE_PROJECT`, `AETHER_COMPOSE_MODULE`) | 3 to 10 s (warm daemon) |
| `flutter` | `flutter_golden.sh` | Flutter (`.dart`) | A Flutter package with `flutter_test` (`AETHER_FLUTTER_PROJECT`) | 3 to 8 s |

```bash
# React: the coarse Aether pass, then Chromium
aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 --standalone \
  --renderer playwright

# Compose: Paparazzi in an existing Gradle project (module `app` by default)
aether fit --input app/src/main/java/com/example/Card.kt --golden card@3x.png --density 3 \
  --standalone --renderer paparazzi --native-project . --native-module app

# SwiftUI on a Mac: native only (for example, the file uses APIs Aether does not model)
aether fit --input Sources/App/Card.swift --golden mocks/card@3x.png --density 3 --standalone \
  --native-only --native-max-renders 15 --renderer swiftui
```

`--native-entry` names the view, composable, or widget to render when it isn't
the file's first. `aether doctor` (MCP: `aether_doctor`) shows which renderers
it finds and what each one is missing. Over MCP, pass `renderer`,
`nativeProject`, `nativeModule`, and `nativeEntry` to `aether_fit`.

A native fit takes seconds per render. Over MCP, a request with a
`progressToken` gets a `notifications/progress` message after every native
render (and about once a second during the coarse pass). Clients that reset
their request timeout on progress then wait for the whole fit. A
`notifications/cancelled` message stops the fit, kills the running render along
with what it started, and leaves the file unchanged. For clients that ignore
progress, keep `nativeMaxRenders` small. The CLI prints a line per native render
to stderr.

`--render-cmd` (MCP: `renderCommand`) runs your own command instead, for example
a copy of one of these adapters:

```bash
aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 --standalone \
  --render-cmd 'node my_render.mjs {source_file} {out_png} {width_px} {height_px} {density}'
```

## Write your own adapter

A render command is any shell command that writes a PNG. `aether fit` writes
each candidate to a scratch file with the original file name and substitutes
these placeholders (shell-quoted), which are also set as environment variables:

| Placeholder | Environment variable | Value |
| :--- | :--- | :--- |
| `{source_file}` | `AETHER_SOURCE_FILE` | The candidate source |
| `{original_file}` | `AETHER_ORIGINAL_FILE` | The file being fitted |
| `{out_png}` | `AETHER_OUT_PNG` | Where to write the PNG |
| `{width_px}` | `AETHER_WIDTH_PX` | Mock width in pixels |
| `{height_px}` | `AETHER_HEIGHT_PX` | Mock height in pixels |
| `{width_dp}` | `AETHER_WIDTH_DP` | Mock width in dp, points, or CSS pixels |
| `{height_dp}` | `AETHER_HEIGHT_DP` | Mock height in dp, points, or CSS pixels |
| `{density}` | `AETHER_DENSITY` | Pixels per dp |

The command runs in the fitted file's directory and must exit `0`. The PNG is
cropped or padded (over white) to the mock's size before scoring. A render that
takes longer than `--render-timeout` seconds (default 120) is skipped.

Notes:

*   Keep the native budget small: each native render costs seconds, and the
    coarse pass already did most of the work.
*   Render on a white background with the light theme, as the mocks usually are,
    and with no system UI (status bar, navigation bar).
*   `flutter test` draws text with the Ahem test font unless real fonts are
    loaded; see `flutter_golden.sh`.
*   `aether doctor` (`make doctor` in a checkout) lists which of these
    toolchains it finds. They're optional: nothing else in Aether needs them.
