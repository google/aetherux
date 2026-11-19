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

# Native render adapters for `aether fit --render-cmd`

`aether fit` searches a component's numeric style literals (font sizes, spacing,
sizes, radii) to match a design mock. By default it scores each candidate with
Aether's fast CPU renderer. With `--render-cmd` (MCP: `renderCommand`) it scores
candidates with the platform's real renderer instead, so typography and control
metrics converge against true platform pixels. The literal search never needs
Aether's compilers, so this works for stock Compose, SwiftUI, Flutter, and React
code, including files that Aether cannot compile.

When Aether can compile the file, `aether fit` runs two passes: a coarse pass on
Aether's renderer (about 1 ms per candidate) gets close, then the native pass
polishes within `--native-max-renders` (default 25). `--native-only` skips the
coarse pass.

The scripts in this directory are small, copy-and-adapt reference adapters. Each
one takes `{source_file} {out_png} {width_px} {height_px} {density}`:

| Adapter                | Platform   | Needs                      | Per render |
| :--------------------- | :--------- | :------------------------- | :--------- |
| `web_playwright.mjs`   | React      | Node, `esbuild`,           | about 1 s  |
:                        : (`.tsx`)   : `playwright` + Chromium,   :            :
:                        :            : `react`, `react-dom`       :            :
| `swiftui_render.sh`    | SwiftUI    | macOS 14+, Xcode (`xcrun   | 3 to 6 s   |
:                        : (`.swift`) : swiftc`)                   : (compiles) :
| `compose_paparazzi.sh` | Compose    | A Gradle module with the   | 3 to 10 s  |
:                        : (`.kt`)    : Paparazzi plugin           : (warm      :
:                        :            : (`AETHER_COMPOSE_PROJECT`, : daemon)    :
:                        :            : `AETHER_COMPOSE_MODULE`)   :            :
| `flutter_golden.sh`    | Flutter    | A Flutter package with     | 3 to 8 s   |
:                        : (`.dart`)  : `flutter_test`             :            :
:                        :            : (`AETHER_FLUTTER_PROJECT`) :            :

```bash
# React: the coarse Aether pass, then Chromium
bin/aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 --standalone \
  --render-cmd 'node tools/fit/harnesses/web_playwright.mjs {source_file} {out_png} {width_px} {height_px} {density}'

# SwiftUI on a Mac: native only (for example, the file uses APIs Aether does not model)
bin/aether fit --input Sources/App/Card.swift --golden mocks/card@3x.png --density 3 --standalone \
  --native-only --native-max-renders 15 \
  --render-cmd 'sh tools/fit/harnesses/swiftui_render.sh {source_file} {out_png} {width_px} {height_px} {density}'
```

## Writing your own adapter

A render command is any shell command that writes a PNG. `aether fit` writes
each candidate to a scratch file with the original file name and substitutes
these placeholders (shell-quoted), which are also set as environment variables:

| Placeholder       | Environment variable   | Value                         |
| :---------------- | :--------------------- | :---------------------------- |
| `{source_file}`   | `AETHER_SOURCE_FILE`   | The candidate source          |
| `{original_file}` | `AETHER_ORIGINAL_FILE` | The file being fitted         |
| `{out_png}`       | `AETHER_OUT_PNG`       | Where to write the PNG        |
| `{width_px}`      | `AETHER_WIDTH_PX`      | Mock width in pixels          |
| `{height_px}`     | `AETHER_HEIGHT_PX`     | Mock height in pixels         |
| `{width_dp}`      | `AETHER_WIDTH_DP`      | Mock width in dp, points, or  |
:                   :                        : CSS pixels                    :
| `{height_dp}`     | `AETHER_HEIGHT_DP`     | Mock height in dp, points, or |
:                   :                        : CSS pixels                    :
| `{density}`       | `AETHER_DENSITY`       | Pixels per dp                 |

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
*   `bin/aether doctor` (`make doctor`) lists which of these toolchains it
    finds. They are optional: nothing else in Aether needs them.
